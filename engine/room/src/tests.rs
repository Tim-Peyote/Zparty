use super::*;
fn person() -> Person {
    Person {
        name: "Гость".into(),
        color: "#ffffff".into(),
        avatar: String::new(),
        login: String::new(),
        tag: String::new(),
    }
}
fn join(r: &mut Room, id: &str) -> Option<Delivery> {
    r.apply(Command::Join {
        id: id.into(),
        person: person(),
    })
}
fn send(r: &mut Room, id: &str, packet: Value) -> Option<Delivery> {
    r.apply(Command::Send {
        id: id.into(),
        packet,
    })
}
#[test]
fn subscriptions_are_scoped_to_live_source_and_connection() {
    let mut r = Room::default();
    join(&mut r, "alice").unwrap();
    join(&mut r, "bob").unwrap();
    let emit = json!({"type":"active","streams":{"screen":"one","music":"two"},"active":["screen","music","system","bad"]});
    let roster = send(&mut r, "alice", emit).unwrap().packet;
    assert_eq!(
        roster["members"][0]["active"],
        json!(["music", "screen", "system"])
    );
    let sub = json!({"type":"subscribe","to":"alice","from":"alice","slot":"screen","token":"one","enabled":true});
    assert!(send(&mut r, "eve", sub.clone()).is_none());
    let delivery = send(&mut r, "bob", sub.clone()).unwrap();
    assert_eq!(delivery.to.as_deref(), Some("alice"));
    assert_eq!(delivery.packet["from"], "bob");
    send(
        &mut r,
        "alice",
        json!({"type":"active","streams":{"screen":"new"},"active":["screen"]}),
    );
    assert!(send(&mut r, "bob", sub).is_none());
}
#[test]
fn membership_and_message_attribution() {
    let mut r = Room::default();
    for i in 0..12 {
        join(&mut r, &i.to_string()).unwrap();
    }
    assert!(join(&mut r, "1").is_none());
    let chat = json!({"type":"chat","body":" hi ","author":"2","gif":"https://example.org"});
    let packet = send(&mut r, "1", chat.clone()).unwrap().packet;
    assert_eq!(packet["author"], "1");
    assert_eq!(packet["body"], "hi");
    assert!(packet["gif"].is_null());
    assert!(send(&mut r, "1", json!({"type":"roster","members":[]})).is_none());
    r.apply(Command::Leave { id: "1".into() });
    assert!(send(&mut r, "1", chat).is_none());
}
