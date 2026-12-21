use crate::{codec, sdp};
use js_sys::{Array, Function, Promise, Reflect};
use std::cell::{Cell, RefCell};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    MediaStream, MediaStreamTrack, RtcConfiguration, RtcIceCandidateInit, RtcPeerConnection,
    RtcRtpSender, RtcRtpTransceiver, RtcRtpTransceiverDirection as Direction,
    RtcRtpTransceiverInit, RtcSdpType, RtcSessionDescriptionInit, RtcSignalingState,
};

const SLOTS: [&str; 5] = ["mic", "music", "camera", "screen", "system"];
const SCREEN: usize = 3;
pub(crate) fn get(o: &JsValue, k: &str) -> JsValue {
    Reflect::get(o, &k.into()).unwrap_or(JsValue::UNDEFINED)
}
pub(crate) fn put(o: &JsValue, k: &str, v: impl Into<JsValue>) -> Result<(), JsValue> {
    Reflect::set(o, &k.into(), &v.into()).map(|_| ())
}
pub(crate) async fn wait(p: Promise) -> Result<JsValue, JsValue> {
    JsFuture::from(p).await
}
async fn call(f: &Function, arg: &JsValue) -> Result<(), JsValue> {
    wait(Promise::resolve(&f.call1(&JsValue::UNDEFINED, arg)?))
        .await
        .map(|_| ())
}
#[wasm_bindgen]
pub fn bitrate_limit(resolution: f64, fps: u32) -> u32 {
    let base = match resolution as u32 {
        2160.. => 48,
        1440.. => 36,
        1080.. => 24,
        720.. => 8,
        _ => 4,
    };
    base * if fps == 60 { 1_000_000 } else { 700_000 }
}

// Quality stays per source. Reapply caps whenever replaceTrack swaps a sender.
async fn tune(sender: &RtcRtpSender, slot: usize) -> Result<(), JsValue> {
    let Some(track) = sender.track() else {
        return Ok(());
    };
    let params = sender.get_parameters();
    let enc = get(&get(&params, "encodings"), "0");
    if !enc.is_object() {
        return Ok(());
    }
    let mut fps = 30;
    let rate = match slot {
        0 => 64_000,
        2 => 1_800_000,
        SCREEN => {
            let q = codec::quality(&track);
            if q.is_undefined() {
                return Ok(());
            }
            fps = get(&q, "fps").as_f64().unwrap_or(30.) as u32;
            bitrate_limit(get(&q, "resolution").as_f64().unwrap_or(1080.), fps)
        }
        _ => 256_000,
    };
    put(&enc, "maxBitrate", rate)?;
    if slot == SCREEN || slot == 2 {
        put(&enc, "maxFramerate", fps)?;
    }
    if slot == SCREEN {
        put(&params, "degradationPreference", "maintain-framerate")?;
    }
    if slot != 2 {
        put(&enc, "priority", "high")?;
        put(&enc, "networkPriority", "high")?;
    }
    if wait(sender.set_parameters_with_parameters(&params))
        .await
        .is_err()
    {
        let fallback = sender.get_parameters();
        let enc = get(&get(&fallback, "encodings"), "0");
        if enc.is_object() {
            put(&enc, "maxBitrate", rate)?;
            let _ = wait(sender.set_parameters_with_parameters(&fallback)).await;
        }
    }
    Ok(())
}

#[wasm_bindgen]
pub struct MediaLink {
    pc: RtcPeerConnection,
    offerer: bool,
    presentation: MediaStream,
    negotiated: Cell<bool>,
    pending: RefCell<Vec<RtcIceCandidateInit>>,
}
#[wasm_bindgen]
impl MediaLink {
    #[wasm_bindgen(constructor)]
    pub fn new(config: &RtcConfiguration, offerer: bool) -> Result<MediaLink, JsValue> {
        let pc = RtcPeerConnection::new_with_configuration(config)?;
        let presentation = MediaStream::new()?;
        if offerer {
            for (i, _) in SLOTS.iter().enumerate() {
                let init = RtcRtpTransceiverInit::new();
                init.set_direction(Direction::Sendrecv);
                if i >= SCREEN {
                    init.set_streams(&Array::of1(&presentation));
                }
                pc.add_transceiver_with_str_and_init(
                    if i == 2 || i == SCREEN {
                        "video"
                    } else {
                        "audio"
                    },
                    &init,
                );
            }
        }
        Ok(Self {
            pc,
            offerer,
            presentation,
            negotiated: Cell::new(false),
            pending: RefCell::default(),
        })
    }
    pub fn connection(&self) -> RtcPeerConnection {
        self.pc.clone()
    }

    pub async fn latency(&self) -> Option<f64> {
        crate::stats::rtt(wait(self.pc.get_stats()).await.ok()?)
    }
    pub fn receive(&self, tx: &RtcRtpTransceiver) -> Option<String> {
        let index = self.pc.get_transceivers().index_of(tx, 0);
        let slot = *SLOTS.get(index as usize)?;
        crate::stats::bind(slot, &tx.receiver());
        Some(slot.to_owned())
    }
    pub async fn offer(&self, sync: Function) -> Result<JsValue, JsValue> {
        if !self.offerer {
            return Err("Unexpected offer".into());
        }
        self.describe(sync).await
    }
    pub async fn signal(&self, packet: JsValue, sync: Function) -> Result<JsValue, JsValue> {
        let desc = get(&packet, "desc");
        let ice = get(&packet, "ice");
        if desc.is_object() && !self.negotiated.get() {
            let desc: RtcSessionDescriptionInit = desc.unchecked_into();
            let expected = if self.offerer {
                RtcSdpType::Answer
            } else {
                RtcSdpType::Offer
            };
            if desc.get_type() != expected {
                return Ok(JsValue::UNDEFINED);
            }
            wait(self.pc.set_remote_description(&desc)).await?;
            let transceivers = self.pc.get_transceivers();
            if transceivers.length() != SLOTS.len() as u32 {
                self.pc.close();
                return Err("Unexpected media layout".into());
            }
            let mut answer = JsValue::UNDEFINED;
            if !self.offerer {
                for (i, item) in transceivers.iter().enumerate() {
                    let tx: RtcRtpTransceiver = item.unchecked_into();
                    tx.set_direction(Direction::Sendrecv);
                    if i >= SCREEN {
                        let sender = tx.sender();
                        if let Ok(set) = get(&sender, "setStreams").dyn_into::<Function>() {
                            set.call1(&sender, &self.presentation)?;
                        }
                    }
                }
                answer = self.describe(sync).await?;
            }
            self.negotiated.set(true);
            let pending = self.pending.take();
            for candidate in pending {
                wait(
                    self.pc
                        .add_ice_candidate_with_opt_rtc_ice_candidate_init(Some(&candidate)),
                )
                .await?;
            }
            for (i, item) in transceivers.iter().enumerate() {
                let tx: RtcRtpTransceiver = item.unchecked_into();
                tune(&tx.sender(), i).await?;
            }
            return Ok(answer);
        }
        if ice.is_object() {
            let candidate = ice.unchecked_into();
            if self.negotiated.get() {
                wait(
                    self.pc
                        .add_ice_candidate_with_opt_rtc_ice_candidate_init(Some(&candidate)),
                )
                .await?;
            } else if self.pending.borrow().len() < 100 {
                self.pending.borrow_mut().push(candidate);
            }
        }
        Ok(JsValue::UNDEFINED)
    }
    pub async fn reconcile(&self, tracks: JsValue, subscribed: u8) -> Result<(), JsValue> {
        if self.pc.signaling_state() == RtcSignalingState::Closed {
            return Ok(());
        }
        let mut changed = Vec::new();
        // Issue replaces in the same quantum, keeping screen audio and video paired.
        for (i, item) in self
            .pc
            .get_transceivers()
            .iter()
            .take(SLOTS.len())
            .enumerate()
        {
            let tx: RtcRtpTransceiver = item.unchecked_into();
            let sender = tx.sender();
            let slot = SLOTS[i];
            let mut track = get(&tracks, slot).dyn_into::<MediaStreamTrack>().ok();
            let required = match slot {
                "screen" | "system" => 1,
                "music" => 2,
                _ => 0,
            };
            if required != 0 && subscribed & required == 0 {
                track = None;
            }
            if sender.track() == track {
                continue;
            }
            let result = sender.replace_track(track.as_ref());
            changed.push((i, sender, result));
        }
        for (i, sender, result) in changed {
            wait(result).await?;
            if self.negotiated.get() {
                tune(&sender, i).await?;
            }
        }
        Ok(())
    }
    pub async fn refresh(&self) -> Result<(), JsValue> {
        let screen = self.pc.get_transceivers().get(SCREEN as u32);
        if !screen.is_undefined() {
            let tx: RtcRtpTransceiver = screen.unchecked_into();
            tune(&tx.sender(), SCREEN).await?;
        }
        Ok(())
    }
}
impl MediaLink {
    async fn describe(&self, sync: Function) -> Result<JsValue, JsValue> {
        call(&sync, &JsValue::UNDEFINED).await?;
        let _ = codec::prefer(&self.pc.get_transceivers().get(SCREEN as u32)).await;
        let description = if self.offerer {
            self.pc.create_offer()
        } else {
            self.pc.create_answer()
        };
        let raw: RtcSessionDescriptionInit = wait(description).await?.unchecked_into();
        let desc = RtcSessionDescriptionInit::new(raw.get_type());
        desc.set_sdp(&sdp::tune(&raw.get_sdp().ok_or("Missing SDP")?));
        wait(self.pc.set_local_description(&desc)).await?;
        Ok(desc.into())
    }
}
#[test]
fn fps_caps() {
    assert_eq!(bitrate_limit(1440., 60), 36_000_000);
    assert_eq!(bitrate_limit(2160., 30), 33_600_000);
}
