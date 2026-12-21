use wasm_bindgen::prelude::*;
use web_sys::{AudioBuffer, AudioContext};
use zparty_room::feedback::synthesize;
#[wasm_bindgen]
pub fn render_cue(ctx: &AudioContext, name: &str) -> Result<AudioBuffer, JsValue> {
    let rate = ctx.sample_rate();
    let pcm = synthesize(name, rate.into());
    let buffer = ctx.create_buffer(1, pcm.len() as u32, rate)?;
    buffer.copy_to_channel(&pcm, 0)?;
    Ok(buffer)
}
