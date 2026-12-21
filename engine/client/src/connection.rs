//! A static browser build can join the native broker without trusting network
//! addresses supplied by invites. Self-hosted deployments keep their own origin.
use wasm_bindgen::prelude::*;
use web_sys::{Storage, Url};
const KEY: &str = "zparty.signal.v1";

fn storage() -> Result<Storage, JsValue> {
    web_sys::window()
        .ok_or("Нет окна")?
        .session_storage()?
        .ok_or_else(|| JsValue::from_str("Хранилище вкладки недоступно"))
}
fn normalize(input: &str) -> Result<String, JsValue> {
    let raw = input.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let url = Url::new(raw).map_err(|_| "Укажите адрес вида wss://example.org/ws")?;
    let local = matches!(url.hostname().as_str(), "localhost" | "127.0.0.1" | "[::1]");
    if !(url.protocol() == "wss:" || local && url.protocol() == "ws:") {
        return Err("Для удалённого сервера нужен защищённый адрес wss://".into());
    }
    if !url.password().is_empty()
        || !url.username().is_empty()
        || raw.contains(['#', '?'])
        || raw.len() > 512
    {
        return Err("Укажите адрес без пароля и параметров".into());
    }
    if url.pathname() == "/" {
        url.set_pathname("/ws")
    }
    Ok(url.href())
}

#[wasm_bindgen]
pub fn connection_endpoint() -> String {
    storage()
        .ok()
        .and_then(|s| s.get_item(KEY).ok().flatten())
        .and_then(|s| normalize(&s).ok())
        .unwrap_or_default()
}

#[wasm_bindgen]
pub fn use_endpoint(address: &str) -> Result<(), JsValue> {
    let value = normalize(address)?;
    if value.is_empty() {
        storage()?.remove_item(KEY)
    } else {
        storage()?.set_item(KEY, &value)
    }
}
