//! Own the live tracks and in-flight device requests. Browser permission
//! prompts cannot be cancelled, so every completion must prove ownership.
use crate::{
    capture::capture_device,
    codec::attach_quality,
    media::{get, put, wait},
};
use js_sys::{Function, Object, Reflect};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};
use wasm_bindgen::prelude::*;
use web_sys::{MediaStream, MediaStreamTrack as Track};

#[derive(Default)]
struct Requests {
    sequence: u32,
    active: HashMap<String, u32>,
}
impl Requests {
    fn begin(&mut self, slot: &str) -> Option<u32> {
        if slot != "mic" && self.active.contains_key(slot) {
            return None;
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.active.insert(slot.into(), self.sequence);
        Some(self.sequence)
    }
    fn current(&self, slot: &str, ticket: u32) -> bool {
        self.active.get(slot) == Some(&ticket)
    }
    fn finish(&mut self, slot: &str, ticket: u32) -> bool {
        if !self.current(slot, ticket) {
            return false;
        }
        self.active.remove(slot);
        true
    }
}
#[wasm_bindgen]
pub struct Sources {
    tracks: RefCell<Object>,
    checking: Cell<bool>,
    desired: Cell<bool>,
    requests: RefCell<Requests>,
    hooks: JsValue,
}
fn string(p: &JsValue, k: &str) -> String {
    get(p, k).as_string().unwrap_or_default()
}
fn live(t: &Track) -> bool {
    get(t, "readyState") == "live"
}
fn first(s: &MediaStream, video: bool) -> Option<Track> {
    (if video {
        s.get_video_tracks()
    } else {
        s.get_audio_tracks()
    })
    .get(0)
    .dyn_into()
    .ok()
}
fn release(track: &Track) {
    track.set_onended(None);
}
impl Sources {
    fn hook(&self, name: &str) -> Function {
        get(&self.hooks, name).unchecked_into()
    }
    fn track(&self, k: &str) -> Option<Track> {
        get(&self.tracks.borrow(), k).dyn_into().ok()
    }
    fn dispose(&self, t: &Track) {
        release(t);
        if self.hook("disposeTrack").call1(&self.hooks, t).is_err() {
            t.stop();
        }
    }
    fn discard(&self, s: &MediaStream) {
        for t in s.get_tracks().iter() {
            self.dispose(t.unchecked_ref());
        }
    }
    fn remove(&self, slot: &str) {
        if let Some(t) = self.track(slot) {
            self.dispose(&t);
        }
        let _ = Reflect::delete_property(&self.tracks.borrow(), &slot.into());
    }
    fn replace(&self, slot: &str, t: &Track) {
        self.remove(slot);
        let _ = put(&self.tracks.borrow(), slot, t);
        let _ = self.hook("watch").call2(&self.hooks, &slot.into(), t);
    }
    fn changed(&self) {
        let copy = Object::assign(&Object::new(), &self.tracks.borrow());
        let _ = self.hook("changed").call1(&self.hooks, &copy);
    }
    fn notice(&self, msg: &str) {
        let _ = self.hook("notice").call1(&self.hooks, &msg.into());
    }
    fn device(&self, track: &Track) -> Option<String> {
        self.hook("deviceOf")
            .call1(&self.hooks, track)
            .ok()?
            .as_string()
            .filter(|v| !v.is_empty())
    }
    fn duplicate(&self, t: &Track, slots: &[&str]) -> bool {
        let Some(id) = self.device(t) else {
            return false;
        };
        slots
            .iter()
            .filter_map(|s| self.track(s))
            .any(|other| self.device(&other).as_ref() == Some(&id))
    }
    async fn acquire(
        &self,
        slot: &str,
        p: &JsValue,
        display: Option<MediaStream>,
        ticket: u32,
    ) -> Result<MediaStream, &'static str> {
        const DEVICE: &str =
            "Нет доступа к устройству. Проверьте выбор входа и разрешения системы.";
        const SCREEN: &str = "Показ отменён или нет доступа к записи экрана";
        async fn input(id: &str, camera: bool) -> Result<MediaStream, JsValue> {
            wait(capture_device(id, camera)?).await?.dyn_into()
        }
        match slot {
            "screen" => {
                let stream = display.ok_or(SCREEN)?;
                let id = string(p, "screenInput");
                if get(p, "system").is_truthy() && !id.is_empty() {
                    let Some(audio) = input(&id, false).await.ok().and_then(|s| first(&s, false))
                    else {
                        self.discard(&stream);
                        return Err("Выбранный аудиовход недоступен. Показ не начат.");
                    };
                    for old in stream.get_audio_tracks().iter() {
                        let old: &Track = old.unchecked_ref();
                        stream.remove_track(old);
                        old.stop();
                    }
                    stream.add_track(&audio);
                }
                Ok(stream)
            }
            "music" if display.is_some() => {
                let stream = display.unwrap();
                if let Some(t) = first(&stream, false) {
                    let _ = self.hook("computer").call1(&self.hooks, &t);
                }
                Ok(stream)
            }
            "camera" => input(&string(p, "camera"), true).await.map_err(|_| DEVICE),
            "music" => {
                let id = string(p, "music");
                if id.is_empty() {
                    return Err("Сначала выберите вход секвенсора");
                }
                input(&id, false).await.map_err(|_| DEVICE)
            }
            "mic" => {
                let request = self
                    .hook("microphone")
                    .call2(&self.hooks, p, &ticket.into())
                    .map_err(|_| DEVICE)?;
                wait(request.unchecked_into())
                    .await
                    .and_then(|v| v.dyn_into())
                    .map_err(|_| DEVICE)
            }
            _ => Err(DEVICE),
        }
    }
    fn install(&self, slot: &str, p: &JsValue, stream: &MediaStream) -> Result<(), &'static str> {
        let track = first(stream, matches!(slot, "screen" | "camera"))
            .filter(live)
            .ok_or("Источник недоступен или захват остановлен")?;
        if matches!(slot, "mic" | "music") {
            let other = if slot == "mic" { "music" } else { "mic" };
            if self.duplicate(&track, &[other, "system"]) {
                return Err("Этот вход уже передаётся в другом потоке");
            }
            if slot == "mic" {
                self.desired.set(!get(p, "ptt").is_truthy());
                track.set_enabled(self.desired.get() && !self.checking.get());
            }
            let _ = put(
                &track,
                "contentHint",
                if slot == "music" { "music" } else { "speech" },
            );
            if slot == "music" && get(&track.get_settings(), "channelCount").as_f64() == Some(1.) {
                self.notice("Выбранный вход передаёт моно");
            }
        }
        let audio = if slot == "screen" && get(p, "system").is_truthy() {
            first(stream, false).filter(live)
        } else {
            None
        };
        if slot == "screen" {
            if let Some(a) = &audio
                && !string(p, "screenInput").is_empty()
                && self.duplicate(a, &["mic", "music"])
            {
                return Err("Этот вход уже используется. Выберите другой источник звука.");
            }
            let number = |k| get(p, k).as_f64().unwrap_or_default() as u32;
            attach_quality(&track, number("resolution"), number("fps"))
                .map_err(|_| "Не удалось настроить трансляцию")?;
            self.remove("system");
            if let Some(a) = &audio {
                let _ = put(a, "contentHint", "music");
                self.replace("system", a);
            } else if get(p, "system").is_truthy() {
                self.notice("Системный звук недоступен. Передаётся только видео.");
            }
        }
        for item in stream.get_tracks().iter() {
            let t: &Track = item.unchecked_ref();
            if t != &track && audio.as_ref() != Some(t) {
                self.dispose(t);
            }
        }
        self.replace(slot, &track);
        self.changed();
        Ok(())
    }
}
#[wasm_bindgen]
impl Sources {
    #[wasm_bindgen(constructor)]
    pub fn new(hooks: JsValue) -> Self {
        Self {
            tracks: RefCell::new(Object::new()),
            checking: Cell::default(),
            desired: Cell::default(),
            requests: RefCell::default(),
            hooks,
        }
    }
    #[wasm_bindgen(getter)]
    pub fn tracks(&self) -> JsValue {
        self.tracks.borrow().clone().into()
    }
    pub fn monitor(&self, on: bool) {
        self.checking.set(on);
        self.gate(self.desired.get());
    }
    pub fn gate(&self, open: bool) {
        self.desired.set(open);
        let enabled = open && !self.checking.get();
        if let Some(mic) = self.track("mic")
            && mic.enabled() != enabled
        {
            mic.set_enabled(enabled);
            self.changed();
        }
    }
    pub fn stop(&self, slot: &str) {
        self.requests.borrow_mut().active.remove(slot);
        self.remove(slot);
        if slot == "screen" {
            self.remove("system");
        }
        self.changed();
    }
    pub fn release(&self) -> JsValue {
        self.requests.borrow_mut().active.clear();
        let old = self.tracks.replace(Object::new());
        for track in Object::values(&old).iter() {
            release(track.unchecked_ref());
        }
        old.into()
    }
    pub fn clear(&self) {
        let old = self.release();
        for t in Object::values(old.unchecked_ref::<Object>()).iter() {
            self.dispose(t.unchecked_ref());
        }
    }
    pub fn adopt(&self, devices: JsValue) {
        self.clear();
        for slot in ["mic", "camera"] {
            if let Some(t) = get(&devices, slot).dyn_into::<Track>().ok().filter(live) {
                if slot == "mic" {
                    self.desired.set(t.enabled());
                }
                self.replace(slot, &t);
            }
        }
        self.changed();
    }
    pub fn pending_mic(&self) -> bool {
        self.requests.borrow().active.contains_key("mic")
    }
    pub fn is_current(&self, ticket: u32) -> bool {
        self.requests.borrow().current("mic", ticket)
    }
    pub fn begin(&self, slot: &str) -> Option<u32> {
        self.requests.borrow_mut().begin(slot)
    }
    pub async fn start(
        &self,
        slot: String,
        ticket: Option<u32>,
        p: JsValue,
        display: Option<MediaStream>,
    ) {
        let Some(ticket) = ticket.filter(|t| self.requests.borrow().current(&slot, *t)) else {
            if let Some(stream) = display {
                self.discard(&stream);
            }
            return;
        };
        let acquired = self.acquire(&slot, &p, display, ticket).await;
        let current = self.requests.borrow_mut().finish(&slot, ticket);
        match acquired {
            Ok(stream) if !current => self.discard(&stream),
            Ok(stream) => {
                if let Err(msg) = self.install(&slot, &p, &stream) {
                    self.discard(&stream);
                    self.notice(msg);
                }
            }
            Err(msg) if current => self.notice(msg),
            _ => {}
        }
    }
}
#[test]
fn revoked_prompts_cannot_replace_new_devices() {
    let mut r = Requests::default();
    let a = r.begin("mic").unwrap();
    let b = r.begin("mic").unwrap();
    assert!(!r.finish("mic", a));
    assert!(r.finish("mic", b));
    let video = r.begin("screen").unwrap();
    assert!(r.begin("screen").is_none());
    r.active.clear();
    let next = r.begin("screen").unwrap();
    assert!(!r.finish("screen", video));
    assert!(r.finish("screen", next));
}
