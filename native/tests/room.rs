use tokio::time::{Duration, timeout};
use zparty_native::{
    protocol::{Join, endpoint},
    session::{Command, Connection, Event, connect},
};
async fn next(c: &Connection, accept: impl Fn(&Event) -> bool) -> Event {
    timeout(Duration::from_secs(20), async {
        loop {
            let event = c.events.recv().await.unwrap();
            if accept(&event) {
                return event;
            }
            assert!(
                !matches!(event, Event::Closed(_)),
                "unexpected disconnect: {event:?}"
            );
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn password_chat_and_owner_exit() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("ws://{}/ws", listener.local_addr().unwrap());
    let server = tokio::spawn(zparty_server::serve(listener, None));
    let mut options = Join {
        endpoint,
        name: "Саша".into(),
        title: "Общая".into(),
        code: None,
        password: "live-set".into(),
    };
    let host = connect(options.clone(), 0);
    let Event::Ready { code, .. } = next(&host, |e| matches!(e, Event::Ready { .. })).await else {
        unreachable!()
    };
    options.name = "Маша".into();
    options.code = Some(code);
    let mut wrong = options.clone();
    wrong.password = "bad".into();
    let stranger = connect(wrong, 0);
    assert!(
        matches!(next(&stranger,|e|matches!(e,Event::Closed(_))).await,Event::Closed(s) if s.contains("пароль"))
    );
    let guest = connect(options, 0);
    next(&guest, |e| matches!(e,Event::Roster(v) if v.len()==2)).await;
    next(&host, |e| matches!(e,Event::Roster(v) if v.len()==2)).await;
    guest
        .commands
        .send(Command::Chat("Привет!".into()))
        .await
        .unwrap();
    next(
        &host,
        |e| matches!(e,Event::Chat{author,body,..} if author=="Маша" && body=="Привет!"),
    )
    .await;
    host.commands.send(Command::Leave).await.unwrap();
    next(&guest, |e| matches!(e, Event::Closed(_))).await;
    server.abort();
}
#[test]
fn transport_policy() {
    assert!(endpoint("ws://example.org/ws").is_err());
    assert!(endpoint("ws://127.0.0.1:8787").is_ok());
    assert!(endpoint("wss://example.org/ws").is_ok());
}
