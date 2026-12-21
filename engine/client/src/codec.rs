//! Probe once per browser. Never discard a fallback codec or let a slow
//! MediaCapabilities implementation hold up the initial offer.
use crate::media::{get, put, wait};
use js_sys::{Array, Function, Object, Promise, WeakMap};
use std::cell::OnceCell;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;
use web_sys::MediaStreamTrack;
thread_local! {
    static CODECS: OnceCell<Promise> = const { OnceCell::new() };
    static QUALITY: WeakMap = WeakMap::new();
}

#[wasm_bindgen]
pub fn attach_quality(track: &MediaStreamTrack, resolution: u32, fps: u32) -> Result<(), JsValue> {
    let _ = put(track, "contentHint", "motion");
    let settings = track.get_settings();
    let height = get(&settings, "height").as_f64().unwrap_or_default();
    let width = get(&settings, "width").as_f64().unwrap_or_default();
    let original = height.max(width * 9. / 16.);
    let limit = if resolution > 0 {
        resolution as f64
    } else if original > 0. {
        original
    } else {
        2160.
    };
    let q = Object::new();
    put(&q, "resolution", limit)?;
    put(&q, "fps", fps)?;
    QUALITY.with(|m| m.set(track, &q));
    Ok(())
}
pub fn quality(track: &MediaStreamTrack) -> JsValue {
    QUALITY.with(|m| m.get(track))
}

async fn efficient(codec: JsValue, capabilities: JsValue) -> Result<bool, JsValue> {
    let mime = get(&codec, "mimeType");
    if !matches!(
        mime.as_string()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "video/vp8" | "video/vp9" | "video/av1" | "video/h264" | "video/h265"
    ) {
        return Ok(false);
    }
    let video = Object::new();
    put(&video, "contentType", mime)?;
    put(&video, "sdpFmtpLine", get(&codec, "sdpFmtpLine"))?;
    for (field, n) in [
        ("width", 3840),
        ("height", 2160),
        ("framerate", 60),
        ("bitrate", 48_000_000),
    ] {
        put(&video, field, n)?;
    }
    let query = Object::new();
    put(&query, "type", "webrtc")?;
    put(&query, "video", video)?;
    let probe = get(&capabilities, "encodingInfo").dyn_into::<Function>()?;
    let result = wait(probe.call1(&capabilities, &query)?.dyn_into()?).await?;
    Ok(["supported", "smooth", "powerEfficient"]
        .iter()
        .all(|k| get(&result, k).is_truthy()))
}
async fn order() -> Result<JsValue, JsValue> {
    let receiver = get(&js_sys::global(), "RTCRtpReceiver");
    let list = get(&receiver, "getCapabilities")
        .dyn_into::<Function>()?
        .call1(&receiver, &"video".into())?;
    let codecs = get(&list, "codecs").dyn_into::<Array>()?;
    let api = get(
        &web_sys::window().ok_or("Missing window")?.navigator(),
        "mediaCapabilities",
    );
    let probes = Array::new();
    for codec in codecs.iter() {
        let api = api.clone();
        probes.push(&future_to_promise(async move {
            Ok(efficient(codec, api).await.unwrap_or(false).into())
        }));
    }
    let ranked = wait(Promise::all(&probes)).await?.dyn_into::<Array>()?;
    let order = Array::new();
    for preferred in [true, false] {
        for (i, c) in codecs.iter().enumerate() {
            if ranked.get(i as u32).is_truthy() == preferred {
                order.push(&c);
            }
        }
        if order.length() == 0 {
            break;
        }
    }
    Ok(order.into())
}
pub async fn prefer(tx: &JsValue) -> Result<(), JsValue> {
    let apply = get(tx, "setCodecPreferences").dyn_into::<Function>()?;
    let order = CODECS.with(|cache| cache.get_or_init(|| future_to_promise(order())).clone());
    let timeout = Promise::new(&mut |resolve, _| {
        if web_sys::window()
            .and_then(|w| {
                w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 300)
                    .ok()
            })
            .is_none()
        {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        }
    });
    let selected = wait(Promise::race(&Array::of2(&order, &timeout))).await?;
    if get(&selected, "length").is_truthy() {
        apply.call1(tx, &selected)?;
    }
    Ok(())
}
