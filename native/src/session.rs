use crate::{
    audio::{self, Frame, Input, Mixer, Slot},
    protocol::{Handshake, Join, random_code},
    rtc::Peer,
    video::{self, Broadcast, Packet, Share},
};
use anyhow::{Result, bail};

use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{sleep, timeout},
};

use zparty_room::call::CallState;

#[derive(Clone, Deserialize, Debug, Default)]
pub struct Member {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub login: String,
    pub active: Vec<String>,
    pub streams: HashMap<String, String>,
}
impl Member {
    pub fn live(&self, key: &str) -> bool {
        self.active.iter().any(|k| k == key)
    }
}
#[derive(Debug)]
pub enum Event {
    Ready {
        title: String,
        code: String,
        id: String,
    },
    Roster(Vec<Member>),
    Chat {
        author: String,
        body: String,
        gif: Option<String>,
        mine: bool,
    },
    Status {
        mic: bool,
        music: bool,
        audience: usize,
        sharing: bool,
        camera: bool,
        viewers: usize,
        watching: Vec<String>,
    },
    Notice(String),
    Closed(String),
}
pub enum Command {
    Chat(String),
    Cue(&'static str, u8),
    Gif(crate::gifs::Gif),
    Profile(Option<crate::identity::Identity>, String),
    Input {
        music: bool,
        device: Option<String>,
    },
    Listen(String, String),
    Watch(String, String),
    Share(Option<Share>),
    Camera(Option<video::Camera>),
    Deaf(bool),
    Volume(u8),
    Gain(String, usize, u8),
    Output(String),
    Processing(u8),
    Leave,
    #[cfg(test)]
    Probe(tokio::sync::oneshot::Sender<bool>),
    #[cfg(test)]
    SendTestTone,
}
// Hardware callbacks only read the atomic flag. Key releases bypass the command queue.
pub struct VoiceGate {
    open: std::sync::atomic::AtomicBool,
    changed: tokio::sync::Notify,
}
impl VoiceGate {
    fn new() -> Self {
        Self {
            open: true.into(),
            changed: tokio::sync::Notify::new(),
        }
    }
    pub fn set(&self, open: bool) {
        if self.open.swap(open, Ordering::AcqRel) != open {
            self.changed.notify_one();
        }
    }
    pub(crate) fn allows(&self, slot: Slot) -> bool {
        slot != Slot::Mic || self.open.load(Ordering::Acquire)
    }
}
#[test]
fn push_to_talk_only_gates_voice() {
    let gate = VoiceGate::new();
    assert!(gate.allows(Slot::Mic));
    for open in [false, true, false] {
        gate.set(open);
        assert_eq!(gate.allows(Slot::Mic), open);
        assert!(gate.allows(Slot::Party) && gate.allows(Slot::System));
    }
}
pub struct Connection {
    pub gate: Arc<VoiceGate>,
    pub commands: mpsc::Sender<Command>,
    pub pictures: async_channel::Receiver<video::Picture>,
    pub events: async_channel::Receiver<Event>,
}
pub fn connect(options: Join, processing: u8) -> Connection {
    connect_signed(options, processing, None)
}
pub fn connect_signed(
    options: Join,
    processing: u8,
    identity: Option<crate::identity::Identity>,
) -> Connection {
    let (commands, rx) = mpsc::channel(64);
    let (tx, events) = async_channel::bounded(256);
    let (screen_tx, pictures) = async_channel::bounded(1);
    let gate = Arc::new(VoiceGate::new());
    let input_gate = gate.clone();
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(anyhow::Error::from)
            .and_then(|rt| {
                rt.block_on(run(
                    options, processing, rx, &tx, screen_tx, identity, input_gate,
                ))
            });
        if let Err(e) = result {
            let _ = tx.send_blocking(Event::Closed(e.to_string()));
        }
    });
    Connection {
        gate,
        commands,
        events,
        pictures,
    }
}
struct Call {
    gate: Arc<VoiceGate>,
    pictures: video::Sink,
    screen: Option<Broadcast>,
    camera: Option<video::Camera>,
    state: CallState,
    members: Vec<Member>,
    peers: HashMap<String, Peer>,
    watching: Vec<String>,
    sources: [Option<Input>; 3],
    generation: [u64; 3],
    token: Option<String>,
    mixer: Mixer,
    cue: Option<audio::Pcm>,
    output: Option<cpal::Stream>,
    output_name: String,
    rtc: mpsc::Sender<Value>,
    local: bool,
    me: String,
}
impl Call {
    fn status(&self) -> Event {
        Event::Status {
            mic: self.sources[0].is_some(),
            music: self.sources[1].is_some(),
            audience: self.state.count("music"),
            sharing: self.screen.is_some(),
            camera: self.camera.is_some(),
            viewers: self.state.count("screen"),
            watching: self.watching.clone(),
        }
    }
    fn gates(&self) {
        for m in &self.members {
            if let Some(peer) = self.peers.get(&m.id) {
                let voice = u8::from(m.live("mic"));
                let listen = m
                    .streams
                    .get("music")
                    .is_some_and(|t| self.watching.contains(&format!("{}:music:{t}", m.id)));
                let screen = m
                    .streams
                    .get("screen")
                    .map(|t| format!("{}:screen:{t}", m.id))
                    .filter(|k| self.watching.contains(k));
                let system = screen.is_some() && m.live("system");
                *peer.selection.lock().unwrap() = screen;
                *peer.camera_key.lock().unwrap() = m.live("camera").then(|| m.id.clone());
                peer.select_audio(voice | (u8::from(listen) << 1) | (u8::from(system) << 2));
            }
        }
    }
    async fn link(&mut self, id: &str) -> Result<()> {
        if self.peers.contains_key(id) || !self.state.knows(id) {
            return Ok(());
        }
        let offerer = self.me.as_str() < id;
        let peer = Peer::new(
            id,
            offerer,
            self.rtc.clone(),
            self.mixer.clone(),
            self.local,
            self.pictures.clone(),
        )
        .await?;
        if offerer {
            let signal = peer.offer().await?;
            self.rtc
                .try_send(json!({"type":"rtc","to":id,"signal":signal}))?;
        }
        self.peers.insert(id.into(), peer);
        self.gates();
        Ok(())
    }
    async fn roster(&mut self, data: &Value) -> Result<()> {
        #[derive(Deserialize)]
        struct Plan {
            connect: Vec<String>,
            remove: Vec<String>,
            watching: Vec<String>,
        }
        let plan: Plan = serde_json::from_str(
            &self
                .state
                .roster(&self.me, &data.to_string())
                .map_err(anyhow::Error::msg)?,
        )?;
        self.members = serde_json::from_value(data.clone())?;
        self.watching = plan.watching;
        if !plan.remove.is_empty()
            && let Some(s) = &self.screen
        {
            s.viewers(self.state.count("screen"));
        }
        for id in plan.remove {
            if let Some(peer) = self.peers.remove(&id) {
                peer.close().await;
            }
        }
        for id in plan.connect {
            self.link(&id).await?;
        }
        self.gates();
        if let Some(camera) = &self.camera {
            camera.capture.viewers(self.peers.len());
        }
        Ok(())
    }
    fn capture(
        &mut self,
        slot: Slot,
        name: Option<String>,
        options: Arc<AtomicU8>,
        audio: mpsc::Sender<Frame>,
    ) -> Result<Value> {
        let index = slot as usize;
        let seq = self.generation[index] + 1;
        if name.is_some() && slot != Slot::Mic {
            self.cue = None;
        }
        let input = if let Some(name) = name {
            let label = audio::input_name(&name)?;
            if self
                .sources
                .iter()
                .enumerate()
                .any(|(i, input)| i != index && input.as_ref().is_some_and(|s| s.name == label))
            {
                bail!("Этот вход уже передаётся в другом потоке");
            }
            Some(audio::input(
                &name,
                slot,
                seq,
                options,
                audio,
                self.gate.clone(),
            )?)
        } else {
            None
        };
        if slot == Slot::Party {
            self.token = if input.is_some() {
                Some(random_code()?)
            } else {
                None
            };
        }
        self.generation[index] = seq;
        self.sources[index] = input;
        Ok(self.publish())
    }
    fn stop_screen(&mut self) {
        self.screen = None;
        self.sources[2] = None;
        self.generation[2] += 1;
    }
    fn publish(&mut self) -> Value {
        let token = self
            .screen
            .as_ref()
            .filter(|s| s.ready)
            .map(|s| s.token.clone());
        self.state.publish(token.clone(), self.token.clone());
        let mut active = vec![];
        if self.camera.is_some() {
            active.push("camera");
        }
        if self.sources[0].is_some() && self.gate.allows(Slot::Mic) {
            active.push("mic");
        }
        if self.token.is_some() {
            active.push("music");
        }
        if token.is_some() {
            active.push("screen");
            if self.sources[2].is_some() || cfg!(test) && self.token.is_some() {
                active.push("system");
            }
        }
        let surface = self.screen.as_ref().map(|s| s.surface);
        json!({"type":"active","surface":surface,"streams":{"music":self.token,"screen":token},"active":active})
    }
}

async fn run(
    join: Join,
    processing: u8,
    mut commands: mpsc::Receiver<Command>,
    events: &async_channel::Sender<Event>,
    pictures: video::Sink,
    identity: Option<crate::identity::Identity>,
    gate: Arc<VoiceGate>,
) -> Result<()> {
    let endpoint = join.endpoint.clone();
    let local = endpoint.starts_with("ws:") || cfg!(test) && endpoint.starts_with("peer-test:");
    // The local broker lives only for the lifetime of the hosting client.
    // Never open a LAN listener or choose a fallback for a remote endpoint.
    if join.code.is_none() && endpoint == "ws://127.0.0.1:8787/ws" {
        match tokio::net::TcpListener::bind("127.0.0.1:8787").await {
            Ok(listener) => {
                tokio::spawn(zparty_server::serve(listener, None));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut handshake = Handshake::new(join, identity)?;
    let mut transport = crate::transport::Transport::start(endpoint, &handshake);
    let (rtc_tx, mut rtc) = mpsc::channel(512);
    let (audio_tx, mut audio) = mpsc::channel(8);
    let (video_tx, mut packets) = mpsc::channel(3);
    let mut call = Call {
        gate: gate.clone(),
        pictures,
        screen: None,
        camera: None,
        state: CallState::default(),
        members: Vec::new(),
        peers: HashMap::new(),
        watching: Vec::new(),
        sources: [None, None, None],
        generation: [0, 0, 0],
        token: None,
        mixer: Mixer::default(),
        cue: None,
        output: None,
        output_name: String::new(),
        rtc: rtc_tx,
        local,
        me: String::new(),
    };
    let options = Arc::new(AtomicU8::new(processing));
    let deadline = sleep(Duration::from_secs(18));
    tokio::pin!(deadline);
    macro_rules! send {
        ($p:expr) => {{
            timeout(Duration::from_secs(5), transport.tx.send($p)).await??;
        }};
    }
    macro_rules! emit {($e:expr)=>{events.try_send($e).map_err(|_|anyhow::anyhow!("Потеряно соединение с клиентом"))?}}
    loop {
        tokio::select! {
            _=&mut deadline,if !handshake.joined=>bail!("Сервер не подтвердил вход"),
            cmd=commands.recv()=>match cmd{
                Some(Command::Leave)|None=>break,
                #[cfg(test)]
                Some(Command::Probe(result))=>{let _=result.send(call.mixer.heard());}
                #[cfg(test)]
                Some(Command::SendTestTone)=>{
                    let token=random_code()?;
                    call.token=Some(token);send!(call.publish());
                    tokio::spawn(interop::tone(audio_tx.clone(),Slot::Party,0));
                }
                Some(Command::Processing(mode))=>options.store(mode,Ordering::Relaxed),
                _ if !handshake.joined=>continue,
                Some(Command::Cue(cue,level))=>{
                    if cfg!(test)||level==0||call.sources[1].is_some()||call.sources[2].is_some()||call.mixer.1.load(Ordering::Acquire){continue}
                    if call.output.is_none(){call.output=call.mixer.open(&call.output_name).ok();}
                    if call.output.is_some(){
                        let samples=zparty_room::feedback::synthesize(cue,48000.);
                        let pcm=call.mixer.queue(samples.len().max(1));
                        for sample in samples{let _=pcm.push([sample*0.0045*f32::from(level.min(100));2]);}
                        call.cue=Some(pcm);
                    }
                }
                Some(Command::Profile(user,name))=>{let badge=handshake.update_profile(user,&name)?;send!(badge);}
                Some(Command::Gif(g)) if crate::gifs::valid(&g.id)=>{send!(json!({"type":"chat","body":g.title,"gif":g.id}));}
                Some(Command::Gif(_))=>{}
                Some(Command::Chat(body))=>{send!(json!({"type":"chat","body":body}));}
                Some(Command::Input{music,device})=>{
                    match call.capture(if music{Slot::Party}else{Slot::Mic},device,options.clone(),audio_tx.clone()){
                        Ok(p)=>{send!(p);emit!(call.status());}
                        Err(e)=>emit!(Event::Notice(e.to_string()))
                    }
                }
                Some(Command::Output(name))=>{
                    if call.output.is_none() {
                        call.output_name=name;
                    } else if call.output_name!=name {
                        match call.mixer.open(&name) {
                            Ok(stream)=>{call.output=Some(stream);call.output_name=name;}
                            Err(e)=>emit!(Event::Notice(e.to_string())),
                        }
                    }
                }
                Some(Command::Gain(id,index,level))=>{
                    if let Some(gain)=call.peers.get(&id).and_then(|p|p.gains.get(index)){gain.store(level.min(100),Ordering::Relaxed);}
                }
                Some(Command::Volume(n))=>call.mixer.2.store(100-n.min(100),Ordering::Release),
                Some(Command::Deaf(muted))=>call.mixer.1.store(muted,Ordering::Release),
                Some(Command::Camera(camera))=>{
                    call.camera=camera;
                    if let Some(c)=&call.camera{c.capture.viewers(call.peers.len());}
                    send!(call.publish());emit!(call.status());
                }
                Some(Command::Share(source))=>{
                    if let Some(share)=source{
                        if let Err(e)=call.capture(Slot::System,share.audio.clone(),options.clone(),audio_tx.clone()){
                            emit!(Event::Notice(e.to_string()));continue
                        }
                        match Broadcast::start(share,video_tx.clone()){
                            Ok(s)=>call.screen=Some(s),
                            Err(e)=>{call.stop_screen();send!(call.publish());emit!(call.status());emit!(Event::Notice(e.to_string()));continue}
                        }
                    }else{call.stop_screen();}
                    send!(call.publish());emit!(call.status());
                }
                Some(cmd @ (Command::Watch(..)|Command::Listen(..)))=>{
                    let (id,token,slot)=match cmd{Command::Watch(id,t)=>(id,t,"screen"),Command::Listen(id,t)=>(id,t,"music"),_=>unreachable!()};
                    let need_audio=slot=="music"||call.members.iter().any(|m|m.id==id&&m.live("system"));
                    if need_audio && !cfg!(test) && call.output.is_none(){
                        match call.mixer.open(&call.output_name){Ok(stream)=>call.output=Some(stream),Err(e)=>{emit!(Event::Notice(e.to_string()));if slot=="music"{continue}}}
                    }
                    let selection:Value=serde_json::from_str(&call.state.select(&id,slot,&token))?;
                    call.watching=serde_json::from_value(selection["watching"].clone())?;
                    call.link(&id).await?;
                    call.gates();
                    for mut action in selection["actions"].as_array().cloned().unwrap_or_default(){
                        action["type"]=json!("subscribe");
                        send!(action);
                    }
                    emit!(call.status());
                }
            },
            captured=async{call.camera.as_mut().unwrap().packets.recv().await},if call.camera.is_some()=>{
                match captured{
                    Some((_,Packet::Encoded(bytes,duration)))=>{
                        let sample=webrtc::media::Sample{data:bytes.into(),duration,..Default::default()};
                        for peer in call.peers.values(){let _=peer.video(&sample,true).await;}
                    }
                    Some((_,Packet::Ready))=>{}
                    _=>{call.camera=None;send!(call.publish());emit!(call.status());emit!(Event::Notice("Камера отключена".into()));}
                }
            }
            Some((token,packet))=packets.recv()=>{
                let Some(screen)=call.screen.as_mut().filter(|s|s.token==token) else{continue};
                match packet{
                    Packet::Ready=>{screen.ready=true;
                        #[cfg(test)] if call.token.is_some(){tokio::spawn(interop::tone(audio_tx.clone(),Slot::System,call.generation[2]));}
                        send!(call.publish());emit!(call.status());}
                    Packet::End(reason)=>{call.stop_screen();send!(call.publish());emit!(call.status());emit!(Event::Notice(format!("Показ остановлен · {reason}")));}
                    Packet::Encoded(bytes,duration)=>{
                        let sample=webrtc::media::Sample{data:bytes.into(),duration,..Default::default()};
                        for (id,peer) in &call.peers{if call.state.mask(id)&1!=0{let _=peer.video(&sample,false).await;}}
                    }
                }
            }
            Some(packet)=rtc.recv()=>{send!(packet);}
            _=gate.changed.notified(), if handshake.joined=>{
                if call.sources[0].is_some(){send!(call.publish());}
            }
            Some(frame)=audio.recv()=>{
                if !gate.allows(frame.slot){continue;}
                if call.generation[frame.slot as usize]!=frame.generation{continue;}
                for (id,peer) in &call.peers{
                    if frame.slot.sends_to(call.state.mask(id)) {let _=peer.send(&frame).await;}
                }
            },
            msg=transport.rx.recv()=>{
                let Some(p)=msg else{return transport.ended().await;};
                let was_joined=handshake.joined;
                if let Some(reply)=handshake.handle(&p)?{send!(reply);}
                if !was_joined && handshake.joined{
                    call.me=handshake.id.clone();
                    emit!(Event::Ready{title:handshake.title.clone(),code:handshake.code.clone(),id:handshake.id.clone()});
                }
                if !handshake.joined{continue}
                let from=p["from"].as_str().unwrap_or_default();
                match p["type"].as_str().unwrap_or_default(){
                    "roster"=>{
                        call.roster(&p["members"]).await?;
                        if !cfg!(test) && call.output.is_none() && call.members.iter().any(|m|m.id!=call.me && m.live("mic")){
                            match call.mixer.open(&call.output_name){Ok(stream)=>call.output=Some(stream),Err(e)=>emit!(Event::Notice(e.to_string()))}
                        }
                        emit!(Event::Roster(call.members.clone()));
                        emit!(call.status());
                    }
                    "chat"=>{
                        if let Some(author)=call.members.iter().find(|m|p["author"]==m.id){
                            emit!(Event::Chat{author:author.name.clone(),mine:author.id==call.me,gif:p["gif"].as_str().filter(|id|crate::gifs::valid(id)).map(str::to_owned),body:p["body"].as_str().unwrap_or_default().into()});
                        }
                    }
                    "subscribe" if call.state.subscribe(from,p["slot"].as_str().unwrap_or_default(),p["token"].as_str().unwrap_or_default(),p["enabled"]==true)=>{
                        call.link(from).await?;
                        if p["slot"]=="screen" && let Some(s)=&call.screen{s.viewers(call.state.count("screen"));}
                        emit!(call.status());
                    }
                    "rtc" if call.state.knows(from)=>{
                        call.link(from).await?;
                        if let Some(peer)=call.peers.get_mut(from){
                            match peer.signal(&p["signal"]).await{
                                Ok(Some(signal))=>{send!(json!({"type":"rtc","to":from,"signal":signal}));}
                                Ok(None)=>{}
                                Err(_)=>emit!(Event::Notice("Не удалось согласовать медиапоток".into()))
                            }
                        }
                    }
                    _=>{}
                }
            }
        }
    }
    drop(call.sources);
    for (_, peer) in call.peers {
        peer.close().await;
    }
    drop(transport.tx);
    Ok(())
}

#[cfg(test)]
mod interop {
    use super::*;
    pub(super) async fn tone(audio: mpsc::Sender<Frame>, slot: Slot, generation: u64) {
        use opus::{Application, Channels, Encoder};
        let mut codec = Encoder::new(48000, Channels::Stereo, Application::LowDelay).unwrap();
        let data: Vec<_> = (0..480)
            .flat_map(|i| {
                [400., 900.].map(|hz| (hz * std::f32::consts::TAU * i as f32 / 48000.).sin() * 0.22)
            })
            .collect();
        let mut interval = tokio::time::interval(Duration::from_millis(10));
        loop {
            interval.tick().await;
            let bytes = codec.encode_vec_float(&data, 1275).unwrap();
            if audio
                .send(Frame {
                    generation,
                    slot,
                    bytes,
                })
                .await
                .is_err()
            {
                break;
            }
        }
    }
    fn peer_endpoint() -> String {
        std::env::var("VITE_TEST_PEER_PORT")
            .map(|p| format!("peer-test:ws://127.0.0.1:{p}/peerjs"))
            .unwrap_or_default()
    }
    #[tokio::test]
    #[ignore = "run via node native/tests/peer.mjs"]
    async fn native_to_browser() {
        let code = std::env::var("ZPARTY_PEER_CODE").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let signed = crate::identity::Identity::register(
            dir.path(),
            "rustplayer".into(),
            "studio-secret",
            crate::identity::Profile::guest("Артём"),
        )
        .unwrap();
        for wrong in [true, false] {
            let native = connect_signed(
                Join {
                    endpoint: peer_endpoint(),
                    code: Some(code.clone()),
                    title: String::new(),
                    name: "Артём".into(),
                    password: if wrong { "wrong" } else { "studio-21" }.into(),
                },
                0,
                Some(signed.clone()),
            );
            timeout(Duration::from_secs(24), async {
                loop {
                    match native.events.recv().await.unwrap() {
                        Event::Closed(s) if wrong && s.contains("пароль") => break,
                        Event::Closed(s) => panic!("{s}"),
                        Event::Ready { title, .. } => {
                            assert!(!wrong);
                            assert_eq!(title, "Сцена");
                            native
                                .commands
                                .send(Command::Chat("Привет из Rust 🎸".into()))
                                .await
                                .unwrap();
                        }
                        Event::Chat {
                            gif: Some(id),
                            mine: false,
                            ..
                        } if id == "JIX9t2j0ZTN9S" => {
                            native
                                .commands
                                .send(Command::Gif(crate::gifs::Gif {
                                    id,
                                    title: "Из Rust".into(),
                                }))
                                .await
                                .unwrap();
                        }
                        Event::Chat { body, .. } if body == "Ответ из браузера" => {
                            break;
                        }
                        _ => {}
                    }
                }
            })
            .await
            .unwrap();
        }
    }
    #[tokio::test]
    #[ignore = "requires npm run build and Chrome or Playwright Chromium"]
    async fn browser_to_native() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(zparty_server::serve(listener, Some(root.join("dist"))));
        let native = connect(
            Join {
                endpoint: if std::env::var_os("ZPARTY_PEER_SITE").is_some() {
                    peer_endpoint()
                } else {
                    format!("ws://{addr}/ws")
                },
                title: "Сцена".into(),
                name: "Артём".into(),
                password: "studio-21".into(),
                code: None,
            },
            0,
        );
        let ready = native.events.recv().await.unwrap();
        let Event::Ready {
            code,
            id: native_id,
            ..
        } = ready
        else {
            panic!("Host failed: {ready:?}")
        };
        let browser = tokio::task::spawn_blocking(move || {
            std::process::Command::new("node")
                .arg("native/tests/browser.mjs")
                .current_dir(root)
                .env("ZPARTY_TEST_URL", format!("http://{addr}/#{code}"))
                .status()
                .unwrap()
        });
        timeout(Duration::from_secs(65), async {
            let mut heard = false;
            while let Ok(event) = native.events.recv().await {
                match event {
                    Event::Chat { body, .. } if body == "Проверка связи" => {
                        native
                            .commands
                            .send(Command::Chat("На связи".into()))
                            .await
                            .unwrap();
                    }
                    Event::Roster(members) if heard => {
                        if let Some(m) = members
                            .iter()
                            .find(|m| m.id != native_id && m.live("screen") && m.live("camera"))
                        {
                            native
                                .commands
                                .send(Command::Watch(m.id.clone(), m.streams["screen"].clone()))
                                .await
                                .unwrap();
                            let screen_key = format!("{}:screen:{}", m.id, m.streams["screen"]);
                            let frame = timeout(Duration::from_secs(12), async {
                                let mut camera = false;
                                let mut screen = None;
                                loop {
                                    let picture = native.pictures.recv().await.unwrap();
                                    if picture.key == m.id {
                                        camera = true;
                                    } else if picture.key == screen_key {
                                        screen = Some(picture);
                                    }
                                    if camera && let Some(frame) = screen.take() {
                                        break frame;
                                    }
                                }
                            })
                            .await
                            .expect("Concurrent camera and screen");
                            assert_eq!(frame.bgra.dimensions(), (320, 180));
                            let [blue, green, red, _] = frame.bgra.get_pixel(100, 100).0;
                            assert!(
                                green > 130 && red < 80 && blue < 100,
                                "Unexpected pixel {red} {green} {blue}"
                            );
                            native
                                .commands
                                .send(Command::Chat("Получен H264".into()))
                                .await
                                .unwrap();
                            return;
                        }
                    }
                    Event::Roster(members) if members.iter().any(|m| m.live("mic")) => {
                        for _ in 0..180 {
                            sleep(Duration::from_millis(100)).await;
                            let (tx, rx) = tokio::sync::oneshot::channel();
                            native.commands.send(Command::Probe(tx)).await.unwrap();
                            if rx.await.unwrap() {
                                native
                                    .commands
                                    .send(Command::Chat("Получен Opus".into()))
                                    .await
                                    .unwrap();
                                native.commands.send(Command::SendTestTone).await.unwrap();
                                let (preview, _frames) = async_channel::bounded(1);
                                let camera = video::Camera::open(0, preview).await.unwrap();
                                native
                                    .commands
                                    .send(Command::Camera(Some(camera)))
                                    .await
                                    .unwrap();
                                native
                                    .commands
                                    .send(Command::Share(Some(Share {
                                        source: video::Source::Pattern,
                                        audio: None,
                                        height: 720,
                                        fps: 30,
                                    })))
                                    .await
                                    .unwrap();
                                heard = true;
                                break;
                            }
                        }
                        assert!(heard, "No audible Opus received by the Rust client")
                    }
                    Event::Notice(e) | Event::Closed(e) => panic!("{e}"),
                    _ => {}
                }
            }
        })
        .await
        .unwrap();
        assert!(browser.await.unwrap().success());
        server.abort();
    }
}
