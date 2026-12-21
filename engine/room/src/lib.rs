//! Room authority shared by the standalone server, desktop and browser hosts.
//! The transport authenticates users. The sender of a media event is always
//! taken from the connection, never from untrusted JSON.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Person {
    pub name: String,
    pub color: String,
    pub avatar: String,
    pub login: String,
    pub tag: String,
}

#[derive(Serialize, Debug)]
struct Member {
    id: String,
    #[serde(flatten)]
    person: Person,
    active: Vec<&'static str>,
    streams: Streams,
    surface: Option<String>,
    computer: bool,
}

#[derive(Serialize, Deserialize, Debug, Default)]
struct Streams {
    #[serde(skip_serializing_if = "Option::is_none")]
    screen: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    music: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Packet {
    Chat {
        body: String,
        gif: Option<String>,
    },
    Active {
        active: Vec<String>,
        streams: Streams,
        surface: Option<String>,
        #[serde(default)]
        computer: bool,
    },
    Subscribe {
        to: String,
        slot: String,
        token: String,
        enabled: bool,
    },
    Rtc {
        to: String,
        signal: Value,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Command {
    Join { id: String, person: Person },
    Rename { id: String, person: Person },
    Leave { id: String },
    Send { id: String, packet: Value },
}

#[derive(Serialize, Debug)]
pub struct Delivery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub packet: Value,
}

#[derive(Default)]
pub struct Room {
    // The first participant is the host. Preserve order across updates.
    members: Vec<Member>,
}
fn text(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}
fn valid_person(p: &Person) -> bool {
    !p.name.trim().is_empty()
        && p.name.chars().count() <= 24
        && p.color.len() <= 16
        && p.login.len() <= 30
        && p.tag.len() <= 16
        && p.avatar.len() <= 8200
        && (p.avatar.is_empty() || p.avatar.starts_with("data:image/jpeg;base64,"))
}
fn token(value: Option<String>, active: bool) -> Option<String> {
    value.filter(|v| active && !v.is_empty() && v.len() <= 100)
}
impl Room {
    pub fn contains(&self, id: &str) -> bool {
        self.members.iter().any(|m| m.id == id)
    }

    fn roster(&self) -> Delivery {
        Delivery {
            to: None,
            packet: json!({"type":"roster","members":self.members}),
        }
    }

    pub fn apply(&mut self, command: Command) -> Option<Delivery> {
        match command {
            Command::Join { id, person } => {
                if id.is_empty() || id.len() > 64 || !valid_person(&person) || self.contains(&id) {
                    return None;
                }
                self.members.push(Member {
                    id,
                    person,
                    active: vec![],
                    streams: Streams::default(),
                    surface: None,
                    computer: false,
                });
            }
            Command::Leave { id } => {
                let index = self.members.iter().position(|m| m.id == id)?;
                self.members.remove(index);
            }
            Command::Rename { id, person } => {
                if !valid_person(&person) {
                    return None;
                }
                self.members.iter_mut().find(|m| m.id == id)?.person = person;
            }
            Command::Send { id, packet } => {
                return self.route(id, serde_json::from_value(packet).ok()?);
            }
        }
        Some(self.roster())
    }

    fn route(&mut self, id: String, packet: Packet) -> Option<Delivery> {
        let index = self.members.iter().position(|m| m.id == id)?;
        Some(match packet {
            Packet::Chat { body, gif } => {
                let body = text(&body, 1500);
                if body.is_empty() {
                    return None;
                }
                let gif = gif.filter(|g| {
                    (5..=64).contains(&g.len()) && g.bytes().all(|c| c.is_ascii_alphanumeric())
                });
                Delivery {
                    to: None,
                    packet: json!({"type":"chat","author":id,"body":body,"gif":gif}),
                }
            }
            Packet::Active {
                active,
                streams,
                surface,
                computer,
            } => {
                let m = &mut self.members[index];
                let has = |k: &str| active.iter().any(|v| v == k);
                m.streams = Streams {
                    screen: token(streams.screen, has("screen")),
                    music: token(streams.music, has("music")),
                };
                m.active = ["mic", "music", "camera", "screen", "system"]
                    .into_iter()
                    .filter(|s| {
                        has(s)
                            && match *s {
                                "system" | "screen" => m.streams.screen.is_some(),
                                "music" => m.streams.music.is_some(),
                                _ => true,
                            }
                    })
                    .collect();
                m.computer = computer && m.streams.music.is_some();
                m.surface = surface.filter(|v| {
                    m.streams.screen.is_some()
                        && matches!(v.as_str(), "monitor" | "window" | "browser")
                });
                self.roster()
            }
            Packet::Subscribe {
                to,
                slot,
                token,
                enabled,
            } => {
                let peer = self.members.iter().find(|m| m.id == to && to != id)?;
                let live = match slot.as_str() {
                    "screen" => peer.streams.screen.as_ref(),
                    "music" => peer.streams.music.as_ref(),
                    _ => None,
                }?;
                if live != &token {
                    return None;
                }
                Delivery {
                    packet: json!({"type":"subscribe","to":to,"from":id,"slot":slot,"token":token,"enabled":enabled}),
                    to: Some(to),
                }
            }
            Packet::Rtc { to, signal } => {
                if id == to
                    || !self.contains(&to)
                    || !(signal["desc"].is_object() || signal["ice"].is_object())
                {
                    return None;
                }
                Delivery {
                    packet: json!({"type":"rtc","to":to,"from":id,"signal":signal}),
                    to: Some(to),
                }
            }
        })
    }
}

#[cfg(test)]
mod tests;

pub mod call;
pub mod directory;
pub mod feedback;
pub mod gallery;
pub mod sdp;
