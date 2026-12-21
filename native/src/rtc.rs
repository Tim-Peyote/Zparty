use crate::audio::{Frame, Mixer, Pcm, Slot};
use crate::video;
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;
use webrtc::{
    api::{
        APIBuilder,
        interceptor_registry::register_default_interceptors,
        media_engine::{MIME_TYPE_OPUS, MediaEngine},
    },
    ice_transport::{ice_candidate::RTCIceCandidateInit, ice_server::RTCIceServer},
    interceptor::registry::Registry,
    media::Sample,
    peer_connection::{
        RTCPeerConnection,
        configuration::RTCConfiguration,
        sdp::{sdp_type::RTCSdpType, session_description::RTCSessionDescription},
    },
    rtp_transceiver::rtp_codec::RTCRtpCodecCapability,
    track::track_local::track_local_static_sample::TrackLocalStaticSample,
};
use zparty_room::sdp;

pub struct Peer {
    pc: Arc<RTCPeerConnection>,
    mic: Arc<TrackLocalStaticSample>,
    music: Arc<TrackLocalStaticSample>,
    system: Arc<TrackLocalStaticSample>,
    screen: Arc<TrackLocalStaticSample>,
    camera: Arc<TrackLocalStaticSample>,
    pub camera_key: video::Selection,
    pub selection: video::Selection,
    pending: Vec<RTCIceCandidateInit>,
    listen: Arc<AtomicU8>,
    queues: [Pcm; 3],
    pub gains: [Arc<AtomicU8>; 3],
    offerer: bool,
}
fn audio_track(slot: &str) -> Arc<TrackLocalStaticSample> {
    Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: MIME_TYPE_OPUS.to_owned(),
            clock_rate: 48000,
            channels: 2,
            sdp_fmtp_line: "minptime=10;useinbandfec=1".to_owned(),
            ..Default::default()
        },
        slot.into(),
        slot.into(),
    ))
}
impl Peer {
    // A publisher may stop sending immediately after unsubscribe. Drain here
    // instead of waiting for another incoming packet to clear stale PCM.
    pub fn select_audio(&self, mask: u8) {
        let removed = self.listen.swap(mask, Ordering::AcqRel) & !mask;
        for (index, queue) in self.queues.iter().enumerate() {
            if removed & (1 << index) != 0 {
                while queue.pop().is_some() {}
            }
        }
    }
    pub async fn new(
        to: &str,
        offerer: bool,
        events: mpsc::Sender<Value>,
        mixer: Mixer,
        local: bool,
        pictures: video::Sink,
    ) -> Result<Self> {
        let mut engine = MediaEngine::default();
        engine.register_default_codecs()?;
        let registry = register_default_interceptors(Registry::new(), &mut engine)?;
        let api = APIBuilder::new()
            .with_media_engine(engine)
            .with_interceptor_registry(registry)
            .build();
        let mut config = RTCConfiguration::default();
        if !local {
            config.ice_servers.push(RTCIceServer {
                urls: vec!["stun:stun.l.google.com:19302".into()],
                ..Default::default()
            });
        }
        let pc = Arc::new(api.new_peer_connection(config).await?);
        let target = to.to_owned();
        pc.on_ice_candidate(Box::new(move |candidate| {
            let target = target.clone();
            let tx = events.clone();
            Box::pin(async move {
                if let Some(c) = candidate.and_then(|c| c.to_json().ok()) {
                    let _ = tx
                        .send(json!({"type":"rtc","to":target,"signal":{"ice":c}}))
                        .await;
                }
            })
        }));
        let listen = Arc::new(AtomicU8::new(0));
        let gate = listen.clone();
        let queues = std::array::from_fn(|_| mixer.source());
        let incoming = queues.clone();
        let gains = std::array::from_fn(|_| Arc::new(AtomicU8::new(100)));
        let levels = gains.clone();
        let selection = video::Selection::default();
        let screen_key = selection.clone();
        let camera_key = video::Selection::default();
        let cam = camera_key.clone();
        let connection = Arc::downgrade(&pc);
        pc.on_track(Box::new(move |track, _, tx| {
            let picture_tx = pictures.clone();
            let connection = connection.clone();
            let key = screen_key.clone();
            let camera = cam.clone();
            let queues = incoming.clone();
            let levels = levels.clone();
            let gate = gate.clone();
            // webrtc-rs serializes callbacks on this peer. Release the callback
            // immediately so the first live input cannot block all other tracks.
            tokio::spawn(async move {
                let Some(mid) = tx.mid().and_then(|id| id.parse::<u8>().ok()) else {
                    return;
                };
                if matches!(mid, 2 | 3)
                    && track
                        .codec()
                        .capability
                        .mime_type
                        .eq_ignore_ascii_case("video/H264")
                {
                    video::receive(
                        track,
                        if mid == 2 { camera } else { key },
                        picture_tx,
                        connection,
                    )
                    .await;
                    return;
                }
                if !matches!(mid, 0 | 1 | 4)
                    || !track
                        .codec()
                        .capability
                        .mime_type
                        .eq_ignore_ascii_case(MIME_TYPE_OPUS)
                {
                    return;
                }
                let Ok(mut decoder) = opus::Decoder::new(48000, opus::Channels::Stereo) else {
                    return;
                };
                let index = usize::from(mid.min(2));
                let queue = &queues[index];
                let mut pcm = [0f32; 11520];
                let bit = match mid {
                    0 => 1,
                    1 => 2,
                    _ => 4,
                };
                let mut previous = None;
                while let Ok((packet, _)) = track.read_rtp().await {
                    if gate.load(Ordering::Acquire) & bit == 0 {
                        while queue.pop().is_some() {}
                        previous = None;
                        continue;
                    }
                    let gain = f32::from(levels[index].load(Ordering::Relaxed)) / 100.;
                    let seq = packet.header.sequence_number;
                    if let Some(last) = previous {
                        let step = seq.wrapping_sub(last);
                        if step == 0 || step > 32768 {
                            continue;
                        }
                        // Recover a single missing Opus packet from the next
                        // frame where possible. Opus falls back to concealment
                        // for streams without FEC. Never wait for more data.
                        if step == 2
                            && let Ok(duration @ 120..=2880) = decoder.get_last_packet_duration()
                            && let Ok(n) = decoder.decode_float(
                                &packet.payload,
                                &mut pcm[..duration as usize * 2],
                                true,
                            )
                            && gate.load(Ordering::Acquire) & bit != 0
                        {
                            for pair in pcm[..2 * n].as_chunks::<2>().0 {
                                queue.force_push([pair[0] * gain, pair[1] * gain]);
                            }
                        }
                    }
                    previous = Some(seq);
                    if let Ok(n) = decoder.decode_float(&packet.payload, &mut pcm, false)
                        && gate.load(Ordering::Acquire) & bit != 0
                    {
                        for pair in pcm[..2 * n].as_chunks::<2>().0 {
                            queue.force_push([pair[0] * gain, pair[1] * gain]);
                        }
                    }
                    if gate.load(Ordering::Acquire) & bit == 0 {
                        while queue.pop().is_some() {}
                        previous = None;
                    }
                }
            });
            Box::pin(async {})
        }));
        let mic = audio_track("mic");
        let music = audio_track("music");
        let system = audio_track("system");
        let codec = webrtc::rtp_transceiver::rtp_codec::RTCRtpCodecParameters {
            capability: RTCRtpCodecCapability {
                mime_type: "video/H264".into(),
                clock_rate: 90000,
                sdp_fmtp_line:
                    "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f".into(),
                rtcp_feedback: vec![
                    webrtc::rtp_transceiver::RTCPFeedback {
                        typ: "nack".into(),
                        parameter: String::new(),
                    },
                    webrtc::rtp_transceiver::RTCPFeedback {
                        typ: "nack".into(),
                        parameter: "pli".into(),
                    },
                ],
                ..Default::default()
            },
            // As answerer, let the media engine use the H.264 payload type from the offer.
            payload_type: if offerer { 125 } else { 0 },
            ..Default::default()
        };
        let camera = Arc::new(TrackLocalStaticSample::new(
            codec.capability.clone(),
            "camera".into(),
            "camera".into(),
        ));
        let screen = Arc::new(TrackLocalStaticSample::new(
            codec.capability.clone(),
            "screen".into(),
            "screen".into(),
        ));
        // All clients negotiate the same five m-lines. A silent track never emits RTP.
        for slot in 0..5 {
            let tr = match slot {
                0 => pc.add_transceiver_from_track(mic.clone(), None).await?,
                1 => pc.add_transceiver_from_track(music.clone(), None).await?,
                3 => pc.add_transceiver_from_track(screen.clone(), None).await?,
                2 => pc.add_transceiver_from_track(camera.clone(), None).await?,
                _ => pc.add_transceiver_from_track(system.clone(), None).await?,
            };
            if matches!(slot, 2 | 3) {
                tr.set_codec_preferences(vec![codec.clone()]).await?;
            }
            let sender = tr.sender().await;
            tokio::spawn(async move { while sender.read_rtcp().await.is_ok() {} });
        }
        Ok(Self {
            pc,
            screen,
            camera,
            camera_key,
            system,
            selection,
            mic,
            music,
            listen,
            queues,
            gains,
            offerer,
            pending: Vec::new(),
        })
    }
    async fn describe(&self, mut desc: RTCSessionDescription) -> Result<Value> {
        self.pc.set_local_description(desc.clone()).await?;
        desc.sdp = sdp::tune(&desc.sdp);
        Ok(json!({"desc":desc}))
    }
    pub async fn offer(&self) -> Result<Value> {
        self.describe(self.pc.create_offer(None).await?).await
    }
    pub async fn signal(&mut self, signal: &Value) -> Result<Option<Value>> {
        if signal["desc"].is_object() {
            let desc: RTCSessionDescription = serde_json::from_value(signal["desc"].clone())?;
            ensure!(
                desc.sdp_type
                    == if self.offerer {
                        RTCSdpType::Answer
                    } else {
                        RTCSdpType::Offer
                    },
                "Неверное описание потока"
            );
            ensure!(
                desc.sdp.lines().filter(|l| l.starts_with("m=")).count() == 5,
                "Несовместимый набор потоков"
            );
            self.pc.set_remote_description(desc).await?;
            let answer = if !self.offerer {
                Some(self.describe(self.pc.create_answer(None).await?).await?)
            } else {
                None
            };
            for ice in self.pending.drain(..) {
                let _ = self.pc.add_ice_candidate(ice).await;
            }
            return Ok(answer);
        }
        if signal["ice"].is_object() {
            let ice = serde_json::from_value(signal["ice"].clone())?;
            if self.pc.remote_description().await.is_some() {
                self.pc.add_ice_candidate(ice).await?;
            } else if self.pending.len() < 128 {
                self.pending.push(ice);
            }
        }
        Ok(None)
    }
    pub async fn send(&self, frame: &Frame) -> Result<()> {
        let tx = match frame.slot {
            Slot::Mic => &self.mic,
            Slot::Party => &self.music,
            Slot::System => &self.system,
        };
        tx.write_sample(&Sample {
            data: frame.bytes.clone().into(),
            duration: Duration::from_millis(10),
            ..Default::default()
        })
        .await?;
        Ok(())
    }
    pub async fn video(&self, sample: &Sample, camera: bool) -> Result<()> {
        let track = if camera { &self.camera } else { &self.screen };
        track.write_sample(sample).await?;
        Ok(())
    }
    pub async fn close(&self) {
        let _ = self.pc.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opus::{Application, Channels, Encoder};
    #[tokio::test]
    async fn encrypted_opus_reaches_only_selected_receiver() {
        let (a_tx, mut a_rx) = mpsc::channel(128);
        let (b_tx, mut b_rx) = mpsc::channel(128);
        let output = Mixer::default();
        let mut a = Peer::new(
            "b",
            true,
            a_tx,
            Mixer::default(),
            true,
            async_channel::bounded(1).0,
        )
        .await
        .unwrap();
        let mut b = Peer::new(
            "a",
            false,
            b_tx,
            output.clone(),
            true,
            async_channel::bounded(1).0,
        )
        .await
        .unwrap();
        let offer = a.offer().await.unwrap();
        let answer = b.signal(&offer).await.unwrap().unwrap();
        a.signal(&answer).await.unwrap();
        let mut encoder = Encoder::new(48000, Channels::Stereo, Application::LowDelay).unwrap();
        let tone: Vec<f32> = (0..960)
            .map(|i| ((i / 2) as f32 * std::f32::consts::TAU / 48.).sin() * 0.5)
            .collect();
        let mut clock = tokio::time::interval(Duration::from_millis(10));
        let mut samples = 0;
        tokio::time::timeout(Duration::from_secs(12),async{
            loop{
                tokio::select!{
                    Some(m)=a_rx.recv()=>{b.signal(&m["signal"]).await.unwrap();}
                    Some(m)=b_rx.recv()=>{a.signal(&m["signal"]).await.unwrap();}
                    _=clock.tick()=>{
                        if a.pc.connection_state()!=webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState::Connected{continue}
                        let frame=Frame{generation:0,slot:Slot::Party,bytes:encoder.encode_vec_float(&tone,1275).unwrap()};
                        a.send(&frame).await.unwrap();
                        samples+=1;
                        if samples==24{
                            assert!(!output.heard());
                            b.select_audio(2);
                        }else if samples>24 && output.heard(){break;}
                    }
                }
            }
        }).await.expect("No decoded audio after selection");
        b.select_audio(0);
        assert!(!output.heard(), "pending stereo samples after unsubscribe");
        a.close().await;
        b.close().await;
    }
}
