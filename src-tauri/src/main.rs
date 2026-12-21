#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::sync::Mutex;
use tauri::{Manager, State};

const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
#[derive(Serialize, Deserialize, Clone)]
struct Channel {
    title: String,
    id: String,
}

#[derive(Serialize)]
struct Admission {
    code: String,
    host: String,
}

#[derive(Default)]
struct Channels(Mutex<Vec<Channel>>);

fn random_code() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes
        .iter()
        .map(|n| ALPHABET[(n & 31) as usize] as char)
        .collect())
}

#[tauri::command]
fn digest(value: String) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

// No invitation secrets or messages go into the channel directory.
#[tauri::command]
fn admission(invite: Option<String>) -> Result<Admission, String> {
    let code = match invite {
        Some(input) => input
            .to_ascii_uppercase()
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect(),
        None => random_code()?,
    };
    if code.len() != 16 || !code.bytes().all(|n| ALPHABET.contains(&n)) {
        return Err("Неверный код приглашения".into());
    }
    let host = format!("zp-{}", &digest(code.clone())[..32]);
    Ok(Admission { code, host })
}

fn normalize_title(input: &str) -> Result<String, String> {
    let title = input.trim();
    if title.is_empty() || title.chars().count() > 48 || title.chars().any(char::is_control) {
        return Err("Название должно содержать от 1 до 48 знаков".into());
    }
    Ok(title.to_owned())
}

#[tauri::command]
fn channels(state: State<Channels>) -> Vec<Channel> {
    state.0.lock().unwrap().clone()
}

#[tauri::command]
fn edit_channel(
    app: tauri::AppHandle,
    state: State<Channels>,
    id: Option<String>,
    title: Option<String>,
) -> Result<Vec<Channel>, String> {
    let mut list = state.0.lock().unwrap();
    let mut next = list.clone();
    if let Some(key) = id {
        next.retain(|c| c.id != key);
    } else {
        if next.len() >= 64 {
            return Err("Слишком много каналов".into());
        }
        let title = normalize_title(&title.unwrap_or_default())?;
        if next
            .iter()
            .any(|c| c.title.to_lowercase() == title.to_lowercase())
        {
            return Err("Канал уже существует".into());
        }
        next.push(Channel {
            title,
            id: random_code()?,
        });
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("channels.tmp");
    fs::write(&tmp, serde_json::to_vec(&next).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    fs::rename(tmp, dir.join("channels.json")).map_err(|e| e.to_string())?;
    *list = next.clone();
    Ok(next)
}

#[tauri::command]
fn open_giphy(query: String) -> Result<(), String> {
    let mut url = tauri::Url::parse("https://giphy.com/").unwrap();
    let term = query.split_whitespace().collect::<Vec<_>>().join("-");
    if !term.is_empty() {
        url.path_segments_mut().unwrap().push("search").push(&term);
    }
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut cmd = std::process::Command::new("rundll32.exe");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(url.as_str())
        .spawn()
        .map(|mut child| {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        })
        .map_err(|e| e.to_string())
}

// Only room control crosses IPC. Media frames stay on the media threads.
#[derive(Default)]
struct HostedRoom(Mutex<Option<(String, zparty_room::Room)>>);

#[tauri::command]
fn room_command(
    state: State<HostedRoom>,
    session: String,
    command: Option<zparty_room::Command>,
) -> Option<zparty_room::Delivery> {
    use zparty_room::Command;
    let mut active = state.0.lock().ok()?;
    if matches!(&command,Some(Command::Join { id, .. }) if id==&session) {
        *active = Some((session.clone(), zparty_room::Room::default()));
    }
    let (key, room) = active.as_mut()?;
    if *key != session {
        return None;
    }
    if let Some(command) = command {
        room.apply(command)
    } else {
        *active = None;
        None
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(HostedRoom::default())
        .setup(|app| {
            let path = app.path().app_data_dir()?.join("channels.json");
            let entries = fs::read(path)
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default();
            app.manage(Channels(Mutex::new(entries)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            room_command,
            admission,
            digest,
            channels,
            edit_channel,
            open_giphy
        ])
        .run(tauri::generate_context!())
        .expect("ZParty failed to start")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invites_round_trip() {
        let a = admission(None).unwrap();
        let b = admission(Some(a.code.to_lowercase())).unwrap();
        assert_eq!(a.host, b.host);
        assert_ne!(a.host, admission(None).unwrap().host);
        assert!(!a.host.contains(&a.code));
    }
    #[test]
    fn rejects_bad_input() {
        assert!(admission(Some("0000-0000-0000-0000".into())).is_err());
        assert!(normalize_title(" ").is_err());
        assert!(normalize_title("One\nTwo").is_err());
        assert_eq!(normalize_title(" Кино  ").unwrap(), "Кино");
    }
}
