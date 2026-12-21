use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Default)]
pub struct CallState(zparty_room::call::CallState);

#[wasm_bindgen]
impl CallState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn roster(&mut self, me: &str, data: &str) -> Result<String, JsValue> {
        self.0.roster(me, data).map_err(Into::into)
    }
    pub fn knows(&self, id: &str) -> bool {
        self.0.knows(id)
    }
    pub fn select(&mut self, id: &str, slot: &str, token: &str) -> String {
        self.0.select(id, slot, token)
    }
    pub fn publish(&mut self, screen: Option<String>, music: Option<String>) {
        self.0.publish(screen, music)
    }
    pub fn subscribe(&mut self, id: &str, slot: &str, token: &str, enabled: bool) -> bool {
        self.0.subscribe(id, slot, token, enabled)
    }
    pub fn mask(&self, id: &str) -> u8 {
        self.0.mask(id)
    }
    pub fn count(&self, slot: &str) -> usize {
        self.0.count(slot)
    }
}
