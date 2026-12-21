use crate::{peerjs, protocol};
use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};
pub struct Transport {
    pub tx: mpsc::Sender<Value>,
    pub rx: mpsc::Receiver<Value>,
    task: tokio::task::JoinHandle<Result<()>>,
}
impl Transport {
    pub fn start(endpoint: String, h: &protocol::Handshake) -> Self {
        let (tx, mut outbound) = mpsc::channel::<Value>(256);
        let (inbound, rx) = mpsc::channel(256);
        let host = h.host.clone();
        let owner = h.owner;
        let task = tokio::spawn(async move {
            if endpoint.is_empty() {
                return peerjs::run(host, owner, "wss://0.peerjs.com/peerjs", outbound, inbound)
                    .await;
            }
            #[cfg(test)]
            if let Some(server) = endpoint.strip_prefix("peer-test:") {
                return peerjs::run(host, owner, server, outbound, inbound).await;
            }
            let url = protocol::endpoint(&endpoint)?;
            let (mut socket, _) = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                connect_async(url.as_str()),
            )
            .await
            .context("Сервер не ответил")?
            .context("Нет соединения с сервером")?;
            loop {
                tokio::select! {
                    packet=outbound.recv()=>match packet{
                        None=>{let _=socket.close(None).await;return Ok(())}
                        Some(p)=>socket.send(Message::Text(p.to_string().into())).await?,
                    },
                    msg=socket.next()=>match msg.context("Соединение прервано")??{
                        Message::Text(text)=>inbound.try_send(serde_json::from_str(&text)?)?,
                        Message::Close(_)=>bail!("Комната закрыта"),
                        Message::Ping(_)=>socket.flush().await?,
                        _=>{}
                    }
                }
            }
        });
        Self { tx, rx, task }
    }
    pub async fn ended(self) -> Result<()> {
        self.task.await?
    }
}
