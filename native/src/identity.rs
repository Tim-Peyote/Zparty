//! Device-local profiles. Only the public badge is sent to the room.
//! Keep the private key and password-derived seal out of preferences and logs.
use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;
use zparty_room::directory::digest;
pub const PALETTE: [&str; 13] = [
    "#485568", "#467565", "#566c87", "#936b37", "#8b5963", "#686962", "#815bd9", "#3177bd",
    "#148475", "#b04a7f", "#af5939", "#b74923", "#4d5ba8",
];
#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub color: String,
    pub avatar: String,
}
impl Profile {
    pub fn guest(name: &str) -> Self {
        Self {
            name: name.trim().to_owned(),
            color: PALETTE[2].into(),
            avatar: String::new(),
        }
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty() && self.name.encode_utf16().count() <= 24,
            "Введите имя до 24 знаков"
        );
        ensure!(
            PALETTE.contains(&self.color.as_str()),
            "Выберите цвет профиля"
        );
        ensure!(
            self.avatar.is_empty() || avatar(&self.avatar).is_some(),
            "Некорректный аватар"
        );
        Ok(())
    }
}
pub fn valid_login(login: &str) -> bool {
    (3..=30).contains(&login.len())
        && login
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.-".contains(&c))
}
#[derive(Clone)]
pub struct Identity {
    pub profile: Profile,
    pub login: String,
    key: Arc<SigningKey>,
    seal: Arc<Zeroizing<[u8; 32]>>,
    salt: [u8; 16],
}
#[derive(Serialize, Deserialize)]
struct Vault {
    profile: Profile,
    secret: String,
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("Ошибка генератора случайных чисел"))?;
    Ok(bytes)
}
fn derive(password: &str, salt: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0; 32]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt, 600_000, &mut *key);
    key
}
fn location(folder: &Path, login: &str) -> Result<PathBuf> {
    ensure!(
        valid_login(login),
        "Логин — от 3 до 30 латинских букв, цифр или знаков . _ -"
    );
    Ok(folder.join(format!("{}.profile", digest(login))))
}
impl Identity {
    pub fn register(
        folder: &Path,
        login: String,
        password: &str,
        profile: Profile,
    ) -> Result<Self> {
        profile.validate()?;
        ensure!(
            !location(folder, &login)?.exists(),
            "Такой логин уже есть на устройстве"
        );
        ensure!(
            password.chars().count() >= 10,
            "Используйте не менее 10 символов"
        );
        let salt = random()?;
        let user = Self {
            profile,
            login,
            key: Arc::new(SigningKey::random(&mut OsRng)),
            seal: Arc::new(derive(password, &salt)),
            salt,
        };
        user.save(folder, true)?;
        Ok(user)
    }
    fn save(&self, folder: &Path, new: bool) -> Result<()> {
        let path = location(folder, &self.login)?;
        let mut vault = Vault {
            profile: self.profile.clone(),
            secret: STANDARD.encode(self.key.to_bytes()),
        };
        let plain = Zeroizing::new(serde_json::to_vec(&vault)?);
        zeroize::Zeroize::zeroize(&mut vault.secret);
        let nonce = random::<12>()?;
        let encrypted = Aes256Gcm::new((&**self.seal).into())
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: self.login.as_bytes(),
                },
            )
            .map_err(|_| anyhow::anyhow!("Не удалось сохранить профиль"))?;
        std::fs::create_dir_all(folder)?;
        let mut tmp = tempfile::NamedTempFile::new_in(folder)?;
        tmp.write_all(&self.salt)?;
        tmp.write_all(&nonce)?;
        tmp.write_all(&encrypted)?;
        tmp.as_file().sync_all()?;
        if new {
            tmp.persist_noclobber(path)?;
        } else {
            tmp.persist(path)?;
        }
        Ok(())
    }
    pub fn unlock(folder: &Path, login: String, password: &str) -> Result<Self> {
        let path = location(folder, &login)?;
        let err = "Неверный логин или пароль на этом устройстве";
        let bytes = std::fs::read(path).ok().context(err)?;
        ensure!((44..=32768).contains(&bytes.len()), "{err}");
        let salt: [u8; 16] = bytes[..16].try_into().unwrap();
        let seal = Arc::new(derive(password, &salt));
        let data = Zeroizing::new(
            Aes256Gcm::new((&**seal).into())
                .decrypt(
                    Nonce::from_slice(&bytes[16..28]),
                    Payload {
                        msg: &bytes[28..],
                        aad: login.as_bytes(),
                    },
                )
                .ok()
                .context(err)?,
        );
        let Vault { profile, secret } = serde_json::from_slice(&data)?;
        let key =
            SigningKey::from_slice(&Zeroizing::new(STANDARD.decode(&*Zeroizing::new(secret))?))?;
        profile.validate()?;
        Ok(Self {
            profile,
            login,
            seal,
            salt,
            key: Arc::new(key),
        })
    }
    pub fn revise(
        &self,
        folder: &Path,
        profile: Profile,
        current: &str,
        next: &str,
    ) -> Result<Self> {
        profile.validate()?;
        let mut user = self.clone();
        user.profile = profile;
        if !next.is_empty() {
            ensure!(
                next.chars().count() >= 10,
                "Используйте не менее 10 символов"
            );
            Self::unlock(folder, self.login.clone(), current)?;
            user.salt = random()?;
            user.seal = Arc::new(derive(next, &user.salt));
        }
        user.save(folder, false)?;
        Ok(user)
    }
    pub fn badge(&self, challenge: &str, name: &str) -> Result<Value> {
        let mut profile = self.profile.clone();
        profile.name = name.trim().to_owned();
        profile.validate()?;
        let point = self.key.verifying_key().to_encoded_point(false);
        let x = URL_SAFE_NO_PAD.encode(point.x().unwrap());
        let y = URL_SAFE_NO_PAD.encode(point.y().unwrap());
        let public = format!(r#"{{"kty":"EC","crv":"P-256","x":"{x}","y":"{y}"}}"#);
        let bytes = serde_json::to_vec(&(challenge, &self.login, &public, &profile))?;
        let signature: Signature = self.key.sign(&bytes);
        Ok(
            json!({"profile":profile,"login":self.login,"pub":public,"signature":STANDARD.encode(signature.to_bytes())}),
        )
    }
}
pub fn thumbnail(path: &Path) -> Result<String> {
    ensure!(
        std::fs::metadata(path)?.len() <= 5_000_000,
        "Выберите изображение до 5 МБ"
    );
    let reader = image::ImageReader::open(path)?.with_guessed_format()?;
    ensure!(
        matches!(
            reader.format(),
            Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP)
        ),
        "Выберите JPEG, PNG или WebP"
    );
    let (w, h) = reader.into_dimensions()?;
    ensure!(
        u64::from(w) * u64::from(h) <= 24_000_000,
        "Слишком большое изображение"
    );
    let bitmap = image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()?
        .resize_to_fill(96, 96, image::imageops::FilterType::Lanczos3)
        .to_rgb8();
    for quality in [80, 65, 45, 25] {
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode_image(&bitmap)?;
        let data = format!("data:image/jpeg;base64,{}", STANDARD.encode(out));
        if data.len() <= 8200 {
            return Ok(data);
        }
    }
    bail!("Выберите другое изображение")
}
pub fn avatar(data: &str) -> Option<image::RgbaImage> {
    if data.len() > 8200 {
        return None;
    }
    let bytes = STANDARD
        .decode(data.strip_prefix("data:image/jpeg;base64,")?)
        .ok()?;
    let (w, h) =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Jpeg)
            .into_dimensions()
            .ok()?;
    if w > 256 || h > 256 {
        return None;
    }
    let mut rgba = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgba8();
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2)
    }
    Some(rgba)
}
#[test]
fn profile_round_trip() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let folder = folder.path();
    let user = Identity::register(
        folder,
        "party.mic".into(),
        "1234567890",
        Profile::guest("Саша"),
    )?;
    assert!(
        Identity::register(
            folder,
            user.login.clone(),
            "1234567890",
            Profile::guest("Маша")
        )
        .is_err()
    );
    assert!(Identity::unlock(folder, user.login.clone(), "bad").is_err());
    assert!(
        user.revise(folder, Profile::guest("Даша"), "bad", "abcdefghij")
            .is_err()
    );
    let saved = user.revise(folder, Profile::guest("Даша"), "1234567890", "abcdefghij")?;
    assert!(Identity::unlock(folder, user.login.clone(), "1234567890").is_err());
    let opened = Identity::unlock(folder, user.login.clone(), "abcdefghij")?;
    assert_eq!(opened.profile.name, "Даша");
    assert_eq!(
        saved.badge("hello", "Даша")?["pub"],
        opened.badge("hello", "Даша")?["pub"]
    );
    let badge = opened.badge("join", "Даша")?;
    assert!(crate::protocol::verify(&badge, "join").is_ok());
    assert!(crate::protocol::verify(&badge, "other").is_err());
    Ok(())
}
