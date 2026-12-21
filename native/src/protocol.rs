use crate::identity::{Identity, Profile};
use anyhow::{Context, Result, bail, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use serde_json::{Value, json};
use sha2::Sha256;
use zparty_room::directory::{self, digest};

#[derive(Clone)]
pub struct Join {
    pub endpoint: String,
    pub name: String,
    pub title: String,
    pub code: Option<String>,
    pub password: String,
}
pub fn random_code() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("Не удалось создать приглашение"))?;
    Ok(directory::code_from_entropy(bytes))
}
pub fn endpoint(raw: &str) -> Result<url::Url> {
    let mut url = url::Url::parse(raw.trim()).context("Укажите адрес сервера wss://…/ws")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    ensure!(
        url.scheme() == "wss" || local && url.scheme() == "ws",
        "Для удалённого сервера нужен wss://"
    );
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.query().is_none(),
        "Неверный адрес сервера"
    );
    if url.path() == "/" {
        url.set_path("/ws");
    }
    Ok(url)
}
pub(crate) fn verify(b: &Value, challenge: &str) -> Result<Value> {
    let p: Profile = serde_json::from_value(b["profile"].clone())?;
    ensure!(
        !p.name.trim().is_empty()
            && p.name.chars().count() <= 24
            && p.avatar.len() <= 8200
            && (p.avatar.is_empty() || p.avatar.starts_with("data:image/jpeg;base64,"))
            && p.color.len() <= 16,
        "Неверный профиль"
    );
    let login = b["login"].as_str().context("Нет логина")?;
    let key = b["pub"].as_str().context("Нет ключа")?;
    let signature = b["signature"].as_str().context("Нет подписи")?;
    let mut tag = String::new();
    if !(login.is_empty() && key.is_empty() && signature.is_empty()) {
        ensure!(
            crate::identity::valid_login(login) && key.len() <= 400 && signature.len() <= 120,
            "Неверный профиль"
        );
        let jwk: Value = serde_json::from_str(key)?;
        ensure!(jwk["kty"] == "EC" && jwk["crv"] == "P-256", "Неверный ключ");
        let mut sec = vec![4];
        for axis in ["x", "y"] {
            let bytes = URL_SAFE_NO_PAD.decode(jwk[axis].as_str().context("Ключ")?)?;
            ensure!(bytes.len() == 32, "Ключ");
            sec.extend(bytes);
        }
        let payload = serde_json::to_vec(&(challenge, login, key, &p))?;
        VerifyingKey::from_sec1_bytes(&sec)?.verify(
            &payload,
            &Signature::from_slice(&STANDARD.decode(signature)?)?,
        )?;
        tag = digest(key)[..12].into();
    }
    Ok(json!({"name":p.name,"color":p.color,"avatar":p.avatar,"login":login,"tag":tag}))
}
pub struct Handshake {
    pub owner: bool,
    pub host: String,
    pub code: String,
    pub id: String,
    pub title: String,
    pub joined: bool,
    badge: Value,
    identity: Option<Identity>,
    secret: String,
}
impl Handshake {
    pub fn new(join: Join, identity: Option<Identity>) -> Result<Self> {
        let owner = join.code.is_none();
        let ticket = directory::admission(&match join.code {
            Some(x) => x,
            None => random_code()?,
        })
        .map_err(anyhow::Error::msg)?;
        let name = join.name.trim();
        ensure!(
            (1..=24).contains(&name.chars().count()),
            "Введите имя до 24 знаков"
        );
        let secret = if join.password.is_empty() {
            ticket.code.clone()
        } else {
            let mut secret = [0u8; 32];
            pbkdf2::pbkdf2_hmac::<Sha256>(
                join.password.as_bytes(),
                format!("ZParty room {}", ticket.code).as_bytes(),
                600000,
                &mut secret,
            );
            STANDARD.encode(secret)
        };
        let badge = json!({"profile":{"name":name,"color":"#467565","avatar":""},"login":"","pub":"","signature":""});
        let title = if owner {
            directory::normalize_title(&join.title).map_err(anyhow::Error::msg)?
        } else {
            String::new()
        };
        Ok(Self {
            owner,
            host: ticket.host,
            code: ticket.code,
            id: String::new(),
            title,
            joined: false,
            badge,
            identity,
            secret,
        })
    }
    pub fn update_profile(&mut self, identity: Option<Identity>, name: &str) -> Result<Value> {
        let challenge = format!("{}{}", self.host, self.id);
        self.badge = if let Some(user) = identity.as_ref() {
            user.badge(&challenge, name)?
        } else {
            json!({"profile":Profile::guest(name),"login":"","pub":"","signature":""})
        };
        self.identity = identity;
        Ok(json!({"type":"profile","badge":self.badge}))
    }
    fn proof(&self, role: &str, id: &str) -> String {
        digest(&format!("{role}{id}{}", self.secret))
    }
    pub fn handle(&mut self, p: &Value) -> Result<Option<Value>> {
        let reply = match p["type"].as_str().unwrap_or_default() {
            "challenge" if self.id.is_empty() => {
                self.id = if self.owner {
                    self.host.clone()
                } else {
                    p["id"].as_str().context("Нет идентификатора")?.to_owned()
                };
                let name = self.badge["profile"]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let identity = self.identity.take();
                self.update_profile(identity, &name)?;
                if self.owner {
                    json!({"type":"create","room":self.host,"person":verify(&self.badge,&self.host.repeat(2))?})
                } else {
                    json!({"type":"join","room":self.host,"hello":{"type":"hello","badge":self.badge,"proof":self.proof("guest",&self.id)}})
                }
            }
            "opened" if self.owner && !self.id.is_empty() => {
                self.joined = true;
                return Ok(None);
            }
            "request" if self.owner && self.joined => {
                let id = p["id"].as_str().context("Нет участника")?;
                let hello = &p["hello"];
                if hello["proof"] == self.proof("guest", id)
                    && let Ok(person) = verify(&hello["badge"], &format!("{}{id}", self.host))
                {
                    json!({"type":"approve","id":id,"person":person,"welcome":{"type":"welcome","title":self.title,"badge":self.badge,"proof":self.proof("host",id)}})
                } else {
                    json!({"type":"reject","id":id})
                }
            }
            "profileRequest" if self.owner && self.joined => {
                let id = p["id"].as_str().context("Нет участника")?;
                let Ok(person) = verify(&p["badge"], &format!("{}{id}", self.host)) else {
                    return Ok(None);
                };
                json!({"type":"rename","id":id,"person":person})
            }
            "welcome" if !self.owner && !self.joined => {
                ensure!(p["proof"] == self.proof("host", &self.id), "Неверный код");
                verify(&p["badge"], &self.host.repeat(2))
                    .context("Не удалось проверить организатора")?;
                self.title = directory::normalize_title(p["title"].as_str().unwrap_or_default())
                    .map_err(anyhow::Error::msg)?;
                self.joined = true;
                return Ok(None);
            }
            "denied" => bail!("Неверный пароль комнаты"),
            "error" if p["reason"] == "missing" => {
                bail!("Комната не найдена. Проверьте код и адрес сервера.")
            }
            "error" => bail!("Сервер отклонил подключение"),
            _ => return Ok(None),
        };
        Ok(Some(reply))
    }
}
