use std::env;
#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = env::var("ZPARTY_LISTEN").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let dist = env::var("ZPARTY_DIST").unwrap_or_else(|_| "dist".into());
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("ZParty listening on {}", listener.local_addr()?);
    zparty_server::serve(listener, Some(dist.into())).await
}
