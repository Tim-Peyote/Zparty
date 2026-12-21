//! WebSocket signalling and room control. Media is negotiated directly between
//! clients. No room password, raw invite code, chat history or media on disk.
use axum::{
    Router,
    extract::{
        State,
        ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade},
    },
    response::{Html, Response},
    routing::get,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Semaphore, mpsc, watch},
    time::{Instant, timeout},
};
use tower_http::services::ServeDir;
use zparty_room::{Command, Delivery, Room};

const DENIED: &str = r#"{"type":"denied"}"#;
type Rooms = Arc<Mutex<HashMap<String, Arc<Mutex<Channel>>>>>;
type Output = mpsc::Sender<Utf8Bytes>;
struct Client {
    out: Output,
    evict: watch::Sender<bool>,
}
struct Channel {
    owner: String,
    room: Room,
    clients: HashMap<String, Client>,
    closed: bool,
}
impl Client {
    fn push(&self, msg: Utf8Bytes) {
        if self.out.try_send(msg).is_err() {
            self.evict.send_replace(true);
        }
    }
}
impl Channel {
    fn direct(&self, id: &str, value: Value) {
        if let Some(client) = self.clients.get(id) {
            client.push(value.to_string().into());
        }
    }
    fn deliver(&self, delivery: Delivery) {
        if let Some(id) = delivery.to {
            self.direct(&id, delivery.packet);
            return;
        }
        let data = Utf8Bytes::from(delivery.packet.to_string());
        for (id, client) in &self.clients {
            if self.room.contains(id) {
                client.push(data.clone());
            }
        }
    }
    fn apply(&mut self, cmd: Command) {
        if let Some(d) = self.room.apply(cmd) {
            self.deliver(d);
        }
    }
    fn handle(&mut self, id: &str, mut packet: Value) {
        if self.closed || !self.room.contains(id) {
            return;
        }
        let kind = packet["type"].as_str().unwrap_or_default();
        match kind {
            "approve" | "reject" if id == self.owner => {
                let Some(guest) = packet["id"].as_str().map(String::from) else {
                    return;
                };
                if self.room.contains(&guest) || !self.clients.contains_key(&guest) {
                    return;
                }
                if kind == "reject" {
                    self.clients[&guest].push(DENIED.into());

                    return;
                }
                let Ok(person) = serde_json::from_value(packet["person"].take()) else {
                    return;
                };
                if packet["welcome"]["type"] != "welcome" {
                    return;
                }
                if let Some(d) = self.room.apply(Command::Join {
                    id: guest.clone(),
                    person,
                }) {
                    self.direct(&guest, packet["welcome"].take());
                    self.deliver(d);
                }
            }
            "rename" if id == self.owner => {
                if let (Some(id), Ok(person)) = (
                    packet["id"].as_str().map(String::from),
                    serde_json::from_value(packet["person"].take()),
                ) {
                    self.apply(Command::Rename { id, person });
                }
            }
            "profile" => self.direct(
                &self.owner,
                json!({"type":"profileRequest","id":id,"badge":packet["badge"]}),
            ),
            _ => self.apply(Command::Send {
                id: id.to_owned(),
                packet,
            }),
        }
    }
}
struct Session {
    rooms: Rooms,
    key: String,
    channel: Arc<Mutex<Channel>>,
    id: String,
    out: Output,
}
impl Drop for Session {
    fn drop(&mut self) {
        let mut channel = self.channel.lock().unwrap();
        // A rejected or superseded connection must not remove its successor.
        if !channel
            .clients
            .get(&self.id)
            .is_some_and(|c| c.out.same_channel(&self.out))
        {
            return;
        }
        channel.clients.remove(&self.id);
        if self.id == channel.owner {
            channel.closed = true;
            for c in channel.clients.values() {
                c.evict.send_replace(true);
            }
            self.rooms.lock().unwrap().remove(&self.key);
        } else if !channel.closed {
            channel.apply(Command::Leave {
                id: self.id.clone(),
            });
        }
    }
}
fn connect(rooms: Rooms, mut init: Value, client: Client) -> Result<Session, &'static str> {
    let key = init["room"].as_str().ok_or("invalid")?.to_owned();
    if key.len() != 35
        || !key.starts_with("zp-")
        || !key[3..].bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err("invalid");
    }
    let out = client.out.clone();
    match init["type"].as_str() {
        Some("create") => {
            let person = serde_json::from_value(init["person"].take()).map_err(|_| "invalid")?;
            let mut channel = Channel {
                owner: key.clone(),
                room: Room::default(),
                clients: HashMap::from([(key.clone(), client)]),
                closed: false,
            };
            let roster = channel
                .room
                .apply(Command::Join {
                    id: key.clone(),
                    person,
                })
                .ok_or("invalid")?;
            let mut map = rooms.lock().unwrap();
            if map.contains_key(&key) {
                return Err("exists");
            }
            channel.direct(&key, json!({"type":"opened"}));
            channel.deliver(roster);
            let channel = Arc::new(Mutex::new(channel));
            map.insert(key.clone(), channel.clone());
            drop(map);
            Ok(Session {
                rooms,
                key: key.clone(),
                channel,
                id: key,
                out,
            })
        }
        Some("join") => {
            let id = init["id"].as_str().ok_or("invalid")?.to_owned();
            if !id.starts_with("zp-")
                || id.len() != 39
                || !id[3..].bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
                || init["hello"]["type"] != "hello"
            {
                return Err("invalid");
            }
            let channel = rooms.lock().unwrap().get(&key).cloned().ok_or("missing")?;
            {
                let mut ch = channel.lock().unwrap();
                if ch.closed || ch.clients.contains_key(&id) {
                    return Err("invalid");
                }
                ch.clients.insert(id.clone(), client);
                ch.direct(
                    &ch.owner,
                    json!({"type":"request","id":id,"hello":init["hello"]}),
                );
            }
            Ok(Session {
                rooms,
                key,
                channel,
                id,
                out,
            })
        }
        _ => Err("invalid"),
    }
}

// Bind the owner's admission decision to this exact socket, including across
// disconnects while a guest proof is being checked.
async fn socket(mut ws: WebSocket, rooms: Rooms) {
    let mut random = [0u8; 18];
    if getrandom::fill(&mut random).is_err() {
        return;
    }
    let id = format!(
        "zp-{}",
        random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let challenge = Message::Text(json!({"type":"challenge","id":id}).to_string().into());
    if !matches!(
        timeout(Duration::from_secs(5), ws.send(challenge)).await,
        Ok(Ok(()))
    ) {
        return;
    }

    let Ok(Some(Ok(Message::Text(raw)))) = timeout(Duration::from_secs(8), ws.recv()).await else {
        return;
    };
    let Ok(mut init) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    if init["type"] == "join" {
        init["id"] = Value::String(id);
    }
    let (out, mut queue) = mpsc::channel(64);
    let (evict, mut dropped) = watch::channel(false);
    let session = match connect(rooms, init, Client { out, evict }) {
        Ok(s) => s,
        Err(reason) => {
            let _ = ws
                .send(Message::Text(
                    json!({"type":"error","reason":reason}).to_string().into(),
                ))
                .await;
            return;
        }
    };
    let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
    let mut last = Instant::now();
    let mut window = last;
    let mut packets = 0;
    let mut admitted = session.id == session.key;
    loop {
        let message = tokio::select! {
            _=dropped.changed()=>break,
            _=heartbeat.tick()=>{
                if last.elapsed()>Duration::from_secs(50){break;}
                if !admitted{
                    admitted=session.channel.lock().unwrap().room.contains(&session.id);
                    if !admitted && window.elapsed()>Duration::from_secs(10){break;}
                }
                Message::Ping(Default::default())
            }
            item=queue.recv()=>match item{Some(data)=>Message::Text(data),None=>break},
            input=ws.recv()=>{
                last=Instant::now();
                match input{
                    Some(Ok(Message::Pong(_)|Message::Ping(_)))=>continue,
                    Some(Ok(Message::Text(data)))=>{
                        if data.len()>65536{break;}
                        let mut ch=session.channel.lock().unwrap();
                        if !ch.room.contains(&session.id){break;}
                        admitted=true;
                        if window.elapsed()>Duration::from_secs(1){packets=0;window=last;}
                        packets+=1;
                        if packets>256{break;}
                        let Ok(p)=serde_json::from_str(&data) else{break;};
                        ch.handle(&session.id,p);
                        continue;
                    }
                    _=>break,
                }
            }
        };
        let denied = matches!(&message,Message::Text(t) if t.as_str()==DENIED);
        if !matches!(
            timeout(Duration::from_secs(5), ws.send(message)).await,
            Ok(Ok(()))
        ) || denied
        {
            break;
        }
    }
}

#[derive(Clone)]
struct App {
    rooms: Rooms,
    capacity: Arc<Semaphore>,
}
async fn upgrade(State(app): State<App>, ws: WebSocketUpgrade) -> Response {
    use axum::response::IntoResponse;
    let Ok(permit) = app.capacity.try_acquire_owned() else {
        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.max_message_size(65536)
        .max_frame_size(65536)
        .on_upgrade(move |ws| async move {
            let _permit = permit;
            socket(ws, app.rooms).await
        })
}
#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = env::var("ZPARTY_LISTEN").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let dist = env::var("ZPARTY_DIST").unwrap_or_else(|_| "dist".into());
    let index = std::fs::read_to_string(std::path::Path::new(&dist).join("index.html"))
        .unwrap_or_else(|_| "ZParty signalling server".to_string())
        .replacen(
            "<head>",
            r#"<head><meta name="zparty-ws" content="/ws">"#,
            1,
        );
    let home = get(move || async move { Html(index) });
    let app = Router::new()
        .route("/", home.clone())
        .route("/index.html", home)
        .route("/ws", get(upgrade))
        .route("/health", get(|| async { "ok" }))
        .fallback_service(ServeDir::new(dist))
        .with_state(App {
            rooms: Rooms::default(),
            capacity: Arc::new(Semaphore::new(4096)),
        });
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("ZParty listening on {}", listener.local_addr()?);
    axum::serve(listener, app).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn client() -> (Client, mpsc::Receiver<Utf8Bytes>) {
        let (out, rx) = mpsc::channel(16);
        let (evict, _) = watch::channel(false);
        (Client { out, evict }, rx)
    }
    const KEY: &str = "zp-aaaa0000aaaa0000aaaa0000aaaa0000";
    const GUEST: &str = "zp-111111111111111111111111111111111111";
    fn person() -> Value {
        json!({"login":"","tag":"","avatar":"","name":"Alice","color":"#fff"})
    }
    fn create() -> Value {
        json!({"type":"create","room":KEY,"person":person()})
    }
    fn join() -> Value {
        json!({"type":"join","room":KEY,"id":GUEST,"hello":{"type":"hello"}})
    }
    #[test]
    fn only_owner_can_admit_and_pending_client_gets_no_history() {
        let rooms = Rooms::default();
        assert_eq!(
            connect(rooms.clone(), join(), client().0).err(),
            Some("missing")
        );
        let (host, _host_out) = client();
        let owner = connect(rooms.clone(), create(), host).unwrap();
        assert_eq!(
            connect(rooms.clone(), create(), client().0).err(),
            Some("exists")
        );
        let (guest, mut rx) = client();
        let user = connect(rooms.clone(), join(), guest).unwrap();
        {
            let mut ch = owner.channel.lock().unwrap();
            let consent =
                json!({"type":"approve","id":GUEST,"person":person(),"welcome":{"type":"welcome"}});
            ch.handle(GUEST, consent.clone());
            assert!(!ch.room.contains(GUEST));
            ch.handle(KEY, json!({"type":"chat","body":"private"}));
            assert!(rx.try_recv().is_err());
            ch.handle(KEY, consent);
            assert!(ch.room.contains(GUEST));
            let message = rx.try_recv().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&message).unwrap()["type"],
                "welcome"
            );
        }
        drop(user);
        assert!(!owner.channel.lock().unwrap().room.contains(GUEST));
        drop(owner);
        assert!(rooms.lock().unwrap().is_empty());
    }
    #[test]
    fn host_exit_evicts_pending_clients_and_releases_code() {
        let rooms = Rooms::default();
        let owner = connect(rooms.clone(), create(), client().0).unwrap();
        let guest = connect(rooms.clone(), join(), client().0).unwrap();
        drop(owner);
        let replacement = connect(rooms.clone(), create(), client().0).unwrap();
        assert!(guest.channel.lock().unwrap().closed);
        drop(guest);
        assert!(!replacement.channel.lock().unwrap().closed);
        assert_eq!(rooms.lock().unwrap().len(), 1);
    }
}
