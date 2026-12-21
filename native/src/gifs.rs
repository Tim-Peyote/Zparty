// Only provider IDs cross the room boundary. Never fetch a URL supplied by a peer.
use anyhow::{Context, Result, ensure};
use image::{AnimationDecoder, Frame, ImageDecoder};
use reqwest::blocking::{Client, RequestBuilder};
use std::{
    io::{Cursor, Read},
    sync::OnceLock,
    time::Duration,
};
use url::Url;
#[derive(Clone, Debug)]
pub struct Gif {
    pub id: String,
    pub title: String,
}
pub fn valid(id: &str) -> bool {
    (5..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric())
}
pub fn link(text: &str) -> Option<String> {
    let u = Url::parse(text.trim()).ok()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
    {
        return None;
    }
    let parts = u
        .path_segments()?
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let last = *parts.last()?;
    let id = match u.host_str()? {
        "giphy.com" | "www.giphy.com"
            if parts.len() == 2 && matches!(parts[0], "gifs" | "embed" | "stickers") =>
        {
            last.rsplit('-').next()?
        }
        "i.giphy.com" => last
            .strip_suffix(".gif")
            .or_else(|| last.strip_suffix(".webp"))
            .unwrap_or(last),
        host if host
            .strip_suffix(".giphy.com")?
            .strip_prefix("media")?
            .bytes()
            .all(|c| c.is_ascii_digit())
            && parts[0] == "media"
            && parts.len() >= 2 =>
        {
            if [".gif", ".webp", ".mp4"].iter().any(|e| last.ends_with(e)) {
                parts[parts.len() - 2]
            } else {
                last
            }
        }
        _ => return None,
    };
    valid(id).then(|| id.to_string())
}
pub fn key() -> Option<String> {
    std::env::var("ZPARTY_GIPHY_API_KEY")
        .ok()
        .or_else(|| option_env!("VITE_GIPHY_API_KEY").map(str::to_owned))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}
pub fn website(query: &str) -> Url {
    let mut url = Url::parse("https://giphy.com/").unwrap();
    if !query.trim().is_empty() {
        url.path_segments_mut()
            .unwrap()
            .push("search")
            .push(&query.split_whitespace().collect::<Vec<_>>().join("-"));
    }
    url
}
fn client() -> Result<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .timeout(Duration::from_secs(8))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
        .context("Не удалось подключиться к GIPHY")
}
fn fetch(request: RequestBuilder, max: u64) -> Result<Vec<u8>> {
    let res = request.send().ok().context("Нет связи с GIPHY")?;
    ensure!(
        res.status().is_success(),
        "GIPHY · ошибка {}",
        res.status().as_u16()
    );
    let mut bytes = Vec::new();
    res.take(max + 1)
        .read_to_end(&mut bytes)
        .ok()
        .context("Ошибка загрузки GIF")?;
    ensure!(bytes.len() as u64 <= max, "Слишком большой файл");
    Ok(bytes)
}
pub fn search(q: &str, offset: usize) -> Result<(Vec<Gif>, bool)> {
    let token = key().context("Поиск доступен на сайте GIPHY")?;
    let route = if q.is_empty() { "trending" } else { "search" };
    let mut request = client()?
        .get(format!("https://api.giphy.com/v1/gifs/{route}"))
        .query(&[
            ("api_key", token.as_str()),
            ("rating", "pg"),
            ("limit", "12"),
            ("offset", &offset.to_string()),
        ]);
    if !q.is_empty() {
        let lang = if q.chars().any(|c| ('А'..='я').contains(&c)) {
            "ru"
        } else {
            "en"
        };
        request = request.query(&[("q", q), ("lang", lang)]);
    }
    let page: serde_json::Value = serde_json::from_slice(&fetch(request, 2_000_000)?)?;
    let rows = page["data"].as_array().context("Неверный ответ GIPHY")?;
    let more = rows.len() == 12
        && offset + 12
            < (page["pagination"]["total_count"]
                .as_u64()
                .unwrap_or_default() as usize)
                .min(500);
    Ok((
        rows.iter()
            .take(12)
            .filter_map(|row| {
                let id = row["id"].as_str()?;
                let title = row["title"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("GIF")
                    .chars()
                    .take(100)
                    .collect();
                valid(id).then(|| Gif {
                    id: id.into(),
                    title,
                })
            })
            .collect(),
        more,
    ))
}
pub fn load(id: &str, preview: bool) -> Result<Vec<Frame>> {
    ensure!(valid(id), "Недопустимый GIF");
    let file = if preview { "100w.gif" } else { "200.gif" };
    let bytes = fetch(
        client()?.get(format!("https://media.giphy.com/media/{id}/{file}")),
        if preview { 1_500_000 } else { 5_000_000 },
    )?;
    decode(bytes, preview)
}
fn decode(bytes: Vec<u8>, preview: bool) -> Result<Vec<Frame>> {
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))?;
    let (w, h) = decoder.dimensions();
    ensure!(
        w > 0 && h > 0 && w <= 640 && h <= 640,
        "Недопустимый размер GIF"
    );
    let pixels = if preview { 300_000 } else { 3_000_000 };
    let count = (pixels / (w * h)).clamp(1, 120);
    let mut frames = vec![];
    for frame in decoder.into_frames().take(count as usize) {
        let mut f = frame?;
        for p in f.buffer_mut().pixels_mut() {
            p.0.swap(0, 2);
        }
        frames.push(f);
    }
    ensure!(!frames.is_empty(), "Пустой GIF");
    Ok(frames)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_links() {
        for u in [
            "https://giphy.com/gifs/reaction-abc123",
            "https://media2.giphy.com/media/abc123/200.gif?x=3",
            "https://i.giphy.com/abc123.gif",
        ] {
            assert_eq!(link(u).as_deref(), Some("abc123"));
        }
        for u in [
            "https://media.giphy.com.example/media/abc123",
            "https://evil@media.giphy.com/media/abc123",
            "https://giphy.com/gifs/%2e%2e",
            "https://giphy.com/gifs/x",
            "http://giphy.com/gifs/abc123",
        ] {
            assert_eq!(link(u), None);
        }
        assert_eq!(
            website("a/b c").as_str(),
            "https://giphy.com/search/a%2Fb-c"
        );
    }
    #[test]
    #[ignore = "live GIPHY CDN"]
    fn provider_frames() {
        for preview in [true, false] {
            assert!(load("JIX9t2j0ZTN9S", preview).unwrap().len() > 1);
        }
    }
}
