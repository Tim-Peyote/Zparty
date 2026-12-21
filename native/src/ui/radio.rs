use anyhow::{Result, anyhow};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::{Arc, Mutex, Once, Weak};
use zparty_native::session::VoiceGate;

pub(super) const KEYS: [&str; 6] = [
    "Свободный микрофон",
    "Control+Shift+Space",
    "Control+Shift+V",
    "Alt+Shift+Space",
    "F8",
    "F9",
];

// The application has one active call. Never keep a session alive from an OS callback.
static ACTIVE: Mutex<Option<(u32, Weak<VoiceGate>)>> = Mutex::new(None);
static INIT: Once = Once::new();

pub(super) struct Radio {
    manager: GlobalHotKeyManager,
    key: HotKey,
}
impl Radio {
    pub fn bind(key: &str, gate: &Arc<VoiceGate>) -> Result<Self> {
        let key = key.parse::<HotKey>()?;
        INIT.call_once(|| {
            GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
                if let Some((id, gate)) = ACTIVE.lock().unwrap().as_ref()
                    && event.id == *id
                    && let Some(gate) = gate.upgrade()
                {
                    gate.set(event.state == HotKeyState::Pressed);
                }
            }))
        });
        let manager = GlobalHotKeyManager::new()?;
        manager
            .register(key)
            .map_err(|_| anyhow!("Клавиша рации занята. Выберите другую в настройках звука."))?;
        *ACTIVE.lock().unwrap() = Some((key.id(), Arc::downgrade(gate)));
        Ok(Self { manager, key })
    }
}
impl Drop for Radio {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap().take();
        let _ = self.manager.unregister(self.key);
    }
}
impl super::Party {
    pub(super) fn configure_radio(&mut self) {
        self.radio.take();
        let Some(gate) = self.gate.as_ref() else {
            return;
        };
        let index = self.prefs.ptt;
        gate.set(index == 0);
        if index != 0 && self.mic {
            match Radio::bind(KEYS[index], gate) {
                Ok(binding) => self.radio = Some(binding),
                Err(err) => self.notice = err.to_string(),
            }
        }
    }
}

#[test]
fn shortcuts_parse_and_are_distinct() {
    let ids = KEYS[1..]
        .iter()
        .map(|k| k.parse::<HotKey>().unwrap().id())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), KEYS.len() - 1);
}
