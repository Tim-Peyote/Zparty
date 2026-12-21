mod account;
mod chat;
mod layout;
mod member_menu;
mod radio;
mod settings;
mod sharing;
use gpui::{FontWeight, prelude::*, *};
use gpui_component::input::{Input, InputEvent, InputState};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::mpsc::Sender;
use zparty_native::{
    inputs,
    protocol::{self, Join},
    session::{self, Command, Event as Notice, Member},
    video::{self, Share, Source},
};
use zparty_room::directory::{self, Channel};

const BG: u32 = 0x101215;
const PANEL: u32 = 0x15171b;
const CONTROL: u32 = 0x24272d;
const LINE: u32 = 0x26292e;
const FG: u32 = 0xf4f5f6;
const DIM: u32 = 0xa0a5ae;
const GREEN: u32 = 0x7ce0bb;
const RED: u32 = 0xff8685;
const LOCAL: &str = "ws://127.0.0.1:8787/ws";
type Field = Entity<InputState>;
#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Home,
    Join,
    Create,
    Settings,
    Party,
    Screen,
    Account,
    Invite,
}
#[derive(Clone)]
enum Action {
    Open(Panel),
    Endpoint(bool),
    Account(account::Edit),
    Link,
    Edit(settings::Edit),
    Channel(String),
    Delete(String),
    Submit,
    Close,
    Leave,
    Copy,
    Mic,
    Camera,
    Deaf,
    Collapse,
    Focus(Option<String>),
    QuickMic,
    QuickOutput,
    Volume(u8),
    StopMusic,
    Watch(String, String),
    Share(Option<Source>),
    Choose(sharing::Step),
    Dismiss,
    Height(u32),
    Rate(u32),
    System(Option<String>),
    Chat,
    Media(chat::Edit),
    Play(String),
    Listen(String, String),
    Send,
    Noise(u8),
    Studio,
    Device(String),
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    name: String,
    server: String,
    channels: Vec<Channel>,
    mode: u8,
    ptt: usize,
    device: String,
    output: String,
    camera: u32,
    light: bool,
    party: String,
    volume: u8,
    effect_volume: u8,
    height: u32,
    fps: u32,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            name: "Гость".into(),
            server: std::env::var("ZPARTY_SIGNAL_URL")
                .unwrap_or_else(|_| option_env!("VITE_SIGNAL_URL").unwrap_or_default().into()),
            channels: vec![],
            mode: 2,
            ptt: 0,
            device: String::new(),
            output: String::new(),
            camera: 0,
            light: false,
            party: String::new(),
            volume: 100,
            effect_volume: 38,
            height: 1080,
            fps: 30,
        }
    }
}
fn path() -> Option<PathBuf> {
    let preview = directories::ProjectDirs::from("com", "TimPeyote", "ZParty Native")
        .map(|d| d.config_dir().join("client.json"));
    if preview
        .as_ref()
        .is_some_and(|p| p.exists() || p.with_file_name("profiles").exists())
    {
        return preview;
    }
    directories::BaseDirs::new().map(|d| {
        d.data_dir()
            .join("com.timpeyote.zparty")
            .join("client.json")
    })
}
fn load_prefs(file: &std::path::Path) -> Prefs {
    if let Ok(bytes) = std::fs::read(file)
        && let Ok(mut prefs) = serde_json::from_slice::<Prefs>(&bytes)
    {
        if prefs.ptt >= radio::KEYS.len() {
            prefs.ptt = 1;
        }
        return prefs;
    }
    let mut prefs = Prefs::default();
    if let Ok(bytes) = std::fs::read(file.with_file_name("channels.json"))
        && let Ok(channels) = serde_json::from_slice::<Vec<Channel>>(&bytes)
    {
        for channel in channels {
            let _ = directory::edit(&mut prefs.channels, None, Some(channel.title), || {
                protocol::random_code().map_err(|e| e.to_string())
            });
        }
    }
    prefs
}
#[cfg(test)]
mod tests {
    use super::load_prefs;
    #[test]
    fn import_channels_only_before_first_save() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("client.json");
        let old = file.with_file_name("channels.json");
        std::fs::write(&old, r#"[{"title":"Студия","id":"one"},{"title":" студия ","id":"two"},{"title":"","id":"bad"}]"#).unwrap();
        let prefs = load_prefs(&file);
        assert_eq!(prefs.channels.len(), 1);
        assert_eq!(prefs.channels[0].title, "Студия");
        std::fs::write(&file, b"{}").unwrap();
        assert!(load_prefs(&file).channels.is_empty());
        assert!(old.is_file());
    }
}
fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(if name == "mascot" {
            "mascot.svg".into()
        } else {
            format!("icons/{name}.svg")
        })
        .size(px(size))
        .flex_none()
        .text_color(paint(color))
}
fn row() -> Div {
    div().flex().flex_row().items_center().gap_2()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(paint(DIM))
        .text_size(px(13.))
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(paint(FG))
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
fn field(
    placeholder: &str,
    value: &str,
    mask: bool,
    w: &mut Window,
    cx: &mut Context<Party>,
) -> Field {
    cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder(placeholder.to_owned())
            .default_value(value.to_owned())
            .masked(mask)
    })
}
pub struct Party {
    prefs: Prefs,
    radio: Option<radio::Radio>,
    gate: Option<std::sync::Arc<session::VoiceGate>>,
    account: account::Account,
    public_room: bool,
    settings: settings::Editor,
    art: layout::Art,
    collapsed: bool,
    deaf: bool,
    volume: u8,
    focus: Option<String>,
    manual_grid: bool,
    levels: std::collections::HashMap<(String, usize), u8>,
    cam: bool,
    opening: bool,
    cam_generation: u64,
    local_cam: Option<video::Camera>,
    cameras: std::collections::HashMap<String, std::sync::Arc<RenderImage>>,
    preview_mic: Option<zparty_native::MicPreview>,
    peak: u8,
    want_mic: bool,
    quick: u8,
    name: Field,
    server: Field,
    invite: Field,
    password: Field,
    channel: Field,
    message: Field,
    panel: Panel,
    selected: String,
    devices: Vec<String>,
    screens: Vec<(Source, String)>,
    chooser: sharing::Chooser,
    system: Option<String>,
    height: u32,
    fps: u32,
    sharing: bool,
    viewers: usize,
    video: Option<(String, std::sync::Arc<RenderImage>)>,
    chat: bool,
    tx: Option<Sender<Command>>,
    generation: u64,
    code: String,
    me: String,
    room: String,
    members: Vec<Member>,
    messages: Vec<(String, String, Option<String>)>,
    media: chat::Media,
    history: ScrollHandle,
    notice: String,
    mic: bool,
    music: bool,
    audience: usize,
    cues: std::collections::HashMap<&'static str, std::time::Instant>,
    watching: Vec<String>,
}
impl Party {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = path().as_deref().map(load_prefs).unwrap_or_default();
        set_theme(prefs.light, w, cx);
        let name = field("Ваше имя", &prefs.name, false, w, cx);
        let server = field("PeerJS по умолчанию", &prefs.server, false, w, cx);
        let invite = field("Код или ссылка", "", false, w, cx);
        let password = field("Необязательно", "", true, w, cx);
        let channel = field("Название канала", "", false, w, cx);
        let message = field("Написать сообщение…", "", false, w, cx);
        for f in [&name, &invite, &password, &channel, &server, &message] {
            cx.subscribe_in(f, w, |this, source, event: &InputEvent, w, cx| {
                if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                    let act = if *source == this.message {
                        Action::Send
                    } else {
                        Action::Submit
                    };
                    this.act(act, w, cx);
                }
            })
            .detach();
        }
        Self {
            radio: None,
            gate: None,
            account: account::Account::new(w, cx),
            public_room: false,
            settings: settings::Editor::new(&prefs, cx),
            volume: prefs.volume,
            height: prefs.height,
            fps: prefs.fps,
            prefs,
            art: layout::Art::new(),
            collapsed: false,
            deaf: false,
            focus: None,
            manual_grid: false,
            levels: Default::default(),
            cam: false,
            opening: false,
            cam_generation: 0,
            local_cam: None,
            cameras: Default::default(),
            preview_mic: None,
            peak: 0,
            want_mic: false,
            quick: 0,
            name,
            server,
            invite,
            password,
            channel,
            message,
            panel: Panel::Home,
            selected: "Общая".into(),
            devices: vec![],
            screens: vec![],
            chooser: Default::default(),
            system: None,
            sharing: false,
            viewers: 0,
            video: None,
            chat: false,
            tx: None,
            generation: 0,
            code: String::new(),
            me: String::new(),
            room: String::new(),
            members: vec![],
            messages: vec![],
            media: chat::Media::new(w, cx),
            history: ScrollHandle::new(),
            notice: String::new(),
            mic: false,
            music: false,
            audience: 0,
            cues: Default::default(),
            watching: vec![],
        }
    }
    fn save(&mut self) {
        if let Some(path) = path()
            && let Some(parent) = path.parent()
        {
            let result = std::fs::create_dir_all(parent)
                .and_then(|_| std::fs::write(&path, serde_json::to_vec(&self.prefs)?));
            if result.is_err() {
                self.notice = "Не удалось сохранить настройки".into();
            }
        }
    }
    fn reset(&mut self) {
        self.radio.take();
        if let Some(gate) = self.gate.take() {
            gate.set(false);
        }
        self.chooser.clear();
        self.settings.test = None;
        self.generation += 1;
        self.cam_generation += 1;
        self.local_cam = None;
        self.opening = false;
        self.cam = false;
        self.focus = None;
        self.manual_grid = false;
        self.levels.clear();
        self.preview_mic = None;
        self.want_mic = false;
        self.quick = 0;
        if let Some(tx) = self.tx.take() {
            let _ = tx.try_send(Command::Leave);
        }
        self.members.clear();
        self.messages.clear();
        self.media.reset();
        self.code.clear();
        self.me.clear();
        self.room.clear();
        self.panel = Panel::Home;
        self.mic = false;
        self.music = false;
        self.watching.clear();
        self.audience = 0;
        self.sharing = false;
        self.viewers = 0;
        self.screens.clear();
    }
    fn cue(&mut self, name: &'static str) {
        if self.prefs.effect_volume == 0 || self.deaf || self.music {
            return;
        }
        let wait = match name {
            "message" => 1500,
            "arrive" | "depart" => 500,
            _ => 50,
        };
        if self
            .cues
            .get(name)
            .is_some_and(|t| t.elapsed().as_millis() < wait)
        {
            return;
        }
        if let Some(tx) = &self.tx
            && tx
                .try_send(Command::Cue(name, self.prefs.effect_volume))
                .is_ok()
        {
            self.cues.insert(name, std::time::Instant::now());
        }
    }
    fn receive(&mut self, event: Notice, cx: &mut Context<Self>) {
        match event {
            Notice::Ready { title, code, id } => {
                self.room = title;
                self.code = code;
                self.me = id;
                if self.want_mic && !self.deaf {
                    self.send(Command::Input {
                        music: false,
                        device: Some(self.prefs.device.clone()),
                    })
                }
                self.want_mic = false;
                if let Some(camera) = self.local_cam.take() {
                    self.send(Command::Camera(Some(camera)));
                }
                self.send(Command::Deaf(self.deaf));
                self.send(Command::Volume(self.volume));
                self.send(Command::Output(self.prefs.output.clone()));
                self.cue("join");
                self.notice.clear();
            }
            Notice::Roster(members) => {
                if self
                    .focus
                    .as_ref()
                    .is_some_and(|id| !id.is_empty() && !members.iter().any(|m| &m.id == id))
                {
                    self.focus = Some(String::new());
                }
                if !self.members.is_empty() && self.members.len() != members.len() {
                    self.cue(if members.len() > self.members.len() {
                        "arrive"
                    } else {
                        "depart"
                    });
                }
                self.levels
                    .retain(|(id, _), _| members.iter().any(|m| &m.id == id));
                self.account.cache(&members);
                self.members = members;
            }
            Notice::Chat {
                author,
                body,
                gif,
                mine,
            } => {
                self.cue(if mine { "sent" } else { "message" });
                if self.messages.len() >= 500 {
                    self.messages.remove(0);
                }
                if !self.chat && !mine {
                    self.media.unread += 1;
                }
                if let Some(id) = &gif
                    && self.chat
                {
                    self.load_gif(id.clone(), false, cx);
                }
                self.messages.push((author, body, gif));
                self.history.scroll_to_bottom();
            }
            Notice::Status {
                mic,
                music,
                audience,
                sharing,
                camera,
                viewers,
                watching,
            } => {
                if !music {
                    if sharing != self.sharing {
                        self.cue(if sharing { "live" } else { "stop" });
                    } else if mic != self.mic {
                        self.cue(if mic { "micOn" } else { "micOff" });
                    } else if camera != self.cam {
                        self.cue(if camera { "cameraOn" } else { "cameraOff" });
                    } else if watching.len() != self.watching.len() {
                        self.cue(if watching.len() > self.watching.len() {
                            "listen"
                        } else {
                            "quiet"
                        });
                    }
                }
                if self.mic != mic {
                    self.mic = mic;
                    self.configure_radio();
                }
                self.music = music;
                self.audience = audience;
                self.sharing = sharing;
                self.cam = camera;
                self.viewers = viewers;
                self.watching = watching;
            }
            Notice::Notice(s) => {
                self.cue("error");
                self.notice = s;
            }
            Notice::Closed(s) => {
                self.reset();
                self.notice = s;
            }
        }
    }
    fn send(&mut self, cmd: Command) {
        if let Some(tx) = &self.tx
            && tx.try_send(cmd).is_err()
        {
            self.notice = "Не удалось отправить команду".into();
        }
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        if self.panel == Panel::Settings {
            self.apply_settings(w, cx)?;
            self.save();
            self.panel = Panel::Home;
            return Ok(());
        }
        if self.tx.is_some() {
            return Ok(());
        }
        let code = if self.panel == Panel::Join {
            Some(
                directory::normalize_code(&self.invite.read(cx).value())
                    .ok_or_else(|| anyhow::anyhow!("Проверьте код приглашения"))?,
            )
        } else {
            None
        };
        let name = self.name.read(cx).value().trim().to_owned();
        anyhow::ensure!(
            (1..=24).contains(&name.chars().count()),
            "Введите имя до 24 знаков"
        );
        if self.panel == Panel::Create {
            let title = self.channel.read(cx).value().trim().to_owned();
            directory::edit(&mut self.prefs.channels, None, Some(title.clone()), || {
                protocol::random_code().map_err(|e| e.to_string())
            })
            .map_err(anyhow::Error::msg)?;
            self.selected = title;
            self.channel.update(cx, |v, cx| v.set_value("", w, cx));
        }
        let password = self.password.read(cx).value().to_string();
        self.password.update(cx, |v, cx| v.set_value("", w, cx));
        self.prefs.name = name.clone();
        self.save();
        self.want_mic = self.preview_mic.take().is_some();
        self.quick = 0;
        let configured = option_env!("VITE_SIGNAL_URL").unwrap_or_default();
        self.public_room = if configured.is_empty() {
            self.prefs.server.is_empty()
        } else {
            option_env!("VITE_PUBLIC_URL").is_some_and(|url| !url.is_empty())
                && protocol::endpoint(configured).is_ok_and(|url| {
                    protocol::endpoint(&self.prefs.server).is_ok_and(|selected| url == selected)
                })
        };
        let connection = session::connect_signed(
            Join {
                endpoint: self.prefs.server.clone(),
                title: self.selected.clone(),
                name,
                code,
                password,
            },
            self.prefs.mode,
            self.account.user.clone(),
        );
        self.gate = Some(connection.gate);
        self.configure_radio();
        self.tx = Some(connection.commands);
        self.generation += 1;
        let generation = self.generation;
        self.panel = Panel::Home;
        let pictures = connection.pictures;
        cx.spawn(async move |this, cx| {
            while let Ok(frame) = pictures.recv().await {
                if !this
                    .update(cx, |view, cx| {
                        if view.generation != generation {
                            return false;
                        }
                        if view
                            .members
                            .iter()
                            .any(|m| m.id == frame.key && m.live("camera"))
                        {
                            let image =
                                std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(
                                    frame.bgra,
                                )]));
                            if let Some(old) = view.cameras.insert(frame.key, image) {
                                cx.drop_image(old, None);
                            }
                            cx.notify();
                        } else if view.watching.contains(&frame.key) {
                            let image =
                                std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(
                                    frame.bgra,
                                )]));
                            if let Some((_, old)) = view.video.replace((frame.key, image)) {
                                cx.drop_image(old, None);
                            }
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = connection.events.recv().await {
                if !this
                    .update(cx, |view, cx| {
                        if view.generation != generation {
                            return false;
                        }
                        view.receive(event, cx);
                        view.cameras.retain(|id, img| {
                            let keep = if id == ":local" {
                                view.cam || view.local_cam.is_some() || view.opening
                            } else {
                                view.members.iter().any(|m| m.id == *id && m.live("camera"))
                            };
                            if !keep {
                                cx.drop_image(img.clone(), None);
                            }
                            keep
                        });
                        if view
                            .video
                            .as_ref()
                            .is_some_and(|(key, _)| !view.watching.contains(key))
                            && let Some((_, old)) = view.video.take()
                        {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }
    fn act(&mut self, act: Action, w: &mut Window, cx: &mut Context<Self>) {
        self.notice.clear();
        if !matches!(
            act,
            Action::QuickMic
                | Action::QuickOutput
                | Action::Volume(_)
                | Action::Noise(_)
                | Action::Studio
        ) {
            self.quick = 0;
        }
        if !matches!(act, Action::Media(_)) {
            self.media.close();
        }
        match act {
            Action::Media(e) => self.edit_media(e, w, cx),
            Action::Choose(step) => self.choose(step, cx),
            Action::Dismiss => {}
            Action::Edit(change) => self.edit_settings(change, cx),
            Action::Account(action) => self.edit_account(action, w, cx),
            Action::Endpoint(local) => self.server.update(cx, |v, cx| {
                v.set_value(if local { LOCAL } else { "" }, w, cx)
            }),
            Action::Link if self.public_room => {
                cx.write_to_clipboard(ClipboardItem::new_string(format!(
                    "{}#{}",
                    option_env!("VITE_PUBLIC_URL")
                        .filter(|url| !url.is_empty())
                        .unwrap_or("https://tim-peyote.github.io/Zparty/"),
                    self.code
                )));
                self.notice = "Ссылка скопирована".into();
                self.cue("saved");
            }
            Action::Link => {}
            Action::Collapse => self.collapsed = !self.collapsed,
            Action::Focus(id) => {
                self.manual_grid = id.is_none();
                self.focus = id;
            }
            Action::Camera => self.toggle_camera(cx),
            Action::Deaf => {
                self.deaf = !self.deaf;
                self.send(Command::Deaf(self.deaf));
                if self.deaf && (self.mic || self.preview_mic.is_some()) {
                    self.toggle_mic(cx);
                }
            }
            Action::QuickMic => {
                self.devices = inputs();
                self.quick = if self.quick == 1 { 0 } else { 1 };
            }
            Action::QuickOutput => self.quick = if self.quick == 2 { 0 } else { 2 },
            Action::Volume(n) => {
                self.volume = n;
                self.prefs.volume = n;
                self.save();
                self.send(Command::Volume(n));
            }

            Action::Open(panel) => {
                if self.tx.is_some() && matches!(panel, Panel::Create | Panel::Join) {
                    self.notice = "Сначала выйдите из текущей комнаты".into();
                } else {
                    if panel == Panel::Account {
                        self.account.start(&self.name.read(cx).value(), w, cx);
                    }
                    self.panel = panel;
                    if matches!(panel, Panel::Party | Panel::Settings) {
                        self.devices = inputs();
                        if panel == Panel::Party {
                            self.devices.sort_by_key(|d| *d != self.prefs.party);
                        }
                    }
                    if panel == Panel::Screen {
                        self.system = None;
                        self.devices = inputs();
                        self.screens.clear();
                        self.chooser.clear();
                    }
                    if panel == Panel::Settings {
                        self.begin_settings(w, cx);
                        let value = self.prefs.server.clone();
                        self.server.update(cx, |v, cx| v.set_value(value, w, cx));
                    }
                }
            }
            Action::Channel(title) => {
                if self.tx.is_none() {
                    self.selected = title;
                    self.panel = Panel::Home;
                }
            }
            Action::Delete(id) => {
                if let Some(i) = self.prefs.channels.iter().position(|v| v.id == id) {
                    if self.selected == self.prefs.channels.remove(i).title {
                        self.selected = "Общая".into();
                    }
                    self.save();
                }
            }
            Action::Close => {
                if self.panel == Panel::Account {
                    self.account.cancel(w, cx);
                }
                self.chooser.clear();
                self.settings.test = None;
                self.panel = Panel::Home;
                self.password.update(cx, |v, cx| v.set_value("", w, cx));
            }
            Action::Leave => {
                self.reset();
                for (_, img) in self.cameras.drain() {
                    cx.drop_image(img, Some(w));
                }
                if let Some((_, img)) = self.video.take() {
                    cx.drop_image(img, Some(w));
                }
                self.message.update(cx, |v, cx| v.set_value("", w, cx));
            }
            Action::Submit if self.panel == Panel::Account => {
                self.edit_account(account::Edit::Save, w, cx)
            }
            Action::Submit => {
                if let Err(e) = self.submit(w, cx) {
                    self.notice = e.to_string()
                }
            }
            Action::Copy => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.code.clone()));
                self.notice = "Код скопирован".into();
                self.cue("saved");
            }
            Action::Mic => self.toggle_mic(cx),
            Action::StopMusic => self.send(Command::Input {
                music: true,
                device: None,
            }),
            Action::Play(device) => {
                self.send(Command::Input {
                    music: true,
                    device: Some(device),
                });
                self.panel = Panel::Home;
            }
            Action::Watch(id, t) => self.send(Command::Watch(id, t)),
            Action::Height(h) => self.height = h,
            Action::Rate(f) => self.fps = f,
            Action::System(d) => {
                self.system = d;
                self.chooser.sound = false;
            }
            Action::Chat => {
                self.chat = !self.chat;
                if self.chat {
                    self.media.unread = 0;
                    let visible = self
                        .messages
                        .iter()
                        .rev()
                        .filter_map(|m| m.2.clone())
                        .take(6)
                        .collect::<Vec<_>>();
                    for id in visible.into_iter().rev() {
                        self.load_gif(id, false, cx);
                    }
                    self.history.scroll_to_bottom();
                }
            }
            Action::Share(source) => {
                self.chooser.clear();
                self.send(Command::Share(source.map(|source| Share {
                    source,
                    audio: self.system.clone(),
                    height: self.height,
                    fps: self.fps,
                })));
                self.screens.clear();
                self.panel = Panel::Home;
            }
            Action::Listen(id, token) => self.send(Command::Listen(id, token)),
            Action::Send => {
                let text = self.message.read(cx).value().trim().to_owned();
                if !text.is_empty() && !self.code.is_empty() {
                    if let Some(id) = zparty_native::gifs::link(&text) {
                        self.send(Command::Gif(zparty_native::gifs::Gif {
                            id,
                            title: "GIF с GIPHY".into(),
                        }));
                    } else {
                        self.send(Command::Chat(text));
                    }
                    self.message.update(cx, |v, cx| v.set_value("", w, cx));
                }
            }
            Action::Noise(level) => {
                self.prefs.mode = (self.prefs.mode & 4) | level;
                self.send(Command::Processing(self.prefs.mode));
                self.save();
            }
            Action::Studio => {
                self.prefs.mode ^= 4;
                self.send(Command::Processing(self.prefs.mode));
                self.save();
            }
            Action::Device(name) => {
                self.prefs.device = name;
                if self.preview_mic.take().is_some() {
                    self.toggle_mic(cx);
                }
                self.save();
                if self.mic {
                    self.send(Command::Input {
                        music: false,
                        device: Some(self.prefs.device.clone()),
                    });
                }
            }
        }
        cx.notify();
    }
    fn button(
        &self,
        id: impl Into<SharedString>,
        symbol: &str,
        text: &str,
        color: u32,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let fill = match color {
            GREEN => 0x243b36,
            RED => 0x43272e,
            BG => 0xe8f7f2,
            _ => CONTROL,
        };
        row()
            .id(id.into())
            .h(px(38.))
            .px_3()
            .flex_none()
            .rounded_lg()
            .justify_center()
            .bg(paint(fill))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(paint(color))
            .cursor_pointer()
            .hover(move |s| s.bg(paint(if color == BG { GREEN } else { 0x373d46 })))
            .active(|s| s.opacity(0.72))
            .when(!symbol.is_empty(), |el| el.child(icon(symbol, 17., color)))
            .when(!text.is_empty(), |el| {
                el.child(div().min_w_0().truncate().child(text.to_owned()))
            })
            .on_click(cx.listener(move |this, _, w, cx| this.act(action.clone(), w, cx)))
    }
    fn channel_row(&self, id: &str, name: &str, cx: &Context<Self>) -> Div {
        let selected = self.selected == name && self.panel != Panel::Join;
        let btn = self
            .button(
                format!("channel-{id}"),
                "volume-2",
                name,
                if selected { FG } else { DIM },
                Action::Channel(name.to_string()),
                cx,
            )
            .flex_1()
            .min_w_0()
            .justify_start()
            .bg(paint(if selected { CONTROL } else { PANEL }));
        row()
            .w_full()
            .gap_1()
            .child(btn)
            .when(!id.is_empty() && self.tx.is_none(), |el| {
                el.child(
                    self.button(
                        format!("remove-{id}"),
                        "x",
                        "",
                        DIM,
                        Action::Delete(id.into()),
                        cx,
                    )
                    .px_1()
                    .bg(paint(PANEL)),
                )
            })
    }
    fn form(&self, compact: bool, cx: &Context<Self>) -> Div {
        let panel = self.panel;
        let (heading, submit) = match panel {
            Panel::Account => (
                if self.account.user.is_some() {
                    "Профиль"
                } else {
                    "Аккаунт ZParty"
                }
                .into(),
                "",
            ),
            Panel::Invite => ("Пригласить в комнату".into(), ""),
            Panel::Join => ("Войти по коду".to_owned(), "Войти"),
            Panel::Create => ("Новый канал".to_owned(), "Создать и войти"),
            Panel::Settings => unreachable!("dedicated settings dialog"),
            Panel::Party => ("Пати".to_owned(), ""),
            Panel::Screen => ("Трансляция".to_owned(), ""),
            Panel::Home => (self.selected.clone(), "Подключиться"),
        };
        let mut content = col()
            .w(px(390.))
            .gap_3()
            .when(panel == Panel::Home, |c| {
                c.child(row().justify_center().mb_1().child(icon("mascot", 68., FG)))
            })
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .mb_1()
                    .when(panel == Panel::Home, |el| el.justify_center())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
                    )
                    .when(panel != Panel::Home, |el| {
                        el.child(self.tool("close", "x", "Закрыть", DIM, Action::Close, cx))
                    }),
            );
        if self.tx.is_some() && self.code.is_empty() {
            return content.child(label("Подключаемся…")).child(self.button(
                "cancel",
                "x",
                "Отменить",
                FG,
                Action::Leave,
                cx,
            ));
        }
        match panel {
            Panel::Account => return content.child(self.account_view(cx)),
            Panel::Invite => {
                return content
                    .child(label("Код комнаты"))
                    .child(
                        row()
                            .justify_between()
                            .child(title(self.code.clone()))
                            .child(self.button(
                                "copy-code",
                                "copy",
                                "Скопировать",
                                FG,
                                Action::Copy,
                                cx,
                            )),
                    )
                    .when(self.public_room, |el| {
                        el.child(self.button(
                            "copy-link",
                            "link",
                            "Скопировать ссылку",
                            BG,
                            Action::Link,
                            cx,
                        ))
                    })
                    .child(label(if self.public_room {
                        "Друг может открыть ссылку или выбрать «Войти по коду»."
                    } else {
                        "Укажите тот же сервер в настройках и выберите «Войти по коду»."
                    }));
            }
            Panel::Screen => return content.w(px(420.)).child(self.sharing_view(compact, cx)),
            Panel::Party => {
                content = content
                    .child(label(
                        "Выберите вход инструмента или выход Loopback для звука с компьютера.",
                    ))
                    .when(self.devices.is_empty(), |el| {
                        el.child(label("Нет доступных аудиовходов"))
                    })
                    .child(
                        col()
                            .id("inputs")
                            .max_h(px(280.))
                            .overflow_y_scroll()
                            .gap_1()
                            .children(self.devices.iter().enumerate().map(|(i, d)| {
                                self.button(
                                    format!("input-{i}"),
                                    if self.prefs.party == *d {
                                        "check"
                                    } else {
                                        "audio-lines"
                                    },
                                    d,
                                    FG,
                                    Action::Play(d.clone()),
                                    cx,
                                )
                                .justify_start()
                            })),
                    );
            }
            _ => {
                if panel == Panel::Join {
                    content = content
                        .child(label("Приглашение"))
                        .child(Input::new(&self.invite));
                }
                if panel == Panel::Create {
                    content = content
                        .child(label("Название канала"))
                        .child(Input::new(&self.channel));
                }
                content = content
                    .child(label("Ваше имя"))
                    .child(Input::new(&self.name));
                if panel != Panel::Home {
                    content = content
                        .child(label("Пароль комнаты"))
                        .child(Input::new(&self.password));
                }
            }
        }
        content.when(!submit.is_empty(), |el| {
            el.child(
                self.button("submit", "headphones", submit, BG, Action::Submit, cx)
                    .w_full()
                    .h(px(44.))
                    .mt_2(),
            )
        })
    }
}
fn avatar(name: &str, size: f32, mine: bool) -> Div {
    row()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .flex_none()
        .bg(paint(if mine { 0x576c87 } else { 0x477667 }))
        .text_color(paint(0xffffff))
        .text_size(px(size * 0.43))
        .font_weight(FontWeight::SEMIBOLD)
        .child(
            name.trim()
                .chars()
                .next()
                .unwrap_or('Г')
                .to_uppercase()
                .to_string(),
        )
}
#[cfg(feature = "preview")]
impl Party {
    pub fn preview(page: &str, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(w, cx);
        view.prefs = Prefs::default();
        set_theme(page == "light", w, cx);
        view.name
            .update(cx, |field, cx| field.set_value("Гость", w, cx));
        view.server
            .update(cx, |field, cx| field.set_value(LOCAL, w, cx));
        if page == "registration" {
            view.panel = Panel::Account;
            view.account.register = true;
        }
        if page == "settings" {
            view.panel = Panel::Settings;
            view.devices = vec!["USB Audio".into(), "Loopback 1–2".into()];
        }
        if page == "screen" || page == "screen-wide" {
            view.panel = Panel::Screen;
            view.devices = vec!["Loopback 1–2".into(), "USB Audio".into()];
            view.screens = vec![
                (Source::Monitor(1), "Экран 1 · 3840 × 2160".into()),
                (Source::Window(1, 1), "Logic Pro".into()),
            ];
        }
        if matches!(
            page,
            "call"
                | "emoji"
                | "invite"
                | "alone"
                | "screen"
                | "screen-wide"
                | "grid"
                | "film"
                | "stage"
                | "duo"
                | "many"
        ) {
            view.chat = true;
            view.me = "1".into();
            view.room = "Общая".into();
            view.code = "demo".into();
            view.members = vec![
                Member {
                    id: "1".into(),
                    name: "Гость".into(),
                    active: vec![],
                    ..Default::default()
                },
                Member {
                    id: "2".into(),
                    name: "Маша".into(),
                    active: vec!["mic".into(), "music".into()],
                    streams: std::collections::HashMap::from([
                        ("music".into(), "tone".into()),
                        ("screen".into(), "video".into()),
                    ]),
                    ..Default::default()
                },
            ];
            view.messages
                .push(("Маша".into(), "Слышно гитару?".into(), None));
        }
        if matches!(page, "film" | "grid" | "stage" | "many") {
            view.video = Some(("2:screen:video".into(), view.art.fixture()));
            view.watching.push("2:screen:video".into());
            view.manual_grid = page == "grid";
            view.chat = page != "stage";
            for name in ["Саша", "Иван", "Крис", "Борис", "Лена", "Нина"] {
                view.members.push(Member {
                    id: name.into(),
                    name: name.into(),
                    active: vec![],
                    ..Default::default()
                });
            }
        }
        if page == "many" {
            for member in view.members.iter_mut().skip(2).take(4) {
                member.streams.insert("music".into(), "extra".into());
            }
        }
        if page == "emoji" {
            view.media.picker = chat::Picker::Emoji;
        }
        if page == "invite" {
            view.public_room = true;
            view.panel = Panel::Invite;
        }
        if page == "duo" {
            view.chat = false;
        }
        if matches!(page, "alone" | "screen" | "screen-wide") {
            view.members.truncate(1);
            view.messages.clear();
            view.chat = false;
        }
        view
    }
}

// One desktop window, one UI thread. Keep video frames and the lobby art in their original colors.
thread_local! { static LIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
fn set_theme(light: bool, window: &mut Window, cx: &mut App) {
    use gpui_component::{Theme, ThemeMode};
    LIGHT.set(light);
    Theme::change(
        if light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        Some(window),
        cx,
    );
}
fn paint(value: u32) -> Rgba {
    rgb(if LIGHT.get() {
        match value {
            BG => 0xf7f8fa,
            PANEL => 0xeff1f4,
            CONTROL => 0xe3e6eb,
            FG => 0x16191e,
            DIM => 0x50586a,
            LINE | 0x353942 | 0x34383f | 0x30333a | 0x33363a => 0xd5d9de,
            0x1c1f24 | 0x1b1d20 => 0xffffff,
            0x373d46 | 0x343941 => 0xcbd3dc,
            0xe8f7f2 => 0x191c20,
            0x243b36 => 0xc9f2e5,
            GREEN => 0x08795d,
            RED => 0xc62d32,
            0x43272e => 0xf5dadb,
            _ => value,
        }
    } else {
        value
    })
}
