use wasm_bindgen::prelude::*;
use zparty_room::directory::{self, Channel};

fn random_code() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    web_sys::window()
        .ok_or("Missing window")?
        .crypto()
        .and_then(|c| c.get_random_values_with_u8_array(&mut bytes))
        .map_err(|_| "Randomness unavailable")?;
    Ok(directory::code_from_entropy(bytes))
}
#[wasm_bindgen]
pub fn browser_admission(input: Option<String>) -> Result<String, JsValue> {
    let code = match input {
        Some(s) => s,
        None => random_code()?,
    };
    Ok(serde_json::to_string(&directory::admission(&code)?).unwrap())
}
#[wasm_bindgen]
pub fn digest(value: &str) -> String {
    directory::digest(value)
}

#[wasm_bindgen]
pub fn edit_channels(
    current: &str,
    id: Option<String>,
    title: Option<String>,
) -> Result<String, JsValue> {
    let mut list: Vec<Channel> =
        serde_json::from_str(current).map_err(|_| "Не удалось прочитать список каналов")?;
    directory::edit(&mut list, id, title, random_code).map_err(|e| js_sys::Error::new(&e))?;
    Ok(serde_json::to_string(&list).unwrap())
}
