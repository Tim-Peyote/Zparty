//! PeerJS carries only discovery and ICE for an ordered data channel.
//! The existing Rust room authority routes messages on the host. Media uses
//! the same five independent transceivers as the dedicated WSS transport.
mod pack;
use crate::protocol::random_code;
use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    sync::mpsc,
    time::{Instant, interval, timeout},
};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use webrtc::{
    api::APIBuilder,
    data_channel::RTCDataChannel,
    ice_transport::{ice_candidate::RTCIceCandidateInit, ice_server::RTCIceServer},
    peer_connection::{
        RTCPeerConnection, configuration::RTCConfiguration,
        peer_connection_state::RTCPeerConnectionState as State,
    },
};
use zparty_room::{Command, Room};
type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
enum Event {
    Signal(Value),
    Open(Arc<RTCDataChannel>),
    Data(Vec<u8>),
    Closed,
}
#[derive(Clone)]
struct Address {
    id: String,
    conn: String,
    tx: mpsc::Sender<(String, String, Event)>,
}
impl Address {
    async fn emit(&self, e: Event) {
        let _ = self.tx.send((self.id.clone(), self.conn.clone(), e)).await;
    }
    fn bind(&self, dc: Arc<RTCDataChannel>) {
        let addr = self.clone();
        let weak = Arc::downgrade(&dc);
        dc.on_open(Box::new(move || {
            Box::pin(async move {
                if let Some(dc) = weak.upgrade() {
                    addr.emit(Event::Open(dc)).await;
                }
            })
        }));
        let addr = self.clone();
        dc.on_message(Box::new(move |m| {
            let addr = addr.clone();
            Box::pin(async move {
                addr.emit(Event::Data(m.data.to_vec())).await;
            })
        }));
        let addr = self.clone();
        dc.on_close(Box::new(move || {
            let addr = addr.clone();
            Box::pin(async move {
                addr.emit(Event::Closed).await;
            })
        }));
    }
}
struct Link {
    pc: Arc<RTCPeerConnection>,
    conn: String,
    channel: Option<Arc<RTCDataChannel>>,
    pending: Vec<RTCIceCandidateInit>,
    decoder: pack::Decoder,
    serial: u32,
    expires: Instant,
}
impl Link {
    async fn new(addr: Address, local: bool, offer: Option<Value>) -> Result<(Self, Value)> {
        let mut cfg = RTCConfiguration::default();
        if !local {
            cfg.ice_servers.push(RTCIceServer {
                urls: vec!["stun:stun.l.google.com:19302".into()],
                ..Default::default()
            });
        }
        let pc = Arc::new(APIBuilder::new().build().new_peer_connection(cfg).await?);
        let cb = addr.clone();
        pc.on_ice_candidate(Box::new(move|c|{
            let a=cb.clone();
            Box::pin(async move{
                if let Some(candidate)=c.and_then(|c|c.to_json().ok()){
                    a.emit(Event::Signal(json!({"type":"CANDIDATE","dst":a.id,"payload":{"candidate":candidate,"type":"data","connectionId":a.conn}}))).await
                }
            })
        }));
        let cb = addr.clone();
        pc.on_peer_connection_state_change(Box::new(move |s| {
            let a = cb.clone();
            Box::pin(async move {
                if matches!(s, State::Failed | State::Closed) {
                    a.emit(Event::Closed).await;
                }
            })
        }));
        let signal = if let Some(sdp) = offer {
            let cb = addr.clone();
            pc.on_data_channel(Box::new(move |dc| {
                cb.bind(dc);
                Box::pin(async {})
            }));
            pc.set_remote_description(serde_json::from_value(sdp)?)
                .await?;
            let answer = pc.create_answer(None).await?;
            pc.set_local_description(answer.clone()).await?;
            json!({"type":"ANSWER","dst":addr.id,"payload":{"type":"data","connectionId":addr.conn,"sdp":answer}})
        } else {
            addr.bind(pc.create_data_channel(&addr.conn, None).await?);
            let offer = pc.create_offer(None).await?;
            pc.set_local_description(offer.clone()).await?;
            json!({"type":"OFFER","dst":addr.id,"payload":{"type":"data","connectionId":addr.conn,"label":addr.conn,"serialization":"binary","reliable":true,"sdp":offer}})
        };
        Ok((
            Self {
                pc,
                conn: addr.conn,
                channel: None,
                pending: vec![],
                decoder: Default::default(),
                serial: 1,
                expires: Instant::now() + Duration::from_secs(22),
            },
            signal,
        ))
    }
    async fn send(&mut self, packet: &Value) -> Result<()> {
        let dc = self.channel.as_ref().context("Канал не готов")?;
        self.serial = self.serial.wrapping_add(1).max(1);
        for b in pack::encode(packet, self.serial)? {
            ensure!(dc.buffered_amount().await < 2_000_000, "Канал перегружен");
            timeout(Duration::from_secs(2), dc.send(&b.into())).await??;
        }
        Ok(())
    }
    async fn signal(&mut self, kind: &str, p: &Value) -> Result<()> {
        if kind == "ANSWER" && self.pc.remote_description().await.is_none() {
            self.pc
                .set_remote_description(serde_json::from_value(p["sdp"].clone())?)
                .await?;
            for ice in self.pending.drain(..) {
                let _ = self.pc.add_ice_candidate(ice).await;
            }
        } else if kind == "CANDIDATE" {
            let candidate = serde_json::from_value(p["candidate"].clone())?;
            if self.pc.remote_description().await.is_some() {
                let _ = self.pc.add_ice_candidate(candidate).await;
            } else if self.pending.len() < 128 {
                self.pending.push(candidate);
            }
        }
        Ok(())
    }
}
struct Hub {
    host: String,
    owner: bool,
    room: Room,
    links: HashMap<String, Link>,
    tx: mpsc::Sender<Value>,
    events: mpsc::Sender<(String, String, Event)>,
    local: bool,
    guest: String,
}
impl Hub {
    async fn emit(&self, p: Value) -> Result<()> {
        self.tx.try_send(p)?;
        Ok(())
    }
    async fn direct(&mut self, id: &str, p: &Value) -> Result<()> {
        let Some(link) = self.links.get_mut(id) else {
            return Ok(());
        };
        if let Err(e) = link.send(p).await {
            if !self.owner {
                return Err(e);
            }
            let _ = self
                .events
                .try_send((id.into(), link.conn.clone(), Event::Closed));
        }
        Ok(())
    }
    async fn route(&mut self, cmd: Command) -> Result<()> {
        let Some(d) = self.room.apply(cmd) else {
            return Ok(());
        };
        if d.to.as_ref().is_none_or(|id| *id == self.host) {
            self.emit(d.packet.clone()).await?;
        }
        let targets: Vec<_> = self
            .links
            .keys()
            .filter(|id| self.room.contains(id) && d.to.as_ref().is_none_or(|dst| dst == *id))
            .cloned()
            .collect();
        for id in targets {
            self.direct(&id, &d.packet).await?;
        }
        Ok(())
    }
    async fn drop_link(&mut self, id: &str) -> Result<()> {
        if let Some(link) = self.links.remove(id) {
            tokio::spawn(async move {
                let _ = link.pc.close().await;
            });
            if !self.owner {
                bail!("Организатор закрыл комнату или связь прервалась")
            }
            self.route(Command::Leave { id: id.into() }).await?;
        }
        Ok(())
    }
    async fn received(&mut self, id: String, p: Value) -> Result<()> {
        let kind = p["type"].as_str().unwrap_or_default();
        if !self.owner {
            if matches!(
                kind,
                "welcome" | "denied" | "roster" | "rtc" | "chat" | "subscribe"
            ) {
                self.emit(p).await?;
            }
        } else if !self.room.contains(&id) {
            if kind == "hello" {
                self.emit(json!({"type":"request","id":id,"hello":p}))
                    .await?;
            }
        } else if kind == "profile" {
            self.emit(json!({"type":"profileRequest","id":id,"badge":p["badge"]}))
                .await?;
        } else {
            self.route(Command::Send { id, packet: p }).await?;
        }
        Ok(())
    }
    async fn outgoing(&mut self, p: Value) -> Result<()> {
        let kind = p["type"].as_str().unwrap_or_default();
        if !self.owner {
            let host = self.host.clone();
            return self
                .direct(&host, if kind == "join" { &p["hello"] } else { &p })
                .await;
        }
        let id = p["id"].as_str().unwrap_or_default().to_owned();
        match kind {
            "create" => {
                self.emit(json!({"type":"opened"})).await?;
                self.route(Command::Join {
                    id: self.host.clone(),
                    person: serde_json::from_value(p["person"].clone())?,
                })
                .await?;
            }
            "approve" if self.links.contains_key(&id) && !self.room.contains(&id) => {
                self.direct(&id, &p["welcome"]).await?;
                self.route(Command::Join {
                    id,
                    person: serde_json::from_value(p["person"].clone())?,
                })
                .await?;
            }
            "reject" if !self.room.contains(&id) => {
                self.direct(&id, &json!({"type":"denied"})).await?
            }
            "rename" => {
                self.route(Command::Rename {
                    id,
                    person: serde_json::from_value(p["person"].clone())?,
                })
                .await?
            }
            _ => self.received(self.host.clone(), p).await?,
        }
        Ok(())
    }
    async fn negotiate(
        &mut self,
        socket: &mut Socket,
        id: String,
        conn: String,
        offer: Option<Value>,
    ) -> Result<()> {
        let address = Address {
            id: id.clone(),
            conn,
            tx: self.events.clone(),
        };
        let (link, signal) = Link::new(address, self.local, offer).await?;
        self.links.insert(id, link);
        socket
            .send(Message::Text(signal.to_string().into()))
            .await?;
        Ok(())
    }
    async fn signal(&mut self, socket: &mut Socket, p: Value) -> Result<()> {
        let kind = p["type"].as_str().unwrap_or_default();
        let id = p["src"].as_str().unwrap_or_default().to_owned();
        let payload = &p["payload"];
        let conn = payload["connectionId"].as_str().unwrap_or_default();
        match kind {
            "OPEN" if self.owner => {
                self.emit(json!({"type":"challenge","id":self.host}))
                    .await?
            }
            "OPEN" => {
                self.negotiate(
                    socket,
                    self.host.clone(),
                    format!("dc_{}", random_code()?),
                    None,
                )
                .await?
            }
            "OFFER"
                if self.owner
                    && !self.links.contains_key(&id)
                    && id.len() == 39
                    && id.starts_with("zp-")
                    && id[3..].bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
                    && payload["type"] == "data"
                    && payload["serialization"] == "binary"
                    && (1..=128).contains(&conn.len()) =>
            {
                if self.links.keys().filter(|k| !self.room.contains(k)).count() < 32 {
                    let _ = self
                        .negotiate(socket, id, conn.to_owned(), Some(payload["sdp"].clone()))
                        .await;
                }
            }
            "CANDIDATE" | "ANSWER" => {
                if let Some(link) = self.links.get_mut(&id).filter(|l| l.conn == conn)
                    && link.signal(kind, payload).await.is_err()
                {
                    self.drop_link(&id).await?;
                }
            }
            "EXPIRE" if !self.owner => bail!("Комната не найдена. Проверьте код."),
            "ID-TAKEN" => bail!("Комната уже открыта. Войдите по коду."),
            "ERROR" => bail!("Сервер связи отклонил запрос"),
            _ => {}
        }
        Ok(())
    }
}
pub async fn run(
    host: String,
    owner: bool,
    server: &str,
    mut outgoing: mpsc::Receiver<Value>,
    tx: mpsc::Sender<Value>,
) -> Result<()> {
    let guest = format!("zp-{}", uuid::Uuid::new_v4());
    let mut url = url::Url::parse(server)?;
    let local = url.scheme() == "ws";
    ensure!(
        !local || url.host_str() == Some("127.0.0.1"),
        "Нужен защищённый сервер"
    );
    url.query_pairs_mut()
        .append_pair("key", "peerjs")
        .append_pair("id", if owner { &host } else { &guest })
        .append_pair("token", &random_code()?)
        .append_pair("version", "1.5.5");
    let (mut socket, _) = timeout(Duration::from_secs(10), connect_async(url.as_str()))
        .await?
        .context("Нет соединения с PeerJS")?;
    let (events, mut incoming) = mpsc::channel(256);
    let mut hub = Hub {
        host,
        owner,
        room: Room::default(),
        links: HashMap::new(),
        tx,
        events,
        local,
        guest,
    };
    let mut tick = interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            _=tick.tick()=>{
                socket.send(Message::Text(r#"{"type":"HEARTBEAT"}"#.into())).await?;
                if owner{
                    let expired:Vec<_>=hub.links.iter().filter(|(k,l)|!hub.room.contains(k)&&l.expires<Instant::now()).map(|(k,_)|k.clone()).collect();
                    for id in expired{hub.drop_link(&id).await?;}
                }
            }
            packet=outgoing.recv()=>{
                let Some(p)=packet else{break};
                hub.outgoing(p).await?;
            }
            Some((id,conn,event))=incoming.recv()=>{
                let Some(link)=hub.links.get_mut(&id).filter(|l|l.conn==conn)else{continue};
                match event{
                    Event::Signal(p)=>socket.send(Message::Text(p.to_string().into())).await?,
                    Event::Open(dc) if link.channel.is_none()=>{
                        link.channel=Some(dc);
                        if !owner{hub.emit(json!({"type":"challenge","id":hub.guest})).await?;}
                    }
                    Event::Open(dc)=>{let _=dc.close().await;}
                    Event::Closed=>hub.drop_link(&id).await?,
                    Event::Data(bytes)=>match link.decoder.packet(&bytes){
                        Ok(Some(p))if p["__peerData"]["type"]=="close"=>hub.drop_link(&id).await?,
                        Ok(Some(p))=>hub.received(id,p).await?,
                        Err(_)=>hub.drop_link(&id).await?,
                        _=>{}
                    },
                }
            }
            message=socket.next()=>{
                match message.context("Связь с PeerJS потеряна")??{
                    Message::Text(s)=>hub.signal(&mut socket,serde_json::from_str(&s)?).await?,
                    Message::Close(_)=>bail!("Соединение с PeerJS закрыто"),
                    Message::Ping(_)=>socket.flush().await?,
                    _=>{}
                }
            }
        }
    }
    for (_, link) in hub.links {
        let _ = link.pc.close().await;
    }
    Ok(())
}
