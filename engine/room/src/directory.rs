//! Shared rules for the local channel directory and ephemeral invitations.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Channel {
    pub title: String,
    pub id: String,
}

#[derive(Serialize, Debug)]
pub struct Admission {
    pub code: String,
    pub host: String,
}

pub fn code_from_entropy(bytes: [u8; 16]) -> String {
    bytes
        .iter()
        .map(|n| ALPHABET[(n & 31) as usize] as char)
        .collect()
}
pub fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}
pub fn normalize_code(input: &str) -> Option<String> {
    let code: String = input
        .rsplit('#')
        .next()?
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == 16 && code.bytes().all(|n| ALPHABET.contains(&n))).then_some(code)
}
pub fn admission(input: &str) -> Result<Admission, String> {
    let code = normalize_code(input).ok_or("Неверный код приглашения")?;
    let host = format!("zp-{}", &digest(&code)[..32]);
    Ok(Admission { code, host })
}
pub fn normalize_title(input: &str) -> Result<String, String> {
    let title = input.trim();
    if title.is_empty() || title.chars().count() > 48 || title.chars().any(char::is_control) {
        return Err("Название должно содержать от 1 до 48 знаков".into());
    }
    Ok(title.to_owned())
}
pub fn edit(
    list: &mut Vec<Channel>,
    id: Option<String>,
    title: Option<String>,
    new_id: impl FnOnce() -> Result<String, String>,
) -> Result<(), String> {
    if let Some(key) = id {
        list.retain(|c| c.id != key);
        return Ok(());
    }
    if list.len() >= 64 {
        return Err("Слишком много каналов".into());
    }
    let title = normalize_title(&title.unwrap_or_default())?;
    if list
        .iter()
        .any(|c| c.title.to_lowercase() == title.to_lowercase())
    {
        return Err("Канал уже существует".into());
    }
    list.push(Channel {
        title,
        id: new_id()?,
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invite_link_and_manual_input_match() {
        let a = admission("https://example.org/#abcd-efgh-jklm-npqr").unwrap();
        assert_eq!(a.code, "ABCDEFGHJKLMNPQR");
        assert_eq!(a.host, admission(&a.code).unwrap().host);
        assert!(admission("0000000000000000").is_err());
    }
    #[test]
    fn edits_are_atomic() {
        let mut list = Vec::new();
        edit(&mut list, None, Some("  Студия ".into()), || {
            Ok("id".into())
        })
        .unwrap();
        let before = list.clone();
        assert!(edit(&mut list, None, Some("студия".into()), || panic!()).is_err());
        assert!(edit(&mut list, None, Some("Зал".into()), || Err("rng".into())).is_err());
        assert_eq!(list, before);
        edit(&mut list, Some("id".into()), None, || panic!()).unwrap();
        assert!(list.is_empty());
    }
}
