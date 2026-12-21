use crate::{
    audio::{self, Frame, Input, Mixer},
    protocol::{self, Handshake, Join, random_code},
    rtc::Peer,
};
use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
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
use tokio_tungstenite::{connect_async, tungstenite::Message};
use zparty_room::call::CallState;

#[derive(Clone, Deserialize, Debug)]
pub struct Member {
    pub id: String,
    pub name: String,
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
    },
    Status {
        mic: bool,
        music: bool,
        audience: usize,
        watching: Vec<String>,
    },
    Notice(String),
    Closed(String),
}
pub enum Command {
    Chat(String),
    Input {
        music: bool,
        device: Option<String>,
    },
    Listen(String, String),
    Processing(u8),
    Leave,
    #[cfg(test)]
    Probe(tokio::sync::oneshot::Sender<bool>),
    #[cfg(test)]
    SendTestTone,
}
pub struct Connection {
    pub commands: mpsc::Sender<Command>,
    pub events: async_channel::Receiver<Event>,
}
pub fn connect(options: Join, processing: u8) -> Connection {
    let (commands, rx) = mpsc::channel(64);
    let (tx, events) = async_channel::bounded(256);
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(anyhow::Error::from)
            .and_then(|rt| rt.block_on(run(options, processing, rx, &tx)));
        if let Err(e) = result {
            let _ = tx.send_blocking(Event::Closed(e.to_string()));
        }
    });
    Connection { commands, events }
}
struct Call {
    state: CallState,
    members: Vec<Member>,
    peers: HashMap<String, Peer>,
    watching: Vec<String>,
    sources: [Option<Input>; 2],
    generation: [u64; 2],
    token: Option<String>,
    mixer: Mixer,
    output: Option<cpal::Stream>,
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
                peer.listen
                    .store(voice | if listen { 2 } else { 0 }, Ordering::Release);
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
        for id in plan.remove {
            if let Some(peer) = self.peers.remove(&id) {
                peer.close().await;
            }
        }
        for id in plan.connect {
            self.link(&id).await?;
        }
        self.gates();
        Ok(())
    }
    fn capture(
        &mut self,
        music: bool,
        name: Option<String>,
        options: Arc<AtomicU8>,
        audio: mpsc::Sender<Frame>,
    ) -> Result<Value> {
        let index = usize::from(music);
        let seq = self.generation[index] + 1;
        let input = if let Some(name) = name {
            let label = audio::input_name(&name)?;
            if self.sources[1 - index]
                .as_ref()
                .is_some_and(|s| s.name == label)
            {
                bail!("Этот вход уже передаётся в другом потоке");
            }
            Some(audio::input(&name, music, seq, options, audio)?)
        } else {
            None
        };
        if music {
            self.token = if input.is_some() {
                Some(random_code()?)
            } else {
                None
            };
        }
        self.generation[index] = seq;
        self.sources[index] = input;
        self.state.publish(None, self.token.clone());
        let mut active = vec![];
        if self.sources[0].is_some() {
            active.push("mic");
        }
        if self.sources[1].is_some() {
            active.push("music");
        }
        Ok(json!({"type":"active","streams":{"music":self.token},"active":active}))
    }
}

async fn run(
    join: Join,
    processing: u8,
    mut commands: mpsc::Receiver<Command>,
    events: &async_channel::Sender<Event>,
) -> Result<()> {
    let url = protocol::endpoint(&join.endpoint)?;
    let local = url.scheme() == "ws";
    // The local broker lives only for the lifetime of the hosting client.
    // Never open a LAN listener or choose a fallback for a remote endpoint.
    if join.code.is_none() && url.as_str() == "ws://127.0.0.1:8787/ws" {
        match tokio::net::TcpListener::bind("127.0.0.1:8787").await {
            Ok(listener) => {
                tokio::spawn(zparty_server::serve(listener, None));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut handshake = Handshake::new(join)?;
    let (mut socket, _) = tokio::select! {
        result=timeout(Duration::from_secs(10),connect_async(url.as_str()))=>result.context("Сервер не ответил")?.context("Нет соединения с сервером")?,
        _=commands.recv()=>return Ok(()),
    };
    let (rtc_tx, mut rtc) = mpsc::channel(512);
    let (audio_tx, mut audio) = mpsc::channel(8);
    let mut call = Call {
        state: CallState::default(),
        members: Vec::new(),
        peers: HashMap::new(),
        watching: Vec::new(),
        sources: [None, None],
        generation: [0, 0],
        token: None,
        mixer: Mixer::default(),
        output: None,
        rtc: rtc_tx,
        local,
        me: String::new(),
    };
    let options = Arc::new(AtomicU8::new(processing));
    let deadline = sleep(Duration::from_secs(18));
    tokio::pin!(deadline);
    macro_rules! send {
        ($p:expr) => {{
            let msg = Message::Text($p.to_string().into());
            timeout(Duration::from_secs(5), socket.send(msg)).await??;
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
                    call.state.publish(None,Some(token.clone()));
                    send!(json!({"type":"active","streams":{"music":token},"active":["music"]}));
                    tokio::spawn(interop::tone(audio_tx.clone()));
                }
                Some(Command::Processing(mode))=>options.store(mode,Ordering::Relaxed),
                _ if !handshake.joined=>continue,
                Some(Command::Chat(body))=>{send!(json!({"type":"chat","body":body}));}
                Some(Command::Input{music,device})=>{
                    match call.capture(music,device,options.clone(),audio_tx.clone()){
                        Ok(p)=>{send!(p);emit!(call.status());}
                        Err(e)=>emit!(Event::Notice(e.to_string()))
                    }
                }
                Some(Command::Listen(id,token))=>{
                    if !cfg!(test) && call.output.is_none(){
                        match call.mixer.open(){Ok(stream)=>call.output=Some(stream),Err(e)=>{emit!(Event::Notice(e.to_string()));continue}}
                    }
                    let selection:Value=serde_json::from_str(&call.state.select(&id,"music",&token))?;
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
            Some(packet)=rtc.recv()=>{send!(packet);}
            Some(frame)=audio.recv()=>{
                if call.generation[usize::from(frame.music)]!=frame.generation{continue;}
                for (id,peer) in &call.peers{
                    if !frame.music || call.state.mask(id)&2!=0 {let _=peer.send(&frame).await;}
                }
            },
            msg=socket.next()=>{
                let Some(msg)=msg else{bail!("Соединение прервано")};
                let data=match msg?{
                    Message::Text(text)=>text,
                    Message::Close(_)=>bail!("Комната закрыта"),
                    Message::Ping(_)=>{socket.flush().await?;continue}
                    _=>continue
                };
                let p:Value=serde_json::from_str(&data)?;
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
                            match call.mixer.open(){Ok(stream)=>call.output=Some(stream),Err(e)=>emit!(Event::Notice(e.to_string()))}
                        }
                        emit!(Event::Roster(call.members.clone()));
                        emit!(call.status());
                    }
                    "chat"=>{
                        if let Some(author)=call.members.iter().find(|m|p["author"]==m.id){
                            emit!(Event::Chat{author:author.name.clone(),body:p["body"].as_str().unwrap_or_default().into()});
                        }
                    }
                    "subscribe" if p["slot"]=="music" && call.state.subscribe(from,"music",p["token"].as_str().unwrap_or_default(),p["enabled"]==true)=>{
                        call.link(from).await?;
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
    let _ = socket.close(None).await;
    Ok(())
}

#[cfg(test)]
mod interop {
    use super::*;
    pub(super) async fn tone(audio: mpsc::Sender<Frame>) {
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
                    generation: 0,
                    music: true,
                    bytes,
                })
                .await
                .is_err()
            {
                break;
            }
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
                endpoint: format!("ws://{addr}/ws"),
                title: "Сцена".into(),
                name: "Артём".into(),
                password: "studio-21".into(),
                code: None,
            },
            0,
        );
        let Event::Ready { code, .. } = native.events.recv().await.unwrap() else {
            panic!("Host failed")
        };
        let browser = tokio::task::spawn_blocking(move || {
            std::process::Command::new("node")
                .arg("native/tests/browser.mjs")
                .current_dir(root)
                .env("ZPARTY_TEST_URL", format!("http://{addr}/#{code}"))
                .status()
                .unwrap()
        });
        timeout(Duration::from_secs(45), async {
            while let Ok(event) = native.events.recv().await {
                match event {
                    Event::Chat { body, .. } if body == "Проверка связи" => {
                        native
                            .commands
                            .send(Command::Chat("На связи".into()))
                            .await
                            .unwrap();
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
                                return;
                            }
                        }
                        panic!("No audible Opus received by the Rust client")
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
