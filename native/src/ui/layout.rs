use super::*;
use gpui_component::{Sizable, tooltip::Tooltip};
use std::sync::Arc;

type ImageData = Arc<RenderImage>;
pub(super) struct Art {
    lobby: ImageData,
    tile: ImageData,
}
impl Art {
    #[cfg(feature = "preview")]
    pub(super) fn fixture(&self) -> ImageData {
        self.lobby.clone()
    }
    pub fn new() -> Self {
        fn gradient(lobby: bool) -> ImageData {
            let buffer = image::RgbaImage::from_fn(480, 270, |x, y| {
                let u = x as f32 / 480.;
                let v = y as f32 / 270.;
                let mut color = if lobby {
                    [34., 41., 54.]
                } else {
                    [28., 33., 41.]
                };
                let mut blend = |cx: f32, cy: f32, rx: f32, ry: f32, top: [f32; 3], alpha: f32| {
                    let d = (((cx - u) / rx).powi(2) + ((cy - v) / ry).powi(2))
                        .sqrt()
                        .min(1.);
                    for (ch, source) in color.iter_mut().zip(top) {
                        *ch += (source - *ch) * alpha * (1. - d);
                    }
                };
                if lobby {
                    blend(0.6, 1., 0.51, 0.85, [29., 37., 52.], 1.);
                    blend(0.98, 0.20, 0.86, 0.7, [66., 112., 116.], 0.73);
                    blend(0.04, 0.05, 0.79, 0.78, [82., 104., 136.], 0.70);
                } else {
                    blend(0.50, 0.40, 0.67, 0.80, [57., 70., 87.], 1.);
                }
                image::Rgba([
                    color[2].round() as u8,
                    color[1].round() as u8,
                    color[0].round() as u8,
                    255,
                ])
            });
            Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
        }
        Self {
            lobby: gradient(true),
            tile: gradient(false),
        }
    }
}

impl Party {
    pub(super) fn toggle_mic(&mut self, cx: &mut Context<Self>) {
        if !self.code.is_empty() {
            if !self.mic && self.deaf {
                self.deaf = false;
                self.send(Command::Deaf(false));
            }
            self.send(Command::Input {
                music: false,
                device: (!self.mic).then(|| self.prefs.device.clone()),
            });
            return;
        }
        if self.tx.is_some() || self.preview_mic.take().is_some() {
            self.peak = 0;
            return;
        }
        self.deaf = false;
        match zparty_native::monitor(&self.prefs.device) {
            Ok(monitor) => {
                let peak = monitor.peak.clone();
                self.preview_mic = Some(monitor);
                cx.spawn(async move |view, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(55))
                            .await;
                        if !view
                            .update(cx, |v, cx| {
                                if !v
                                    .preview_mic
                                    .as_ref()
                                    .is_some_and(|m| Arc::ptr_eq(&m.peak, &peak))
                                {
                                    return false;
                                }
                                let n = peak.swap(0, std::sync::atomic::Ordering::Relaxed);
                                if n != v.peak {
                                    v.peak = n;
                                    cx.notify()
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
            }
            Err(e) => self.notice = e.to_string(),
        }
    }
    pub(super) fn toggle_camera(&mut self, cx: &mut Context<Self>) {
        self.cam_generation += 1;
        if self.cam || self.opening || self.local_cam.is_some() {
            self.local_cam = None;
            self.opening = false;
            self.cam = false;
            self.send(Command::Camera(None));
            if let Some(old) = self.cameras.remove(":local") {
                cx.drop_image(old, None)
            }
            return;
        }
        self.opening = true;
        let gen_id = self.cam_generation;
        let index = self.prefs.camera;
        let (sink, pictures) = async_channel::bounded(1);
        cx.spawn(async move |view, cx| {
            let camera = video::Camera::open(index, sink).await;
            if !view
                .update(cx, |v, cx| {
                    if gen_id != v.cam_generation {
                        return false;
                    }
                    v.opening = false;
                    cx.notify();
                    match camera {
                        Ok(camera) => {
                            if v.code.is_empty() {
                                v.local_cam = Some(camera)
                            } else {
                                v.send(Command::Camera(Some(camera)))
                            }
                            true
                        }
                        Err(e) => {
                            v.notice = e.to_string();
                            false
                        }
                    }
                })
                .unwrap_or(false)
            {
                return;
            }
            while let Ok(frame) = pictures.recv().await {
                if !view
                    .update(cx, |v, cx| {
                        if gen_id != v.cam_generation {
                            return false;
                        }
                        let image = Arc::new(RenderImage::new(vec![image::Frame::new(frame.bgra)]));
                        if let Some(old) = v.cameras.insert(frame.key, image) {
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
            let _ = view.update(cx, |v, cx| {
                if gen_id == v.cam_generation {
                    v.local_cam = None;
                    if let Some(image) = v.cameras.remove(":local") {
                        cx.drop_image(image, None);
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }

    pub(super) fn tool(
        &self,
        id: &'static str,
        symbol: &str,
        hint: &'static str,
        color: u32,
        act: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.button(id, symbol, "", color, act, cx)
            .p_0()
            .size(px(32.))
            .bg(transparent_black())
            .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
    }
    fn rail(&self, cx: &Context<Self>) -> Div {
        let live = !self.code.is_empty();
        let name = if self.me.is_empty() {
            self.name.read(cx).value().to_string()
        } else {
            self.prefs.name.clone()
        };
        let mic = self.mic || self.preview_mic.is_some();
        let list = col()
            .px_3()
            .gap_1()
            .min_h_0()
            .flex_1()
            .id("channel-list")
            .overflow_y_scroll()
            .child(self.channel_row("", "Общая", cx))
            .children(
                self.prefs
                    .channels
                    .iter()
                    .map(|c| self.channel_row(&c.id, &c.title, cx)),
            )
            .when(live, |el| {
                el.child(
                    col()
                        .ml_4()
                        .mt_1()
                        .gap_2()
                        .children(self.members.iter().map(|m| {
                            row()
                                .gap_2()
                                .child(self.account.person(m, 24., m.id == self.me))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .flex_1()
                                        .text_size(px(13.))
                                        .child(m.name.clone()),
                                )
                                .when(m.live("screen") || m.live("music"), |el| el.child(badge()))
                                .child(icon(
                                    if m.live("mic") { "mic" } else { "mic-off" },
                                    14.,
                                    DIM,
                                ))
                        })),
                )
            })
            .when(live, |el| {
                el.child(div().h(px(1.)).bg(paint(LINE)).mx_2().my_3())
                    .child(
                        self.button(
                            "join",
                            "log-in",
                            "Войти по коду",
                            DIM,
                            Action::Open(Panel::Join),
                            cx,
                        )
                        .bg(paint(PANEL))
                        .justify_start(),
                    )
            });
        col()
            .h_full()
            .w(px(218.))
            .flex_none()
            .bg(paint(PANEL))
            .border_r_1()
            .border_color(paint(LINE))
            .child(
                row()
                    .h(px(60.))
                    .flex_none()
                    .border_b_1()
                    .border_color(paint(LINE))
                    .px_4()
                    .gap_2()
                    .child(icon("mascot", 27., FG))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(19.))
                            .child("ZParty"),
                    )
                    .child(self.tool(
                        "hide-rail",
                        "panel-left",
                        "Скрыть каналы",
                        DIM,
                        Action::Collapse,
                        cx,
                    )),
            )
            .child(
                row()
                    .mt_4()
                    .mb_2()
                    .px_5()
                    .justify_between()
                    .child(
                        label("Каналы")
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(self.tool(
                        "create",
                        "plus",
                        "Создать канал",
                        DIM,
                        Action::Open(Panel::Create),
                        cx,
                    )),
            )
            .child(list)
            .child(
                row()
                    .h(px(64.))
                    .flex_none()
                    .px_2()
                    .gap_0()
                    .border_t_1()
                    .border_color(paint(LINE))
                    .child(
                        self.account
                            .me(&name, 31.)
                            .id("my-profile")
                            .cursor_pointer()
                            .tooltip(|w, cx| Tooltip::new("Профиль").build(w, cx))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.act(Action::Open(Panel::Account), w, cx)
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml_1()
                            .truncate()
                            .text_size(px(12.))
                            .when(live, |el| el.child(name)),
                    )
                    .child(
                        self.tool(
                            "mic-quick",
                            if mic { "mic" } else { "mic-off" },
                            if mic {
                                "Выключить микрофон"
                            } else {
                                "Включить микрофон"
                            },
                            if mic { FG } else { RED },
                            Action::Mic,
                            cx,
                        )
                        .w(px(26.)),
                    )
                    .child(
                        self.tool(
                            "mic-options",
                            "chevron-up",
                            "Настройки микрофона",
                            DIM,
                            Action::QuickMic,
                            cx,
                        )
                        .w(px(18.)),
                    )
                    .child(
                        self.tool(
                            "headphones",
                            if self.deaf {
                                "headphone-off"
                            } else {
                                "headphones"
                            },
                            if self.deaf {
                                "Включить звук"
                            } else {
                                "Отключить звук"
                            },
                            if self.deaf { RED } else { DIM },
                            Action::Deaf,
                            cx,
                        )
                        .w(px(26.)),
                    )
                    .child(
                        self.tool(
                            "sound-options",
                            "chevron-up",
                            "Громкость",
                            DIM,
                            Action::QuickOutput,
                            cx,
                        )
                        .w(px(18.)),
                    )
                    .child(self.tool(
                        "settings",
                        "settings",
                        "Настройки",
                        DIM,
                        Action::Open(Panel::Settings),
                        cx,
                    )),
            )
    }
    fn quick(&self, cx: &Context<Self>) -> Div {
        let mut menu = col()
            .absolute()
            .left(px(10.))
            .bottom(px(65.))
            .w(px(295.))
            .bg(paint(0x1c1f24))
            .p_3()
            .gap_2()
            .rounded_xl()
            .border_1()
            .border_color(paint(LINE))
            .shadow_lg()
            .occlude();
        if self.quick == 1 {
            menu = menu
                .child(label("Микрофон"))
                .child(
                    col()
                        .id("quick-inputs")
                        .max_h(px(150.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(
                            std::iter::once(String::new())
                                .chain(self.devices.iter().cloned())
                                .enumerate()
                                .map(|(i, d)| {
                                    self.button(
                                        format!("in-{i}"),
                                        if d == self.prefs.device {
                                            "check"
                                        } else {
                                            "mic"
                                        },
                                        if d.is_empty() {
                                            "По умолчанию"
                                        } else {
                                            &d
                                        },
                                        FG,
                                        Action::Device(d.clone()),
                                        cx,
                                    )
                                    .justify_start()
                                    .w_full()
                                }),
                        ),
                )
                .child(label("Шумоподавление"))
                .child(
                    row().gap_1().children(
                        ["Выкл.", "Мягкое", "Среднее", "Сильное"]
                            .iter()
                            .enumerate()
                            .map(|(i, t)| {
                                self.button(
                                    format!("strength-{i}"),
                                    "",
                                    t,
                                    if self.prefs.mode & 3 == i as u8 {
                                        GREEN
                                    } else {
                                        FG
                                    },
                                    Action::Noise(i as u8),
                                    cx,
                                )
                                .flex_1()
                                .px_0()
                                .text_size(px(12.))
                            }),
                    ),
                )
                .child(self.button(
                    "quick-studio",
                    "audio-lines",
                    "Студийный голос",
                    if self.prefs.mode & 4 != 0 { GREEN } else { FG },
                    Action::Studio,
                    cx,
                ));
        } else {
            menu = menu
                .child(label("Громкость звука"))
                .child(self.volume_row(cx))
        }
        menu.child(self.button(
            "quick-settings",
            "settings",
            "Голос и звук",
            FG,
            Action::Open(Panel::Settings),
            cx,
        ))
    }
    fn volume_row(&self, cx: &Context<Self>) -> Div {
        row()
            .gap_1()
            .children([0, 25, 50, 75, 100].into_iter().map(|n| {
                self.button(
                    format!("vol-{n}"),
                    "",
                    &format!("{n}%"),
                    if self.volume == n { GREEN } else { FG },
                    Action::Volume(n),
                    cx,
                )
                .px_0()
                .flex_1()
                .text_size(px(12.))
            }))
    }
    fn lobby(&self, window: &Window, cx: &Context<Self>) -> Div {
        let bounds = window.viewport_size();
        let available = f32::from(bounds.width) - if self.collapsed { 0. } else { 218. };
        let width = (available - 64.)
            .min(660.)
            .min(f32::from(bounds.height) * 1.02);
        let mic = self.preview_mic.is_some();
        let camera = self.local_cam.is_some() || self.opening;
        let control = |id, symbol, hint, active, action| {
            self.tool(
                id,
                symbol,
                hint,
                if active { 0x1a222f } else { 0xffffff },
                action,
                cx,
            )
            .size(px(42.))
            .rounded(px(14.))
            .border_1()
            .border_color(rgba(0xffffff14))
            .bg(if active {
                rgba(0xffffffff)
            } else {
                rgba(0x0b0e166b)
            })
        };
        let guest = self.name.read(cx).value().to_string();
        let cover = row()
            .relative()
            .justify_center()
            .w_full()
            .h(px(width * 9. / 16.))
            .rounded(px(22.))
            .overflow_hidden()
            .child(
                img(self.art.lobby.clone())
                    .rounded(px(22.))
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
            .map(|el| {
                if let Some(camera) = self.cameras.get(":local") {
                    el.child(
                        img(camera.clone())
                            .rounded(px(22.))
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                } else {
                    el.child(
                        row()
                            .size(px(108.))
                            .rounded_full()
                            .justify_center()
                            .bg(linear_gradient(
                                150.,
                                linear_color_stop(paint(0xebf6ff), 0.),
                                linear_color_stop(paint(0xcadce8), 1.),
                            ))
                            .shadow_lg()
                            .text_color(paint(0x293a50))
                            .text_size(px(40.))
                            .map(|a| {
                                if guest == "Гость" || guest.trim().is_empty() {
                                    a.child(icon("mascot", 67., 0x293a50))
                                } else {
                                    a.child(
                                        guest
                                            .chars()
                                            .next()
                                            .unwrap_or('Г')
                                            .to_uppercase()
                                            .to_string(),
                                    )
                                }
                            }),
                    )
                }
            })
            .when(mic, |el| {
                el.child(
                    row()
                        .absolute()
                        .top_4()
                        .left_4()
                        .bg(rgba(0x0b0e1680))
                        .rounded_lg()
                        .p_2()
                        .child(icon("mic", 15., 0xffffff))
                        .child(
                            div()
                                .w(px(86.))
                                .h(px(4.))
                                .bg(paint(0x4c5868))
                                .rounded_full()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(self.peak as f32 / 100.))
                                        .bg(paint(GREEN))
                                        .rounded_full(),
                                ),
                        ),
                )
            })
            .child(
                row()
                    .absolute()
                    .bottom(px(18.))
                    .gap(px(6.))
                    .child(control(
                        "lobby-mic",
                        if mic { "mic" } else { "mic-off" },
                        "Микрофон при входе",
                        mic,
                        Action::Mic,
                    ))
                    .child(control(
                        "lobby-camera",
                        if camera { "video" } else { "video-off" },
                        "Камера при входе",
                        camera,
                        Action::Camera,
                    ))
                    .child(control(
                        "lobby-settings",
                        "sliders-horizontal",
                        "Настройки звука",
                        false,
                        Action::Open(Panel::Settings),
                    )),
            );
        col().w(px(width)).gap(px(20.)).child(cover).child(
            row()
                .gap(px(10.))
                .h(px(54.))
                .child(
                    row()
                        .h_full()
                        .min_w_0()
                        .flex_1()
                        .px_3()
                        .bg(paint(0x1b1d20))
                        .border_1()
                        .border_color(paint(LINE))
                        .rounded(px(12.))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(label("Имя в канале").text_size(px(12.)))
                                .child(
                                    Input::new(&self.name)
                                        .appearance(false)
                                        .bordered(false)
                                        .small()
                                        .px_0()
                                        .text_size(px(17.)),
                                ),
                        )
                        .child(icon("pencil", 14., DIM)),
                )
                .child(
                    self.button(
                        "lobby-code",
                        "log-in",
                        "Войти по коду",
                        FG,
                        Action::Open(Panel::Join),
                        cx,
                    )
                    .h_full()
                    .w(px(156.))
                    .rounded(px(12.)),
                )
                .child(
                    self.button("submit", "", "Подключиться", BG, Action::Submit, cx)
                        .h_full()
                        .w(px(178.))
                        .justify_between()
                        .px_5()
                        .rounded(px(12.))
                        .bg(paint(FG))
                        .child(icon("arrow-right", 18., BG)),
                ),
        )
    }
    fn top(&self, cx: &Context<Self>) -> Div {
        let live = !self.code.is_empty();
        row()
            .h(px(60.))
            .flex_none()
            .px_5()
            .gap_3()
            .border_b_1()
            .border_color(paint(LINE))
            .when(self.collapsed, |el| {
                el.child(self.tool(
                    "rail",
                    "panel-left",
                    "Показать каналы",
                    DIM,
                    Action::Collapse,
                    cx,
                ))
            })
            .map(|el| {
                if live {
                    el.child(div().size(px(8.)).rounded_full().bg(paint(0x56be8b)))
                } else {
                    el.child(icon("volume-2", 18., DIM))
                }
            })
            .child(
                div()
                    .truncate()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if live {
                        self.room.clone()
                    } else {
                        self.selected.clone()
                    }),
            )
            .when(live, |el| {
                el.child(div().w(px(1.)).h(px(18.)).bg(paint(LINE)))
                    .child(icon("users", 16., DIM))
                    .child(label(self.members.len().to_string()))
            })
            .child(div().flex_1())
            .map(|el| {
                if live {
                    el.child(
                        self.button(
                            "invite",
                            "user-plus",
                            "Пригласить",
                            FG,
                            Action::Open(Panel::Invite),
                            cx,
                        )
                        .tooltip(|w, cx| Tooltip::new("Скопировать код комнаты").build(w, cx)),
                    )
                    .child(
                        row()
                            .p_1()
                            .gap_0()
                            .rounded_lg()
                            .bg(paint(0x1b1d21))
                            .child(
                                self.tool(
                                    "grid",
                                    "layout-grid",
                                    "Сетка",
                                    FG,
                                    Action::Focus(None),
                                    cx,
                                )
                                .when(!self.focused(), |el| el.bg(paint(CONTROL))),
                            )
                            .child(
                                self.tool(
                                    "focus",
                                    "layout-panel-top",
                                    "Фокус",
                                    FG,
                                    Action::Focus(Some(String::new())),
                                    cx,
                                )
                                .when(self.focused(), |el| el.bg(paint(CONTROL))),
                            ),
                    )
                    .child(
                        self.tool(
                            "chat",
                            "message-square",
                            "Чат",
                            if self.media.unread > 0 { GREEN } else { FG },
                            Action::Chat,
                            cx,
                        )
                        .relative()
                        .when(self.media.unread > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .rounded_full()
                                    .top_0()
                                    .right_0()
                                    .size(px(7.))
                                    .bg(paint(GREEN)),
                            )
                        })
                        .when(self.chat, |el| el.bg(paint(CONTROL))),
                    )
                } else {
                    el.child(
                        self.button(
                            "account",
                            "user-plus",
                            if self.account.user.is_some() {
                                "Профиль"
                            } else {
                                "Войти в аккаунт"
                            },
                            FG,
                            Action::Open(Panel::Account),
                            cx,
                        )
                        .tooltip(|w, cx| Tooltip::new("Профиль на этом устройстве").build(w, cx)),
                    )
                }
            })
    }
    fn tile(&self, m: &Member, height: f32, cx: &Context<Self>) -> Stateful<Div> {
        let mine = m.id == self.me;
        let key = m.id.clone();
        let image = self.cameras.get(if mine { ":local" } else { &m.id });
        let name = if mine {
            format!("{} (вы)", m.name)
        } else {
            m.name.clone()
        };
        let short = height < 110.;
        let title_size = (height * 0.44).clamp(16., 94.);
        let mic = m.live("mic");
        row()
            .id(SharedString::from(format!("member-{}", m.id)))
            .relative()
            .overflow_hidden()
            .justify_center()
            .size_full()
            .min_w_0()
            .min_h_0()
            .rounded(px(15.))
            .bg(paint(0x1b2129))
            .map(|el| {
                if let Some(camera) = image {
                    el.child(
                        img(camera.clone())
                            .rounded(px(15.))
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                } else {
                    el.child(
                        img(self.art.tile.clone())
                            .rounded(px(15.))
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .child(
                        self.account
                            .person(m, title_size, mine)
                            .when(height < 176., |el| el.mb(px(21.))),
                    )
                }
            })
            .child(
                row()
                    .absolute()
                    .left_2()
                    .max_w(relative(0.9))
                    .bottom_2()
                    .rounded_md()
                    .py_1()
                    .px_2()
                    .gap_1()
                    .when(short, |el| {
                        el.bottom(px(3.)).left_1().px_1().py_0().h(px(18.))
                    })
                    .bg(rgba(0x090b0fbe))
                    .child(icon(
                        if mic { "mic" } else { "mic-off" },
                        if short { 11. } else { 14. },
                        if mic { 0xffffff } else { 0xff9f9f },
                    ))
                    .child(
                        div()
                            .text_size(px(if short { 10. } else { 12. }))
                            .min_w_0()
                            .text_color(paint(0xffffff))
                            .truncate()
                            .child(name),
                    ),
            )
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, w, cx| {
                let target = if v.focused_member().is_some_and(|m| m.id == key) {
                    None
                } else {
                    Some(key.clone())
                };
                v.act(Action::Focus(target), w, cx);
            }))
    }
    fn focused(&self) -> bool {
        self.focus.is_some() || (!self.manual_grid && self.video.is_some())
    }
    fn focused_member(&self) -> Option<&Member> {
        if !self.focused() {
            return None;
        }
        self.members
            .iter()
            .find(|m| Some(&m.id) == self.focus.as_ref())
            .or_else(|| {
                if self.video.is_some() {
                    return None;
                }
                self.members
                    .iter()
                    .find(|m| m.id != self.me && m.live("camera"))
                    .or_else(|| self.members.iter().find(|m| m.id != self.me))
                    .or_else(|| self.members.first())
            })
    }
    fn gallery(&self, window: &Window, cx: &Context<Self>) -> Div {
        use zparty_room::gallery::{GAP, Size, focus, grid};
        let viewport = window.viewport_size();
        let sidebar = if self.collapsed { 0. } else { 218. };
        let chat = if self.chat { 284. } else { 0. };
        let strip = if self.members.iter().any(|m| !m.streams.is_empty()) {
            51. + 12.
        } else {
            0.
        };
        let pending = self.video.is_none() && self.watching.iter().any(|k| k.contains(":screen:"));
        let bounds = Size::new(
            f32::from(viewport.width) as f64 - sidebar - chat - 28.,
            f32::from(viewport.height) as f64
                - 60.
                - 26.
                - 52.
                - 12.
                - strip
                - if pending { 28. } else { 0. },
        );
        let mut gallery = col().flex_1().min_w_0().min_h_0().gap_2().overflow_hidden();
        if pending {
            gallery = gallery.child(label("Ожидание видео…").h(px(20.)).flex_none());
        }
        let mut items: Vec<_> = self.members.iter().map(Some).collect();
        if self.video.is_some() {
            items.insert(0, None);
        }
        let count = items.len();
        if count == 0 {
            return gallery;
        }
        let selected = self.focused_member();
        let main_index = selected
            .and_then(|m| items.iter().position(|v| v.is_some_and(|x| x.id == m.id)))
            .unwrap_or(0);
        let tile = |item: Option<&Member>, size: Size| {
            let frame = div()
                .flex_none()
                .w(px(size.w as f32))
                .h(px(size.h as f32))
                .overflow_hidden();
            if let Some(m) = item {
                frame.child(self.tile(m, size.h as f32, cx))
            } else {
                let image = &self.video.as_ref().unwrap().1;
                frame.child(
                    div()
                        .id("live-screen")
                        .size_full()
                        .rounded(px(14.))
                        .bg(paint(0x050608))
                        .child(
                            img(image.clone())
                                .rounded(px(14.))
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                        .cursor_pointer()
                        .on_click(cx.listener(|v, _, w, cx| {
                            let target = if v.focused() && v.focused_member().is_none() {
                                None
                            } else {
                                Some(String::new())
                            };
                            v.act(Action::Focus(target), w, cx);
                        })),
                )
            }
        };
        if !self.focused() {
            let g = grid(bounds, count, self.video.is_some());
            let height = count.div_ceil(g.columns) as f64 * (g.tile.h + GAP) - GAP;
            let rows = col()
                .id("live-grid")
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .gap_2()
                .children(items.chunks(g.columns).map(|row_items| {
                    row()
                        .justify_center()
                        .w_full()
                        .flex_none()
                        .h(px(g.tile.h as f32))
                        .children(row_items.iter().map(|m| tile(*m, g.tile)))
                }));
            return gallery.child(
                col()
                    .flex_1()
                    .min_h_0()
                    .when(height <= bounds.h, |el| el.justify_center())
                    .child(rows),
            );
        }
        let current = items.remove(main_index);
        let image = match current {
            Some(m) => self
                .cameras
                .get(if m.id == self.me { ":local" } else { &m.id }),
            None => self.video.as_ref().map(|v| &v.1),
        };
        let aspect = image
            .map(|img| {
                let s = img.size(0);
                s.width.0 as f64 / s.height.0.max(1) as f64
            })
            .unwrap_or_default();
        let f = focus(bounds, count, aspect);
        let stage = row()
            .min_w_0()
            .min_h_0()
            .flex_1()
            .justify_center()
            .child(tile(current, f.main));
        if items.is_empty() {
            return gallery.child(stage);
        }
        let extent = if f.side { f.thumb.h } else { f.thumb.w };
        let available = if f.side { bounds.h } else { bounds.w };
        let thumbs = div()
            .id(if f.side { "side-strip" } else { "bottom-strip" })
            .flex()
            .gap_2()
            .items_center()
            .flex_none()
            .map(|el| {
                if f.side {
                    el.flex_col().overflow_y_scroll().w(px(f.thumb.w as f32))
                } else {
                    el.flex_row().overflow_x_scroll().h(px(f.thumb.h as f32))
                }
            })
            .when(
                items.len() as f64 * (extent + GAP) - GAP <= available,
                |el| el.justify_center(),
            )
            .children(items.into_iter().map(|m| tile(m, f.thumb)));
        gallery.child(
            div()
                .flex()
                .flex_1()
                .gap_2()
                .min_h_0()
                .min_w_0()
                .when(!f.side, |el| el.flex_col())
                .child(stage)
                .child(thumbs),
        )
    }
    fn broadcasts(&self, window: &Window, cx: &Context<Self>) -> Div {
        let width = f32::from(window.viewport_size().width)
            - if self.collapsed { 0. } else { 218. }
            - if self.chat { 284. } else { 0. }
            - 28.;
        let streams = self
            .members
            .iter()
            .flat_map(|m| {
                ["screen", "music"]
                    .into_iter()
                    .filter_map(move |kind| m.streams.get(kind).map(|token| (m, kind, token)))
            })
            .collect::<Vec<_>>();
        let pages_needed = streams.len() > ((width + 8.) / 172.).floor() as usize;
        let available = width - if pages_needed { 80. } else { 0. };
        let count = ((available + 8.) / 172.).floor().max(1.) as usize;
        let pages = streams.len().div_ceil(count).max(1);
        let page = self.broadcast_page.min(pages - 1);
        let card = ((available + 8.) / count.min(streams.len().max(1)) as f32 - 8.).min(255.);
        let small = card < 230.;
        let mut strip = row().h(px(51.)).flex_none().min_w_0();
        if pages > 1 {
            strip = strip.child(self.tool(
                "back-stream",
                "chevron-left",
                "Предыдущие эфиры",
                FG,
                Action::BroadcastPage((page + pages - 1) % pages),
                cx,
            ));
        }
        for (m, kind, token) in streams.into_iter().skip(page * count).take(count) {
            let screen = kind == "screen";
            let own = self.me == m.id;
            let active = self.watching.contains(&format!("{}:{kind}:{token}", m.id));
            let action = match (own, screen) {
                (true, true) => Action::Share(None),
                (true, false) => Action::StopMusic,
                (_, true) => Action::Watch(m.id.clone(), token.clone()),
                (_, false) => Action::Listen(m.id.clone(), token.clone()),
            };
            let caption = if active || own {
                ""
            } else if screen {
                "Смотреть"
            } else {
                "Слушать"
            };
            let symbol = if own {
                "square"
            } else if active {
                "x"
            } else {
                ""
            };
            let detail = if screen {
                "Трансляция"
            } else {
                "Пати"
            };
            strip = strip.child(
                row()
                    .h_full()
                    .w(px(card))
                    .px_2()
                    .flex_none()
                    .rounded_lg()
                    .bg(paint(PANEL))
                    .border_1()
                    .border_color(paint(LINE))
                    .when(!small, |el| {
                        el.child(icon(
                            if screen { "monitor" } else { "audio-lines" },
                            17.,
                            GREEN,
                        ))
                    })
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                row()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .child(if own {
                                                "Вы".into()
                                            } else {
                                                m.name.clone()
                                            }),
                                    )
                                    .when(!small, |el| el.child(badge()))
                                    .when(small, |el| {
                                        el.child(
                                            div()
                                                .flex_none()
                                                .size(px(6.))
                                                .rounded_full()
                                                .bg(paint(RED)),
                                        )
                                    }),
                            )
                            .child(
                                label(if own {
                                    format!(
                                        "{detail} · {}",
                                        if screen { self.viewers } else { self.audience }
                                    )
                                } else {
                                    detail.to_string()
                                })
                                .truncate()
                                .text_size(px(11.)),
                            ),
                    )
                    .child(
                        self.button(format!("{}-{kind}", m.id), symbol, caption, FG, action, cx)
                            .h(px(30.))
                            .px_2()
                            .text_size(px(12.))
                            .tooltip(move |w, cx| {
                                Tooltip::new(if own {
                                    "Завершить эфир"
                                } else if active {
                                    "Отключиться от эфира"
                                } else {
                                    caption
                                })
                                .build(w, cx)
                            }),
                    ),
            );
        }
        if pages > 1 {
            strip = strip.child(self.tool(
                "next-stream",
                "chevron-right",
                "Следующие эфиры",
                FG,
                Action::BroadcastPage((page + 1) % pages),
                cx,
            ));
        }
        strip
    }
    fn stage(&self, compact: bool, window: &Window, cx: &Context<Self>) -> Div {
        let controls = row()
            .gap_1()
            .h(px(52.))
            .p_1()
            .rounded(px(18.))
            .bg(paint(CONTROL))
            .border_1()
            .border_color(paint(0x383c43))
            .shadow_md()
            .child(
                self.tool(
                    "video",
                    if self.cam { "video" } else { "video-off" },
                    if self.cam {
                        "Выключить камеру"
                    } else {
                        "Включить камеру"
                    },
                    if self.cam { GREEN } else { FG },
                    Action::Camera,
                    cx,
                )
                .size(px(41.)),
            )
            .child(div().w(px(1.)).h(px(20.)).bg(paint(0x40434a)))
            .child(
                self.button(
                    "share",
                    "monitor-up",
                    if compact {
                        ""
                    } else if self.sharing {
                        "Завершить показ"
                    } else {
                        "Трансляция"
                    },
                    if self.sharing { GREEN } else { FG },
                    if self.sharing {
                        Action::Share(None)
                    } else {
                        Action::Open(Panel::Screen)
                    },
                    cx,
                )
                .tooltip(|w, cx| Tooltip::new("Показ экрана или окна").build(w, cx)),
            )
            .child(
                self.button(
                    "party",
                    "audio-lines",
                    if compact {
                        ""
                    } else if self.music {
                        "Завершить Пати"
                    } else {
                        "Пати"
                    },
                    if self.music { GREEN } else { FG },
                    if self.music {
                        Action::StopMusic
                    } else {
                        Action::Open(Panel::Party)
                    },
                    cx,
                )
                .tooltip(|w, cx| Tooltip::new("Пати · стереозвук").build(w, cx)),
            )
            .child(
                self.tool("leave", "phone-off", "Выйти", 0xffffff, Action::Leave, cx)
                    .h(px(40.))
                    .w(px(50.))
                    .rounded(px(13.))
                    .bg(paint(0xde493f)),
            );
        row()
            .items_stretch()
            .gap_0()
            .size_full()
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap_3()
                    .px(px(14.))
                    .pt(px(14.))
                    .pb(px(12.))
                    .when(self.members.iter().any(|m| !m.streams.is_empty()), |el| {
                        el.child(self.broadcasts(window, cx))
                    })
                    .child(self.gallery(window, cx))
                    .child(row().justify_center().child(controls)),
            )
            .when(self.chat, |el| el.child(self.chat_view(cx)))
    }
}
fn badge() -> Div {
    div()
        .rounded_sm()
        .bg(paint(0x422129))
        .text_color(paint(0xff8896))
        .text_size(px(9.))
        .font_weight(FontWeight::BOLD)
        .px_1()
        .child("В ЭФИРЕ")
}
impl Render for Party {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let live = !self.code.is_empty();
        let compact = window.viewport_size().width < px(1040.) && self.chat && !self.collapsed;
        let base = div()
            .flex()
            .flex_1()
            .size_full()
            .justify_center()
            .items_center()
            .min_h_0()
            .min_w_0()
            .map(|el| {
                if live {
                    el.child(self.stage(compact, window, cx))
                } else {
                    el.child(self.lobby(window, cx))
                }
            });
        row()
            .relative()
            .size_full()
            .gap_0()
            .font_family("Inter")
            .bg(paint(BG))
            .text_color(paint(FG))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .when(!self.collapsed, |el| el.child(self.rail(cx)))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.top(cx))
                    .child(base),
            )
            .when(
                live && self.chat
                    && self.panel == Panel::Home
                    && self.media.picker != chat::Picker::Closed,
                |el| el.child(self.chat_picker(cx)),
            )
            .when(
                self.panel != Panel::Home || self.tx.is_some() && !live,
                |el| {
                    el.child(
                        row()
                            .absolute()
                            .inset_0()
                            .bg(rgba(0x000000a6))
                            .justify_center()
                            .occlude()
                            .map(|overlay| {
                                if self.panel == Panel::Settings {
                                    overlay.child(self.settings_view(window, cx))
                                } else {
                                    overlay.child(
                                        col()
                                            .max_h(relative(0.94))
                                            .id("dialog")
                                            .overflow_y_scroll()
                                            .bg(paint(0x1c1f24))
                                            .p_6()
                                            .when(window.viewport_size().height < px(705.), |el| {
                                                el.py_3()
                                            })
                                            .rounded(px(18.))
                                            .border_1()
                                            .border_color(paint(0x353942))
                                            .child(self.form(
                                                window.viewport_size().height < px(705.),
                                                cx,
                                            )),
                                    )
                                }
                            }),
                    )
                },
            )
            .when(self.quick != 0, |el| el.child(self.quick(cx)))
            .when(!self.notice.is_empty(), |el| {
                el.child(
                    row()
                        .absolute()
                        .top(px(66.))
                        .right_4()
                        .p_3()
                        .rounded_lg()
                        .bg(paint(CONTROL))
                        .shadow_lg()
                        .child(self.notice.clone())
                        .child(self.tool("dismiss", "x", "Закрыть", DIM, Action::Dismiss, cx)),
                )
            })
    }
}
