use js_sys::{Function, Promise, Reflect};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use web_sys::{MediaDevices, MediaStreamTrack, MediaTrackConstraints};

fn devices() -> Result<MediaDevices, JsValue> {
    web_sys::window()
        .ok_or("Window unavailable")?
        .navigator()
        .media_devices()
}
fn object(value: Value) -> Result<JsValue, JsValue> {
    js_sys::JSON::parse(&value.to_string())
}
fn limits(resolution: u32, fps: u32, track: Option<&MediaStreamTrack>) -> Value {
    let mut video = json!({"frameRate":{"ideal":fps,"max":fps}});
    let dimensions = if resolution > 0 {
        Some((
            (f64::from(resolution) * 16. / 9.).round() as u32,
            resolution,
        ))
    } else {
        track.and_then(|t| {
            let method = Reflect::get(t, &"getCapabilities".into())
                .ok()?
                .dyn_into::<Function>()
                .ok()?;
            let caps = method.call0(t).ok()?;
            let max = |k: &str| {
                let range = Reflect::get(&caps, &k.into()).ok()?;
                Some(Reflect::get(&range, &"max".into()).ok()?.as_f64()? as u32)
            };
            Some((max("width")?, max("height")?))
        })
    };
    if let Some((w, h)) = dimensions
        && w != 0
        && h != 0
    {
        video["width"] = json!({"ideal":w,"max":w});
        video["height"] = json!({"ideal":h,"max":h});
    }
    video
}
// Call synchronously inside the user's click, before returning a Promise:
// browsers require transient user activation for getDisplayMedia.
#[wasm_bindgen]
pub fn capture_display(
    source: &str,
    resolution: u32,
    fps: u32,
    sound: bool,
) -> Result<Promise, JsValue> {
    let audio = json!({"channelCount":{"ideal":2},"echoCancellation":false,"noiseSuppression":false,
        "autoGainControl":false,"restrictOwnAudio":true,"suppressLocalAudioPlayback":false});
    let options = if source == "audio" {
        json!({"video":{"frameRate":{"ideal":1,"max":5}},"audio":audio,"systemAudio":"include","windowAudio":"window","selfBrowserSurface":"exclude"})
    } else {
        if !matches!(source, "monitor" | "window" | "browser") {
            return Err("Unknown surface".into());
        }
        let mut video = limits(resolution, fps, None);
        video["displaySurface"] = source.into();
        json!({"video":video,"audio":if sound{audio}else{Value::Bool(false)},
            "monitorTypeSurfaces":if source=="monitor"{"include"}else{"exclude"},
            "systemAudio":if sound{"include"}else{"exclude"},
            "windowAudio":if sound{"window"}else{"exclude"},
            "selfBrowserSurface":"exclude","surfaceSwitching":"include"})
    };
    devices()?.get_display_media_with_constraints(object(options)?.unchecked_ref())
}
#[wasm_bindgen]
pub fn change_quality(
    track: &MediaStreamTrack,
    resolution: u32,
    fps: u32,
) -> Result<Promise, JsValue> {
    let limits: MediaTrackConstraints =
        object(limits(resolution, fps, Some(track)))?.unchecked_into();
    track.apply_constraints_with_constraints(&limits)
}
fn input(device: &str, mut constraints: Value) -> Value {
    if !device.is_empty() {
        constraints["deviceId"] = json!({"exact":device});
    }
    constraints
}
#[wasm_bindgen]
pub fn capture_device(device: &str, camera: bool) -> Result<Promise, JsValue> {
    let constraints = if camera {
        json!({"video":input(device,json!({"height":{"ideal":720},"frameRate":30}))})
    } else {
        if device.is_empty() {
            return Err("Missing instrument input".into());
        }
        json!({"audio":input(device,json!({"echoCancellation":false,"noiseSuppression":false,"autoGainControl":false,
            "channelCount":{"ideal":2},"sampleRate":{"ideal":48000},"latency":{"ideal":0.01}}))})
    };
    devices()?.get_user_media_with_constraints(object(constraints)?.unchecked_ref())
}
#[wasm_bindgen]
pub fn mic_constraints(
    device: &str,
    echo: bool,
    agc: bool,
    noise: bool,
) -> Result<MediaTrackConstraints, JsValue> {
    Ok(object(input(device,json!({"sampleRate":{"ideal":48000},"channelCount":{"ideal":1},
        "echoCancellation":echo,"autoGainControl":agc,"noiseSuppression":noise,"latency":{"ideal":0.01}})))?.unchecked_into())
}
#[test]
fn matching_monitor_and_window_limits() {
    assert_eq!(limits(1440, 60, None)["width"]["max"], 2560);
    assert_eq!(limits(2160, 30, None)["width"]["max"], 3840);
    assert!(limits(0, 60, None).get("width").is_none());
}
