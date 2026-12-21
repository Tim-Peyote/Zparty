mod call;
mod capture;
mod codec;
mod connection;
mod directory;
mod feedback;
mod media;
use zparty_room::sdp;
mod sources;
mod stats;
mod ui;
use wasm_bindgen::prelude::*;
use zparty_room::Room;

#[wasm_bindgen]
#[derive(Default)]
pub struct BrowserRoom(Room);
#[wasm_bindgen]
impl BrowserRoom {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn apply(&mut self, command: &str) -> Option<String> {
        let cmd = serde_json::from_str(command).ok()?;
        serde_json::to_string(&self.0.apply(cmd)?).ok()
    }
}
