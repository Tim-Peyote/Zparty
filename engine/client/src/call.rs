//! Client-side media graph. A subscription belongs to a publication, not
//! just its publisher. Replacing a source revokes all old subscriptions.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use wasm_bindgen::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Screen,
    Music,
}
impl Kind {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "screen" => Some(Self::Screen),
            "music" => Some(Self::Music),
            _ => None,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Music => "music",
        }
    }
    fn bit(self) -> u8 {
        match self {
            Self::Screen => 1,
            Self::Music => 2,
        }
    }
}
#[derive(Default, Debug, Deserialize)]
struct Published {
    screen: Option<String>,
    music: Option<String>,
}
impl Published {
    fn token(&self, kind: Kind) -> Option<&str> {
        match kind {
            Kind::Screen => self.screen.as_deref(),
            Kind::Music => self.music.as_deref(),
        }
    }
}
#[derive(Deserialize)]
struct Presence {
    id: String,
    active: Vec<String>,
    streams: Published,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
struct Feed {
    to: String,
    slot: Kind,
    token: String,
}
impl Feed {
    fn key(&self) -> String {
        format!("{}:{}:{}", self.to, self.slot.key(), self.token)
    }
}
#[derive(Serialize)]
struct Selection {
    enabled: bool,
    #[serde(flatten)]
    feed: Feed,
}
#[derive(Serialize)]
struct Plan {
    connect: Vec<String>,
    remove: Vec<String>,
    watching: Vec<String>,
}
#[wasm_bindgen]
#[derive(Default)]
pub struct CallState {
    remote: HashMap<String, Published>,
    sources: Published,
    viewers: HashMap<String, u8>,
    watching: Vec<Feed>,
}
impl CallState {
    fn update(&mut self, me: &str, roster: Vec<Presence>) -> Plan {
        let live = |p: &Presence| p.active.iter().any(|key| key == "mic" || key == "camera");
        let sending = roster.iter().any(|p| p.id == me && live(p));
        let present: HashSet<_> = roster.iter().map(|p| p.id.as_str()).collect();
        let remove = self
            .remote
            .keys()
            .filter(|id| !present.contains(id.as_str()))
            .cloned()
            .collect();
        self.viewers.retain(|id, _| present.contains(id.as_str()));
        self.remote.clear();
        let mut connect = vec![];
        for p in roster {
            if p.id == me {
                continue;
            }
            if sending || live(&p) {
                connect.push(p.id.clone());
            }
            self.remote.insert(p.id, p.streams);
        }
        self.watching
            .retain(|f| self.remote.get(&f.to).and_then(|s| s.token(f.slot)) == Some(&f.token));
        Plan {
            connect,
            remove,
            watching: self.keys(),
        }
    }
    fn keys(&self) -> Vec<String> {
        self.watching.iter().map(Feed::key).collect()
    }
    fn toggle(&mut self, to: &str, slot: Kind, token: &str) -> Vec<Selection> {
        if self.remote.get(to).and_then(|p| p.token(slot)) != Some(token) {
            return Vec::new();
        }
        let feed = Feed {
            to: to.into(),
            slot,
            token: token.into(),
        };
        let enabled = !self.watching.contains(&feed);
        let mut actions = vec![];
        self.watching.retain(|old| {
            if old == &feed {
                return false;
            }
            if enabled && slot == Kind::Screen && old.slot == Kind::Screen {
                actions.push(Selection {
                    feed: old.clone(),
                    enabled: false,
                });
                return false;
            }
            true
        });
        if enabled {
            self.watching.push(feed.clone());
        }
        actions.push(Selection { feed, enabled });
        actions
    }
}
#[wasm_bindgen]
impl CallState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn roster(&mut self, me: &str, data: &str) -> Result<String, JsValue> {
        let members = serde_json::from_str(data).map_err(|_| "Invalid roster")?;
        Ok(serde_json::to_string(&self.update(me, members)).unwrap())
    }
    pub fn knows(&self, id: &str) -> bool {
        self.remote.contains_key(id)
    }
    pub fn select(&mut self, id: &str, slot: &str, token: &str) -> String {
        let actions = Kind::parse(slot)
            .map(|kind| self.toggle(id, kind, token))
            .unwrap_or_default();
        serde_json::json!({"actions":actions,"watching":self.keys()}).to_string()
    }
    pub fn publish(&mut self, screen: Option<String>, music: Option<String>) {
        let next = Published { screen, music };
        let keep = [Kind::Screen, Kind::Music]
            .into_iter()
            .filter(|k| next.token(*k).is_some() && self.sources.token(*k) == next.token(*k))
            .fold(0, |mask, k| mask | k.bit());
        self.viewers.retain(|_, bits| {
            *bits &= keep;
            *bits != 0
        });
        self.sources = next;
    }
    pub fn subscribe(&mut self, id: &str, slot: &str, token: &str, enabled: bool) -> bool {
        let Some(kind) = Kind::parse(slot) else {
            return false;
        };
        if !self.knows(id) || self.sources.token(kind) != Some(token) {
            return false;
        }
        let old = self.mask(id);
        let bits = if enabled {
            old | kind.bit()
        } else {
            old & !kind.bit()
        };
        if bits == old {
            return false;
        }
        if bits == 0 {
            self.viewers.remove(id);
        } else {
            self.viewers.insert(id.into(), bits);
        }
        true
    }
    pub fn mask(&self, id: &str) -> u8 {
        self.viewers.get(id).copied().unwrap_or_default()
    }
    pub fn count(&self, slot: &str) -> usize {
        let Some(kind) = Kind::parse(slot) else {
            return 0;
        };
        self.viewers
            .values()
            .filter(|bits| **bits & kind.bit() != 0)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn member(id: &str) -> Presence {
        Presence {
            id: id.into(),
            active: vec![],
            streams: Published {
                screen: Some("game".into()),
                music: Some("daw".into()),
            },
        }
    }
    #[test]
    fn changing_screen_preserves_both_music_feeds() {
        let mut state = CallState::default();
        assert!(
            state
                .update("me", vec![member("a"), member("b")])
                .connect
                .is_empty()
        );
        state.toggle("a", Kind::Music, "daw");
        state.toggle("b", Kind::Music, "daw");
        state.toggle("a", Kind::Screen, "game");
        let swaps = state.toggle("b", Kind::Screen, "game");
        assert_eq!(swaps.len(), 2);
        assert!(!swaps[0].enabled && swaps[1].enabled);
        assert_eq!(state.watching.len(), 3);
        let plan = state.update("me", vec![member("a")]);
        assert_eq!(plan.remove, vec!["b"]);
        assert_eq!(plan.watching, vec!["a:music:daw"]);
    }
    #[test]
    fn replacing_source_revokes_only_that_source() {
        let mut state = CallState::new();
        state.update("me", vec![member("a")]);
        state.publish(Some("game".into()), Some("daw".into()));
        assert!(state.subscribe("a", "music", "daw", true));
        assert!(state.subscribe("a", "screen", "game", true));
        assert_eq!(state.mask("a"), 3);
        state.publish(Some("window".into()), Some("daw".into()));
        assert_eq!(state.count("screen"), 0);
        assert_eq!(state.count("music"), 1);
        assert!(!state.subscribe("a", "screen", "game", true));
        state.update("me", vec![]);
        assert_eq!(state.count("music"), 0);
    }
}
