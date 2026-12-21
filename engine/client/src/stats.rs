//! Read receiver counters directly. No per-participant AudioContext, and no
//! estimates of end-to-end delay from just the network round trip.
use crate::media::{get, put, wait};
use js_sys::{Object, WeakMap};
use std::cell::{Cell, RefCell};
use wasm_bindgen::prelude::*;
use web_sys::{MediaStreamTrack, RtcRtpReceiver};
thread_local! {static RECEIVERS: WeakMap = WeakMap::new();}
pub fn bind(slot: &str, receiver: &RtcRtpReceiver) {
    if slot != "camera"
        && js_sys::Reflect::has(receiver, &"jitterBufferTarget".into()).unwrap_or(false)
    {
        let target = if matches!(slot, "screen" | "system") {
            25
        } else {
            0
        };
        let _ = put(receiver, "jitterBufferTarget", target);
    }
    RECEIVERS.with(|m| m.set(&receiver.track(), receiver));
}
fn receiver(track: &MediaStreamTrack) -> Option<RtcRtpReceiver> {
    RECEIVERS.with(|m| m.get(track).dyn_into().ok())
}
fn number(entry: &JsValue, key: &str) -> Option<f64> {
    get(entry, key).as_f64().filter(|x| x.is_finite())
}
fn find(report: &JsValue, predicate: impl Fn(&JsValue) -> bool) -> Option<JsValue> {
    js_sys::try_iter(report)
        .ok()??
        .flatten()
        .map(|pair| get(&pair, "1"))
        .find(predicate)
}
pub fn rtt(report: JsValue) -> Option<f64> {
    let pair = find(&report, |e| {
        get(e, "type") == "candidate-pair"
            && get(e, "nominated").is_truthy()
            && number(e, "currentRoundTripTime").is_some()
    })?;
    Some((number(&pair, "currentRoundTripTime")? * 1000.).round())
}
async fn inbound(track: &MediaStreamTrack, kind: &str) -> Option<(JsValue, JsValue)> {
    let recv = receiver(track)?;
    if !get(&recv, "getStats").is_function() {
        return None;
    }
    let report = wait(recv.get_stats()).await.ok()?;
    let item = find(&report, |e| {
        get(e, "type") == "inbound-rtp" && get(e, "kind") == kind
    })?;
    Some((report, item))
}

#[wasm_bindgen]
pub async fn receiver_fps(track: MediaStreamTrack) -> Option<f64> {
    let (_, item) = inbound(&track, "video").await?;
    Some(number(&item, "framesPerSecond")?.round())
}

#[wasm_bindgen]
pub struct Activity {
    receiver: RtcRtpReceiver,
    until: Cell<f64>,
}
#[wasm_bindgen]
impl Activity {
    pub fn from_track(track: &MediaStreamTrack) -> Option<Activity> {
        let receiver = receiver(track)?;
        get(&receiver, "getSynchronizationSources")
            .is_function()
            .then(|| Self {
                receiver,
                until: Cell::new(0.),
            })
    }
    pub fn speaking(&self, now: f64) -> bool {
        let source = self.receiver.get_synchronization_sources().get(0);
        if number(&source, "timestamp").is_some_and(|ts| now - ts < 300.)
            && number(&source, "audioLevel").is_some_and(|v| v > 0.018)
        {
            self.until.set(now + 320.);
        }
        now < self.until.get()
    }
}
#[derive(Default)]
struct Counters {
    id: String,
    emitted: Option<f64>,
    delay: Option<f64>,
    lost: Option<f64>,
    received: Option<f64>,
}
impl Counters {
    fn buffer(&self, old: &Self) -> Option<f64> {
        let samples = self.emitted? - old.emitted?;
        let delay = self.delay? - old.delay?;
        (samples > 0. && delay >= 0.).then(|| (delay * 1000. / samples).round())
    }
    fn loss(&self, old: &Self) -> Option<f64> {
        let received = self.received? - old.received?;
        let lost = (self.lost? - old.lost?).max(0.);
        (received >= 0. && lost + received > 0.)
            .then(|| (lost * 1000. / (lost + received)).round() / 10.)
    }
}
#[wasm_bindgen]
#[derive(Default)]
pub struct AudioProbe(RefCell<Option<Counters>>);
#[wasm_bindgen]
impl AudioProbe {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    pub async fn read(&self, track: MediaStreamTrack) -> Result<JsValue, JsValue> {
        let result = Object::new();
        let Some((report, item)) = inbound(&track, "audio").await else {
            return Ok(result.into());
        };
        let now = Counters {
            id: get(&item, "id").as_string().unwrap_or_default(),
            emitted: number(&item, "jitterBufferEmittedCount"),
            delay: number(&item, "jitterBufferDelay"),
            lost: number(&item, "packetsLost"),
            received: number(&item, "packetsReceived"),
        };
        let codec_id = get(&item, "codecId");
        if let Some(codec) = find(&report, |e| {
            get(e, "type") == "codec" && get(e, "id") == codec_id
        }) && let Some(mime) = get(&codec, "mimeType").as_string()
            && let Some(name) = mime.split('/').nth(1)
        {
            put(&result, "codec", name.to_ascii_uppercase())?;
        }
        if let Some(jitter) = number(&item, "jitter") {
            put(&result, "jitter", (jitter * 1000.).round())?;
        }
        if let Some(old) = self.0.borrow().as_ref().filter(|s| s.id == now.id) {
            if let Some(ms) = now.buffer(old) {
                put(&result, "buffer", ms)?;
            }
            if let Some(pct) = now.loss(old) {
                put(&result, "loss", pct)?;
            }
        }
        self.0.replace(Some(now));
        Ok(result.into())
    }
}
#[test]
fn interval_and_counter_reset() {
    let a = Counters {
        emitted: Some(100.),
        delay: Some(2.),
        received: Some(100.),
        lost: Some(3.),
        ..Default::default()
    };
    let b = Counters {
        emitted: Some(200.),
        delay: Some(5.),
        received: Some(198.),
        lost: Some(5.),
        ..Default::default()
    };
    assert_eq!(b.buffer(&a), Some(30.));
    assert_eq!(b.loss(&a), Some(2.));
    assert_eq!(a.buffer(&b), None);
    assert_eq!(a.loss(&b), None);
    assert_eq!(a.loss(&a), None);
}
