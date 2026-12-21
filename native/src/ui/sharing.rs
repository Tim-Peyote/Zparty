use super::*;
use std::sync::Arc;
#[derive(Clone)]
pub(super) enum Step {
    Kind(bool),
    Sources,
    Preview(usize),
    Sound,
}
#[derive(Default)]
pub(super) struct Chooser {
    monitor: bool,
    selecting: bool,
    pub sound: bool,
    pending: bool,
    revision: u64,
    selected: Option<(usize, Arc<RenderImage>)>,
}
impl Chooser {
    pub fn clear(&mut self) {
        *self = Self {
            revision: self.revision + 1,
            ..Self::default()
        };
    }
}
impl Party {
    pub(super) fn choose(&mut self, step: Step, cx: &mut Context<Self>) {
        let c = &mut self.chooser;
        c.revision += 1;
        let revision = c.revision;
        if let Some((_, img)) = c.selected.take() {
            cx.drop_image(img, None);
        }
        c.pending = false;
        match step {
            Step::Kind(monitor) => {
                c.monitor = monitor;
                c.selecting = false;
            }
            Step::Sound => c.sound = !c.sound,
            Step::Sources => {
                self.screens.clear();
                c.selecting = true;
                c.pending = true;
                let list = cx.background_executor().spawn(async { video::sources() });
                cx.spawn(async move |this, cx| {
                    let result = list.await;
                    let _ = this.update(cx, |v, cx| {
                        if v.panel != Panel::Screen || v.chooser.revision != revision {
                            return;
                        }
                        v.chooser.pending = false;
                        match result {
                            Ok(list) => {
                                v.screens = list
                                    .into_iter()
                                    .filter(|(src, _)| {
                                        matches!(src, Source::Monitor(_)) == v.chooser.monitor
                                    })
                                    .collect()
                            }
                            Err(e) => v.notice = e.to_string(),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Step::Preview(index) => {
                let Some((source, _)) = self.screens.get(index) else {
                    return;
                };
                c.pending = true;
                let source = source.clone();
                let height = self.height;
                let task = cx
                    .background_executor()
                    .spawn(async move { video::thumbnail(source, height) });
                cx.spawn(async move |this, cx| {
                    let frame = task.await;
                    let _ = this.update(cx, |v, cx| {
                        if v.panel != Panel::Screen || v.chooser.revision != revision {
                            return;
                        }
                        v.chooser.pending = false;
                        match frame {
                            Ok(image) => {
                                v.chooser.selected = Some((
                                    index,
                                    Arc::new(RenderImage::new(vec![image::Frame::new(image)])),
                                ))
                            }
                            Err(e) => v.notice = e.to_string(),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }
    pub(super) fn sharing_view(&self, compact: bool, cx: &Context<Self>) -> Div {
        let c = &self.chooser;
        let body = col()
            .gap_3()
            .when(compact, |el| el.gap(px(6.)))
            .text_size(px(13.));
        let back = |step| {
            self.button(
                "previous",
                "arrow-left",
                "Назад",
                FG,
                Action::Choose(step),
                cx,
            )
        };
        if let Some((index, image)) = &c.selected {
            let (source, name) = &self.screens[*index];
            return body
                .child(div().truncate().child(name.clone()))
                .child(
                    img(image.clone())
                        .rounded(px(12.))
                        .w_full()
                        .h(px(230.))
                        .object_fit(ObjectFit::Contain),
                )
                .child(label(format!(
                    "{} · {} FPS · {}",
                    resolution(self.height),
                    self.fps,
                    self.system.as_deref().unwrap_or("Без звука")
                )))
                .child(
                    row().child(back(Step::Sources)).child(
                        self.button(
                            "start",
                            "monitor-up",
                            "Начать показ",
                            BG,
                            Action::Share(Some(source.clone())),
                            cx,
                        )
                        .flex_1(),
                    ),
                );
        }
        if c.selecting {
            return body
                .child(if c.monitor {
                    "Выберите экран"
                } else {
                    "Выберите окно приложения"
                })
                .when(c.pending, |el| el.child(label("Загрузка…")))
                .when(!c.pending && self.screens.is_empty(), |el| {
                    el.child(label(
                        "Нет доступных источников. Проверьте разрешение на запись экрана.",
                    ))
                })
                .child(
                    col()
                        .id("sources")
                        .max_h(px(305.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(self.screens.iter().enumerate().map(|(i, (_, name))| {
                            self.button(
                                format!("source-{i}"),
                                if c.monitor { "monitor" } else { "app-window" },
                                name,
                                FG,
                                Action::Choose(Step::Preview(i)),
                                cx,
                            )
                            .justify_start()
                            .w_full()
                        })),
                )
                .child(back(Step::Kind(c.monitor)));
        }
        let segment = |selected: bool| if selected { 0x343941 } else { BG };
        let group = || col().p_1().rounded(px(11.)).bg(paint(BG));
        body.child("Источник")
            .child(
                row().children(
                    [
                        (false, "app-window", "Окно приложения"),
                        (true, "monitor", "Весь экран"),
                    ]
                    .map(|(monitor, symbol, text)| {
                        self.button(
                            text,
                            symbol,
                            text,
                            if c.monitor == monitor { FG } else { DIM },
                            Action::Choose(Step::Kind(monitor)),
                            cx,
                        )
                        .flex_1()
                        .flex_col()
                        .h(px(if compact { 52. } else { 66. }))
                        .gap_1()
                        .text_size(px(13.))
                        .when(c.monitor == monitor, |el| {
                            el.bg(paint(0x343941))
                                .border_1()
                                .border_color(paint(0x838b95))
                        })
                    }),
                ),
            )
            .child(label("Если игры нет в списке окон, выберите «Весь экран».").text_size(px(12.)))
            .child("Разрешение")
            .child(
                group().children([[480, 720, 1080], [1440, 2160, 0]].map(|items| {
                    row().gap_1().children(items.map(|h| {
                        self.button(
                            format!("res-{h}"),
                            "",
                            &resolution(h),
                            if self.height == h { FG } else { DIM },
                            Action::Height(h),
                            cx,
                        )
                        .flex_1()
                        .h(px(32.))
                        .bg(paint(segment(self.height == h)))
                    }))
                })),
            )
            .child(
                label("«Оригинал» сохраняет пропорции и размер источника до 4K.")
                    .text_size(px(12.)),
            )
            .child("Частота кадров")
            .child(group().child(row().gap_1().children([30, 60].map(|f| {
                self.button(
                    format!("fps-{f}"),
                    "",
                    &format!("{f} FPS"),
                    if self.fps == f { FG } else { DIM },
                    Action::Rate(f),
                    cx,
                )
                .flex_1()
                .h(px(32.))
                .bg(paint(segment(self.fps == f)))
            }))))
            .child("Источник звука")
            .child(
                self.button("source-audio", "", "", FG, Action::Choose(Step::Sound), cx)
                    .bg(paint(BG))
                    .justify_between()
                    .child(
                        div()
                            .truncate()
                            .child(self.system.clone().unwrap_or("Без звука".into())),
                    )
                    .child(icon("chevron-down", 16., DIM)),
            )
            .when(c.sound, |el| {
                el.child(
                    col()
                        .id("loopback")
                        .max_h(px(128.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(
                            std::iter::once(None)
                                .chain(self.devices.iter().cloned().map(Some))
                                .enumerate()
                                .map(|(i, device)| {
                                    self.button(
                                        format!("audio-{i}"),
                                        if self.system == device {
                                            "check"
                                        } else {
                                            "audio-lines"
                                        },
                                        device.as_deref().unwrap_or("Без звука"),
                                        FG,
                                        Action::System(device.clone()),
                                        cx,
                                    )
                                    .justify_start()
                                    .w_full()
                                }),
                        ),
                )
            })
            .child(
                label("Для передачи звука с компьютера выберите вход Loopback.").text_size(px(12.)),
            )
            .child(
                self.button(
                    "choose",
                    "",
                    if c.monitor {
                        "Выбрать экран"
                    } else {
                        "Выбрать окно"
                    },
                    BG,
                    Action::Choose(Step::Sources),
                    cx,
                )
                .h(px(43.))
                .bg(paint(FG)),
            )
    }
}
fn resolution(h: u32) -> String {
    if h == 0 {
        "Оригинал".into()
    } else {
        format!("{h}p")
    }
}
