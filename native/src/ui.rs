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
const PANEL: u32 = 0x181b20;
const CONTROL: u32 = 0x282c33;
const LINE: u32 = 0x2a2e34;
const FG: u32 = 0xf5f6f7;
const DIM: u32 = 0xa4aab4;
const GREEN: u32 = 0x80e4c7;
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
}
#[derive(Clone)]
enum Action {
    Open(Panel),
    Channel(String),
    Delete(String),
    Submit,
    Close,
    Leave,
    Copy,
    Mic,
    StopMusic,
    Watch(String, String),
    Share(Option<Source>),
    Height(u32),
    Rate(u32),
    System(Option<String>),
    Chat,
    Play(String),
    Listen(String, String),
    Send,
    Noise(u8),
    Studio,
    Device(String),
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    name: String,
    server: String,
    channels: Vec<Channel>,
    mode: u8,
    device: String,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            name: "Гость".into(),
            server: std::env::var("ZPARTY_SIGNAL_URL").unwrap_or_else(|_| LOCAL.into()),
            channels: vec![],
            mode: 2,
            device: String::new(),
        }
    }
}
fn path() -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "TimPeyote", "ZParty Native")
        .map(|d| d.config_dir().join("client.json"))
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
        .text_color(rgb(color))
}
fn row() -> Div {
    div().flex().flex_row().items_center().gap_2()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(DIM))
        .text_size(px(13.))
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(FG))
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
    messages: Vec<(String, String)>,
    history: ScrollHandle,
    notice: String,
    mic: bool,
    music: bool,
    audience: usize,
    watching: Vec<String>,
}
impl Party {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs: Prefs = path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let name = field("Ваше имя", &prefs.name, false, w, cx);
        let server = field("wss://…/ws", &prefs.server, false, w, cx);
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
            prefs,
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
            system: None,
            height: 1080,
            fps: 30,
            sharing: false,
            viewers: 0,
            video: None,
            chat: w.viewport_size().width >= px(1010.),
            tx: None,
            generation: 0,
            code: String::new(),
            me: String::new(),
            room: String::new(),
            members: vec![],
            messages: vec![],
            history: ScrollHandle::new(),
            notice: String::new(),
            mic: false,
            music: false,
            audience: 0,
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
        self.generation += 1;
        if let Some(tx) = self.tx.take() {
            let _ = tx.try_send(Command::Leave);
        }
        self.members.clear();
        self.messages.clear();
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
    fn receive(&mut self, event: Notice) {
        match event {
            Notice::Ready { title, code, id } => {
                self.room = title;
                self.code = code;
                self.me = id;
                self.notice.clear();
            }
            Notice::Roster(members) => self.members = members,
            Notice::Chat { author, body } => {
                if self.messages.len() >= 500 {
                    self.messages.remove(0);
                }
                self.messages.push((author, body));
                self.history.scroll_to_bottom();
            }
            Notice::Status {
                mic,
                music,
                audience,
                sharing,
                viewers,
                watching,
            } => {
                self.mic = mic;
                self.music = music;
                self.audience = audience;
                self.sharing = sharing;
                self.viewers = viewers;
                self.watching = watching;
            }
            Notice::Notice(s) => self.notice = s,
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
            self.prefs.server = protocol::endpoint(&self.server.read(cx).value())?.to_string();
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
        let connection = session::connect(
            Join {
                endpoint: self.prefs.server.clone(),
                title: self.selected.clone(),
                name,
                code,
                password,
            },
            self.prefs.mode,
        );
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
                        if view.watching.contains(&frame.key) {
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
                        view.receive(event);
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
        match act {
            Action::Open(panel) => {
                if self.tx.is_some() && matches!(panel, Panel::Create | Panel::Join) {
                    self.notice = "Сначала выйдите из текущей комнаты".into();
                } else {
                    self.panel = panel;
                    if matches!(panel, Panel::Party | Panel::Settings) {
                        self.devices = inputs();
                    }
                    if panel == Panel::Screen {
                        self.system = None;
                        self.devices = inputs();
                        self.screens.clear();
                        let generation = self.generation;
                        let list = cx.background_executor().spawn(async { video::sources() });
                        cx.spawn(async move |this, cx| {
                            let result = list.await;
                            let _ = this.update(cx, |view, cx| {
                                if view.panel != Panel::Screen || view.generation != generation {
                                    return;
                                }
                                match result {
                                    Ok(list) if !list.is_empty() => view.screens = list,
                                    _ => {
                                        view.notice =
                                            "Нет источников. Проверьте разрешение на запись экрана."
                                                .into()
                                    }
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                    if panel == Panel::Settings {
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
                self.panel = Panel::Home;
                self.password.update(cx, |v, cx| v.set_value("", w, cx));
            }
            Action::Leave => {
                self.reset();
                if let Some((_, img)) = self.video.take() {
                    cx.drop_image(img, Some(w));
                }
                self.message.update(cx, |v, cx| v.set_value("", w, cx));
            }
            Action::Submit => {
                if let Err(e) = self.submit(w, cx) {
                    self.notice = e.to_string()
                }
            }
            Action::Copy => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.code.clone()));
                self.notice = "Код скопирован".into();
            }
            Action::Mic => self.send(Command::Input {
                music: false,
                device: (!self.mic).then(|| self.prefs.device.clone()),
            }),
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
            Action::System(d) => self.system = d,
            Action::Chat => self.chat = !self.chat,
            Action::Share(source) => {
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
                    self.send(Command::Chat(text));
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
            .bg(rgb(fill))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(color))
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(if color == BG { GREEN } else { 0x373d46 })))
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
                if selected { GREEN } else { DIM },
                Action::Channel(name.to_string()),
                cx,
            )
            .flex_1()
            .min_w_0()
            .justify_start()
            .bg(rgb(if selected { CONTROL } else { PANEL }));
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
                    .bg(rgb(PANEL)),
                )
            })
    }
    fn rail(&self, cx: &Context<Self>) -> Div {
        let name = if self.me.is_empty() {
            self.name.read(cx).value().to_string()
        } else {
            self.prefs.name.clone()
        };
        col()
            .h_full()
            .w(px(242.))
            .bg(rgb(PANEL))
            .flex_none()
            .border_r_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .h(px(68.))
                    .px_5()
                    .gap_3()
                    .child(icon("mascot", 30., FG))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .child("ZParty"),
                    ),
            )
            .child(
                row()
                    .mt_3()
                    .px_4()
                    .justify_between()
                    .child(label("Каналы"))
                    .child(
                        self.button("create", "plus", "", DIM, Action::Open(Panel::Create), cx)
                            .bg(rgb(PANEL))
                            .px_1(),
                    ),
            )
            .child(
                col()
                    .id("channels")
                    .overflow_y_scroll()
                    .min_h_0()
                    .flex_1()
                    .px_3()
                    .gap_1()
                    .child(self.channel_row("", "Общая", cx))
                    .children(
                        self.prefs
                            .channels
                            .iter()
                            .map(|c| self.channel_row(&c.id, &c.title, cx)),
                    )
                    .child(
                        self.button(
                            "join",
                            "log-in",
                            "Войти по коду",
                            DIM,
                            Action::Open(Panel::Join),
                            cx,
                        )
                        .justify_start()
                        .mt_2()
                        .bg(rgb(PANEL)),
                    ),
            )
            .child(
                row()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(avatar(&name, 34., true))
                    .child(div().flex_1().truncate().child(name))
                    .child(
                        self.button(
                            "settings",
                            "settings",
                            "",
                            FG,
                            Action::Open(Panel::Settings),
                            cx,
                        )
                        .bg(rgb(PANEL))
                        .px_2(),
                    ),
            )
    }
    fn form(&self, cx: &Context<Self>) -> Div {
        let panel = self.panel;
        let (heading, submit) = match panel {
            Panel::Join => ("Войти по коду".to_owned(), "Войти"),
            Panel::Create => ("Новый канал".to_owned(), "Создать и войти"),
            Panel::Settings => ("Настройки".to_owned(), "Готово"),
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
                            .text_size(px(27.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
                    )
                    .when(panel != Panel::Home, |el| {
                        el.child(
                            self.button("close", "x", "", DIM, Action::Close, cx)
                                .bg(rgb(BG)),
                        )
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
            Panel::Settings => {
                content = content
                    .child(label("Шумоподавление"))
                    .child(
                        row().gap_1().children(
                            ["Выкл.", "Мягкое", "Среднее", "Сильное"]
                                .iter()
                                .enumerate()
                                .map(|(i, name)| {
                                    self.button(
                                        format!("noise-{i}"),
                                        "",
                                        name,
                                        if (self.prefs.mode & 3) == i as u8 {
                                            GREEN
                                        } else {
                                            FG
                                        },
                                        Action::Noise(i as u8),
                                        cx,
                                    )
                                    .flex_1()
                                    .px_1()
                                }),
                        ),
                    )
                    .child(
                        self.button(
                            "studio",
                            if self.prefs.mode & 4 != 0 {
                                "check"
                            } else {
                                "audio-lines"
                            },
                            "Студийный голос",
                            if self.prefs.mode & 4 != 0 { GREEN } else { FG },
                            Action::Studio,
                            cx,
                        )
                        .justify_start(),
                    )
                    .child(label("Микрофон"))
                    .child(
                        col()
                            .id("microphones")
                            .max_h(px(122.))
                            .overflow_y_scroll()
                            .gap_1()
                            .children(
                                std::iter::once(String::new())
                                    .chain(self.devices.iter().cloned())
                                    .enumerate()
                                    .map(|(i, d)| {
                                        let selected = self.prefs.device == d;
                                        self.button(
                                            format!("mic-{i}"),
                                            if selected { "check" } else { "mic" },
                                            if d.is_empty() {
                                                "Системное устройство"
                                            } else {
                                                &d
                                            },
                                            if selected { GREEN } else { FG },
                                            Action::Device(d.clone()),
                                            cx,
                                        )
                                        .justify_start()
                                    }),
                            ),
                    )
                    .child(label("Сервер для следующих подключений"))
                    .child(Input::new(&self.server));
            }
            Panel::Screen => {
                content =
                    content
                        .child(label("Максимальное разрешение"))
                        .child(row().gap_1().children(
                            [480, 720, 1080, 1440, 2160].into_iter().map(|h| {
                                self.button(
                                    format!("res-{h}"),
                                    "",
                                    &format!("{h}p"),
                                    if self.height == h { GREEN } else { FG },
                                    Action::Height(h),
                                    cx,
                                )
                                .flex_1()
                                .px_1()
                            }),
                        ))
                        .child(row().gap_1().children([30, 60].into_iter().map(|f| {
                            self.button(
                                format!("fps-{f}"),
                                "",
                                &format!("{f} FPS"),
                                if self.fps == f { GREEN } else { FG },
                                Action::Rate(f),
                                cx,
                            )
                            .flex_1()
                        })))
                        .child(label("Звук трансляции · вход или Loopback"))
                        .child(
                            col()
                                .id("sound")
                                .max_h(px(80.))
                                .overflow_y_scroll()
                                .gap_1()
                                .children(
                                    std::iter::once(None)
                                        .chain(self.devices.iter().cloned().map(Some))
                                        .enumerate()
                                        .map(|(i, d)| {
                                            let selected = d == self.system;
                                            self.button(
                                                format!("system-{i}"),
                                                if selected { "check" } else { "audio-lines" },
                                                d.as_deref().unwrap_or("Без звука"),
                                                if selected { GREEN } else { FG },
                                                Action::System(d.clone()),
                                                cx,
                                            )
                                            .justify_start()
                                            .w_full()
                                        }),
                                ),
                        )
                        .child(label("Выберите экран или окно для начала показа"))
                        .when(self.screens.is_empty() && self.notice.is_empty(), |el| {
                            el.child(label("Поиск источников…"))
                        })
                        .child(
                            col()
                                .id("sources")
                                .max_h(px(150.))
                                .overflow_y_scroll()
                                .gap_1()
                                .children(self.screens.iter().enumerate().map(
                                    |(i, (source, name))| {
                                        self.button(
                                            format!("source-{i}"),
                                            if matches!(source, Source::Monitor(_)) {
                                                "monitor"
                                            } else {
                                                "app-window"
                                            },
                                            name,
                                            FG,
                                            Action::Share(Some(source.clone())),
                                            cx,
                                        )
                                        .justify_start()
                                        .w_full()
                                    },
                                )),
                        );
            }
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
                                    "audio-lines",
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
                self.button(
                    "submit",
                    if panel == Panel::Settings {
                        "check"
                    } else {
                        "headphones"
                    },
                    submit,
                    BG,
                    Action::Submit,
                    cx,
                )
                .w_full()
                .h(px(44.))
                .mt_2(),
            )
        })
    }
    fn stage(&self, compact: bool, cx: &Context<Self>) -> Div {
        let people = self.members.iter().map(|m| {
            let mine = m.id == self.me;
            let name = if mine {
                format!("{} · Вы", m.name)
            } else {
                m.name.clone()
            };
            let mic = m.live("mic");
            row()
                .w_full()
                .bg(rgb(PANEL))
                .rounded_xl()
                .px_4()
                .py_3()
                .gap_3()
                .when(m.streams.len() < 2, |el| {
                    el.child(avatar(&m.name, 40., mine))
                })
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(title(name).truncate())
                        .when(m.streams.len() < 2, |el| {
                            el.child(label(if mic {
                                "Микрофон включён"
                            } else {
                                "Микрофон выключен"
                            }))
                        }),
                )
                .when_some(m.streams.get("screen"), |el, token| {
                    let active = self.watching.contains(&format!("{}:screen:{token}", m.id));
                    if mine {
                        el.child(
                            label(format!("В эфире · {}", self.viewers)).text_color(rgb(GREEN)),
                        )
                    } else {
                        el.child(
                            self.button(
                                format!("watch-{}", m.id),
                                "monitor",
                                if active {
                                    "Закрыть"
                                } else {
                                    "Смотреть"
                                },
                                GREEN,
                                Action::Watch(m.id.clone(), token.clone()),
                                cx,
                            )
                            .px_2(),
                        )
                    }
                })
                .when_some(m.streams.get("music"), |el, token| {
                    let active = self.watching.contains(&format!("{}:music:{token}", m.id));
                    if mine {
                        el.child(
                            label(format!("В эфире · {}", self.audience)).text_color(rgb(GREEN)),
                        )
                    } else {
                        el.child(self.button(
                            format!("stream-{}", m.id),
                            "audio-lines",
                            if active {
                                "Не слушать"
                            } else {
                                "Слушать"
                            },
                            GREEN,
                            Action::Listen(m.id.clone(), token.clone()),
                            cx,
                        ))
                    }
                })
                .child(icon(
                    if mic { "mic" } else { "mic-off" },
                    18.,
                    if mic { GREEN } else { DIM },
                ))
        });
        row()
            .w_full()
            .h_full()
            .gap_0()
            .items_start()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .p_4()
                    .gap_3()
                    .when_some(self.video.as_ref(), |el, (_, image)| {
                        el.child(
                            div()
                                .w_full()
                                .flex_1()
                                .min_h_0()
                                .bg(rgb(0x08090a))
                                .rounded_lg()
                                .overflow_hidden()
                                .child(img(image.clone()).size_full()),
                        )
                    })
                    .when(
                        self.video.is_none()
                            && self.watching.iter().any(|k| k.contains(":screen:")),
                        |el| el.child(label("Ожидание видео…")),
                    )
                    .child(
                        col()
                            .id("participants")
                            .when(self.video.is_some(), |el| el.max_h(px(155.)))
                            .overflow_y_scroll()
                            .flex_1()
                            .min_h_0()
                            .gap_2()
                            .children(people),
                    )
                    .child(
                        row().gap_1().flex_wrap().justify_center().children(
                            [
                                (
                                    "mute",
                                    if self.mic { "mic" } else { "mic-off" },
                                    if self.mic {
                                        "Выключить микрофон"
                                    } else {
                                        "Включить микрофон"
                                    },
                                    "Микрофон",
                                    if self.mic { GREEN } else { FG },
                                    Action::Mic,
                                ),
                                (
                                    "screen",
                                    "monitor",
                                    if self.sharing {
                                        "Завершить показ"
                                    } else {
                                        "Показать экран или окно"
                                    },
                                    if self.sharing {
                                        "Стоп"
                                    } else {
                                        "Экран"
                                    },
                                    if self.sharing { GREEN } else { FG },
                                    if self.sharing {
                                        Action::Share(None)
                                    } else {
                                        Action::Open(Panel::Screen)
                                    },
                                ),
                                (
                                    "party",
                                    "audio-lines",
                                    if self.music {
                                        "Остановить звук Пати"
                                    } else {
                                        "Передать стереозвук"
                                    },
                                    "Пати",
                                    if self.music { GREEN } else { FG },
                                    if self.music {
                                        Action::StopMusic
                                    } else {
                                        Action::Open(Panel::Party)
                                    },
                                ),
                                (
                                    "leave",
                                    "phone-off",
                                    "Выйти из комнаты",
                                    "Выйти",
                                    RED,
                                    Action::Leave,
                                ),
                            ]
                            .into_iter()
                            .map(
                                |(id, icon, hint, label, color, action)| {
                                    self.button(
                                        id,
                                        icon,
                                        if compact { "" } else { label },
                                        color,
                                        action,
                                        cx,
                                    )
                                    .when(compact, |el| el.w(px(49.)))
                                    .tooltip(move |w, cx| {
                                        gpui_component::tooltip::Tooltip::new(hint).build(w, cx)
                                    })
                                },
                            ),
                        ),
                    ),
            )
            .when(self.chat, |el| {
                el.child(
                    col()
                        .flex_none()
                        .w(px(284.))
                        .h_full()
                        .border_l_1()
                        .border_color(rgb(LINE))
                        .p_4()
                        .gap_3()
                        .child(
                            row()
                                .child(icon("message-square", 17., DIM))
                                .child(title("Чат")),
                        )
                        .child(
                            col()
                                .id("messages")
                                .track_scroll(&self.history)
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .gap_3()
                                .children(self.messages.iter().map(|(author, body)| {
                                    col()
                                        .flex_none()
                                        .gap_1()
                                        .child(label(author.clone()).text_color(rgb(GREEN)))
                                        .child(body.clone())
                                })),
                        )
                        .child(
                            row()
                                .child(div().flex_1().min_w_0().child(Input::new(&self.message)))
                                .child(
                                    self.button(
                                        "send",
                                        "send-horizontal",
                                        "",
                                        FG,
                                        Action::Send,
                                        cx,
                                    )
                                    .px_2(),
                                ),
                        ),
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
        .bg(rgb(if mine { 0x27483f } else { 0x34445e }))
        .text_color(rgb(if mine { GREEN } else { FG }))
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
impl Render for Party {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let live = !self.code.is_empty();
        let top = if live {
            self.room.clone()
        } else {
            self.selected.clone()
        };
        row()
            .size_full()
            .gap_0()
            .bg(rgb(BG))
            .text_color(rgb(FG))
            .text_size(px(14.))
            .child(self.rail(cx))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        row()
                            .flex_none()
                            .h(px(68.))
                            .border_b_1()
                            .border_color(rgb(LINE))
                            .px_5()
                            .gap_3()
                            .child(icon("volume-2", 20., DIM))
                            .child(title(top).truncate())
                            .child(div().flex_1())
                            .when(self.prefs.server == LOCAL, |el| {
                                el.child(label("Локальный сервер"))
                            })
                            .when(live, |el| {
                                el.child(self.button(
                                    "chat",
                                    "message-square",
                                    "Чат",
                                    if self.chat { GREEN } else { FG },
                                    Action::Chat,
                                    cx,
                                ))
                                .child(self.button(
                                    "copy",
                                    "copy",
                                    "Скопировать код",
                                    FG,
                                    Action::Copy,
                                    cx,
                                ))
                            }),
                    )
                    .when(!self.notice.is_empty(), |el| {
                        el.child(
                            row()
                                .px_5()
                                .py_2()
                                .justify_between()
                                .bg(rgb(PANEL))
                                .child(self.notice.clone())
                                .child(
                                    self.button("dismiss", "x", "", DIM, Action::Close, cx)
                                        .h(px(24.))
                                        .px_1(),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .justify_center()
                            .items_center()
                            .map(|el| {
                                if live && self.panel == Panel::Home {
                                    el.child(self.stage(
                                        self.chat && window.viewport_size().width < px(1060.),
                                        cx,
                                    ))
                                } else {
                                    el.child(self.form(cx))
                                }
                            }),
                    ),
            )
    }
}

#[cfg(feature = "preview")]
impl Party {
    pub fn preview(page: &str, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(w, cx);
        view.prefs = Prefs::default();
        view.name
            .update(cx, |field, cx| field.set_value("Гость", w, cx));
        view.server
            .update(cx, |field, cx| field.set_value(LOCAL, w, cx));
        if page == "settings" {
            view.panel = Panel::Settings;
            view.devices = vec!["USB Audio".into(), "Loopback 1–2".into()];
        }
        if page == "screen" {
            view.panel = Panel::Screen;
            view.devices = vec!["Loopback 1–2".into(), "USB Audio".into()];
            view.screens = vec![
                (Source::Monitor(1), "Экран 1 · 3840 × 2160".into()),
                (Source::Window(1, 1), "Logic Pro".into()),
            ];
        }
        if page == "call" {
            view.chat = true;
            view.me = "1".into();
            view.room = "Общая".into();
            view.code = "demo".into();
            view.members = vec![
                Member {
                    id: "1".into(),
                    name: "Гость".into(),
                    active: vec![],
                    streams: Default::default(),
                },
                Member {
                    id: "2".into(),
                    name: "Маша".into(),
                    active: vec!["mic".into(), "music".into()],
                    streams: std::collections::HashMap::from([
                        ("music".into(), "tone".into()),
                        ("screen".into(), "video".into()),
                    ]),
                },
            ];
            view.messages.push(("Маша".into(), "Слышно гитару?".into()));
        }
        view
    }
}
