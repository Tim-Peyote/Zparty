use super::*;
use gpui_component::slider::{Slider, SliderEvent, SliderState};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tab {
    Voice,
    Camera,
    Video,
    Party,
    Effects,
    Appearance,
    Server,
}
const TABS: [(Tab, &str, &str); 7] = [
    (Tab::Voice, "mic", "Голос и звук"),
    (Tab::Camera, "video", "Камера"),
    (Tab::Video, "monitor-up", "Трансляция"),
    (Tab::Party, "audio-lines", "Пати"),
    (Tab::Effects, "bell", "Уведомления"),
    (Tab::Appearance, "palette", "Оформление"),
    (Tab::Server, "server", "Сервер"),
];
const LEVELS: [&str; 4] = ["Выкл.", "Мягкое", "Среднее", "Сильное"];
#[derive(Clone, Copy, PartialEq)]
pub(super) enum List {
    Input,
    Output,
    Noise,
    Radio,
}
#[derive(Clone)]
pub(super) enum Edit {
    Tab(Tab),
    Menu(List),
    Mic(String),
    Output(String),
    Party(String),
    Noise(u8),
    Radio(usize),
    Studio,
    Test,
    Camera(u32),
    Height(u32),
    Rate(u32),
    Light(bool),
}
pub(super) struct Editor {
    pub tab: Tab,
    menu: Option<List>,
    draft: Prefs,
    outputs: Vec<String>,
    cameras: Vec<(u32, String)>,
    pub test: Option<zparty_native::MicPreview>,
    peak: u8,
    volume: Entity<SliderState>,
    effects: Entity<SliderState>,
}
impl Editor {
    pub(super) fn new(prefs: &Prefs, cx: &mut Context<Party>) -> Self {
        let volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(prefs.volume as f32)
        });
        cx.subscribe(&volume, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            this.settings.draft.volume = value.end().round() as u8;
            cx.notify();
        })
        .detach();
        let effects = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(prefs.effect_volume as f32)
        });
        cx.subscribe(&effects, |v, _, ev: &SliderEvent, cx| {
            let (SliderEvent::Change(val) | SliderEvent::Release(val)) = ev;
            v.settings.draft.effect_volume = val.end().round() as u8;
            if matches!(ev, SliderEvent::Release(_)) {
                v.send(Command::Cue("saved", v.settings.draft.effect_volume));
            }
            cx.notify();
        })
        .detach();
        Self {
            effects,
            tab: Tab::Voice,
            menu: None,
            draft: prefs.clone(),
            outputs: vec![],
            cameras: vec![],
            test: None,
            peak: 0,
            volume,
        }
    }
}
impl Party {
    pub(super) fn begin_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let e = &mut self.settings;
        e.tab = Tab::Voice;
        e.menu = None;
        e.test = None;
        e.outputs = zparty_native::outputs();
        e.draft = self.prefs.clone();
        e.effects.update(cx, |s, cx| {
            s.set_value(self.prefs.effect_volume as f32, w, cx)
        });
        e.volume
            .update(cx, |s, cx| s.set_value(self.volume as f32, w, cx));
    }
    pub(super) fn apply_settings(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let value = self.server.read(cx).value();
        let endpoint = if value.trim().is_empty() {
            String::new()
        } else {
            protocol::endpoint(value.trim())
                .inspect_err(|_| self.settings.tab = Tab::Server)?
                .to_string()
        };
        let mut next = self.settings.draft.clone();
        next.server = endpoint.to_string();
        self.settings.test = None;
        let change_mic = next.device != self.prefs.device;
        let change_output = next.output != self.prefs.output;
        let change_radio = next.ptt != self.prefs.ptt;
        self.prefs = next;
        if change_radio {
            self.configure_radio();
        }
        self.volume = self.prefs.volume;
        self.height = self.prefs.height;
        self.fps = self.prefs.fps;
        set_theme(self.prefs.light, w, cx);
        self.send(Command::Volume(self.volume));
        self.send(Command::Processing(self.prefs.mode));
        if change_output {
            self.send(Command::Output(self.prefs.output.clone()));
        }
        if change_mic {
            if self.preview_mic.take().is_some() {
                self.toggle_mic(cx);
            }
            if self.mic {
                self.send(Command::Input {
                    music: false,
                    device: Some(self.prefs.device.clone()),
                });
            }
        }
        Ok(())
    }
    pub(super) fn edit_settings(&mut self, change: Edit, cx: &mut Context<Self>) {
        let e = &mut self.settings;
        let menu = e.menu.take();
        match change {
            Edit::Tab(tab) => {
                e.tab = tab;
                e.test = None;
                if tab == Tab::Camera {
                    e.cameras = video::camera_list();
                }
            }
            Edit::Menu(list) => e.menu = (menu != Some(list)).then_some(list),
            Edit::Mic(d) => {
                e.test = None;
                e.draft.device = d;
            }
            Edit::Radio(index) => e.draft.ptt = index,
            Edit::Output(d) => e.draft.output = d,
            Edit::Party(d) => e.draft.party = d,
            Edit::Camera(i) => e.draft.camera = i,
            Edit::Noise(level) => e.draft.mode = (e.draft.mode & 4) | level,
            Edit::Studio => e.draft.mode ^= 4,
            Edit::Light(light) => e.draft.light = light,
            Edit::Height(h) => e.draft.height = h,
            Edit::Rate(f) => e.draft.fps = f,
            Edit::Test => {
                if e.test.take().is_some() {
                    return;
                }
                // Testing is local only. It never changes the room's mute state.
                match zparty_native::monitor(&e.draft.device) {
                    Err(err) => self.notice = err.to_string(),
                    Ok(test) => {
                        let peak = test.peak.clone();
                        e.peak = 0;
                        e.test = Some(test);
                        cx.spawn(async move |view, cx| {
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(55))
                                    .await;
                                if !view
                                    .update(cx, |v, cx| {
                                        let e = &mut v.settings;
                                        if !e
                                            .test
                                            .as_ref()
                                            .is_some_and(|t| std::sync::Arc::ptr_eq(&t.peak, &peak))
                                        {
                                            return false;
                                        }
                                        let level =
                                            peak.swap(0, std::sync::atomic::Ordering::Relaxed);
                                        if level != e.peak {
                                            e.peak = level;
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
                    }
                }
            }
        }
        cx.notify();
    }
    fn picker(
        &self,
        list: List,
        heading: &str,
        value: &str,
        items: &[String],
        cx: &Context<Self>,
    ) -> Div {
        let key = match list {
            List::Input => "input",
            List::Output => "output",
            List::Noise => "noise",
            List::Radio => "radio",
        };
        let open = self.settings.menu == Some(list);
        col()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(heading.to_owned())
            .child(
                self.button(key, "", "", FG, Action::Edit(Edit::Menu(list)), cx)
                    .justify_between()
                    .h(px(41.))
                    .bg(paint(BG))
                    .child(div().min_w_0().truncate().child(if value.is_empty() {
                        "По умолчанию".into()
                    } else {
                        value.to_owned()
                    }))
                    .child(icon(
                        if open { "chevron-up" } else { "chevron-down" },
                        15.,
                        DIM,
                    )),
            )
            .when(open, |el| {
                el.child(
                    col()
                        .id(format!("select-{key}"))
                        .max_h(px(158.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(
                            std::iter::once(String::new())
                                .filter(|_| !matches!(list, List::Noise | List::Radio))
                                .chain(items.iter().cloned())
                                .enumerate()
                                .map(|(i, d)| {
                                    let edit = match list {
                                        List::Input => Edit::Mic(d.clone()),
                                        List::Output => Edit::Output(d.clone()),
                                        List::Noise => Edit::Noise(i as u8),
                                        List::Radio => Edit::Radio(i),
                                    };
                                    self.button(
                                        format!("{key}-{i}"),
                                        if value == d { "check" } else { "" },
                                        if d.is_empty() {
                                            "По умолчанию"
                                        } else {
                                            &d
                                        },
                                        if value == d { GREEN } else { FG },
                                        Action::Edit(edit),
                                        cx,
                                    )
                                    .justify_start()
                                    .w_full()
                                }),
                        ),
                )
            })
    }
    fn voice_settings(&self, cx: &Context<Self>) -> Div {
        let e = &self.settings;
        let d = &e.draft;
        let studio = d.mode & 4 != 0;
        col().gap_3().child(row().items_start().gap_3()
                .child(self.picker(List::Input,"Микрофон",&d.device,&self.devices,cx))
                .child(self.picker(List::Output,"Динамики или наушники",&d.output,&e.outputs,cx)))
            .child(row().gap_4().child(self.button("test-mic","mic",if e.test.is_some(){"Остановить"}else{"Проверить микрофон"},FG,Action::Edit(Edit::Test),cx))
                .child(row().flex_1().gap(px(3.)).children((0..46).map(|i|div().flex_1().rounded_sm().h(px(14.)).bg(paint(if e.test.is_some() && e.peak as usize * 46>i*100 {GREEN}else{0x33363a}))))))
            .child(row().justify_between().child("Громкость звука").child(label(format!("{}%",d.volume))))
            .child(Slider::new(&e.volume).bg(paint(GREEN)).text_color(paint(GREEN)).accessibility_label("Громкость звука"))
            .child(div().h(px(1.)).bg(paint(LINE)).my_2())
            .child(col().p_3().gap_2().rounded(px(12.)).bg(paint(CONTROL)).border_1().border_color(paint(0x34383f))
                .child(row().id("studio").cursor_pointer().on_click(cx.listener(|v,_,w,cx|v.act(Action::Edit(Edit::Studio),w,cx)))
                    .child(icon("mic-vocal",17.,FG)).child(div().flex_1().child("Студийный голос"))
                    .child(row().w(px(36.)).h(px(21.)).p(px(3.)).rounded_full().bg(paint(if studio{GREEN}else{0x505150})).when(studio,|el|el.justify_end()).child(div().size(px(15.)).rounded_full().bg(paint(if studio{0x112620}else{0xffffff})))))
                .child(label("Выравнивает громкость микрофона и смягчает резкие звуки. Звук трансляции и репетиции остаётся без изменений.").text_size(px(12.))))
            .child(row().items_start().gap_3()
                .child(self.picker(List::Noise,"Шумоподавление",LEVELS[(d.mode&3) as usize],&LEVELS.map(String::from),cx))
                .child(self.picker(List::Radio,"Рация · удерживать",radio::KEYS[d.ptt],&radio::KEYS.map(String::from),cx)))
    }
    pub(super) fn settings_view(&self, window: &Window, cx: &Context<Self>) -> Div {
        let e = &self.settings;
        let d = &e.draft;
        let heading = TABS.iter().find(|t| t.0 == e.tab).unwrap().2;
        let content = col().gap_3();
        let body=match e.tab {
            Tab::Voice=>self.voice_settings(cx),
            Tab::Camera=>content.child("Камера").child(label("Выбранное устройство будет использоваться при следующем включении камеры."))
                .when(e.cameras.is_empty(),|el|el.child(label("Список камер недоступен. Проверьте разрешение на использование камеры.")))
                .children(e.cameras.iter().map(|(i,name)|self.button(format!("cam-{i}"),if d.camera==*i{"check"}else{"video"},name,if d.camera==*i{GREEN}else{FG},Action::Edit(Edit::Camera(*i)),cx).justify_start())),
            Tab::Video=>content.child("Максимальное разрешение").child(row().children([480,720,1080,1440,2160].into_iter().map(|h|self.button(format!("size-{h}"),"",&format!("{h}p"),if d.height==h{GREEN}else{FG},Action::Edit(Edit::Height(h)),cx).flex_1())))
                .child("Частота кадров").child(row().children([30,60].into_iter().map(|f|self.button(format!("rate-{f}"),"",&format!("{f} FPS"),if d.fps==f{GREEN}else{FG},Action::Edit(Edit::Rate(f)),cx).flex_1())))
                .child(label("Настройки применяются к следующему показу экрана или окна.")),
            Tab::Party=>content.child("Стереовход").child(label("Выбранный вход будет первым в списке «Пати». Передача начнётся только при выборе источника в комнате."))
                .children(std::iter::once(String::new()).chain(self.devices.iter().cloned()).enumerate().map(|(i,name)|self.button(format!("party-{i}"),if name==d.party{"check"}else{"audio-lines"},if name.is_empty(){"Без предпочтений"}else{&name},if name==d.party{GREEN}else{FG},Action::Edit(Edit::Party(name.clone())),cx).justify_start())),
            Tab::Effects=>content.child(row().justify_between().child("Громкость уведомлений").child(format!("{}%",d.effect_volume)))
                .child(Slider::new(&e.effects).bg(paint(GREEN)).text_color(paint(GREEN)).accessibility_label("Громкость уведомлений"))
                .child(label("При 0% звуки выключены. Во время передачи стереовхода или системного звука уведомления автоматически отключаются.")),
            Tab::Appearance=>content.child("Тема").child(row().children([(false,"Тёмная","moon"),(true,"Светлая","sun")].map(|(light,text,symbol)| self.button(text,symbol,text,if d.light==light{GREEN}else{FG},Action::Edit(Edit::Light(light)),cx).flex_1()))),
            Tab::Server=>content.child("Сервер комнаты").child(Input::new(&self.server))
                .child(row().child(self.button("cloud","","PeerJS",FG,Action::Endpoint(false),cx)).child(self.button("local","server","Локальный сервер",FG,Action::Endpoint(true),cx)))
                .child(label("Оставьте поле пустым для комнат с сайта ZParty. Для своего сервера укажите одинаковый адрес wss://…/ws у всех участников. Изменения применятся при следующем подключении.")),
        };
        let height = (f32::from(window.viewport_size().height) - 64.).min(696.);
        row()
            .gap_0()
            .items_stretch()
            .w(px(860.))
            .max_w(relative(0.96))
            .h(px(height))
            .rounded(px(18.))
            .bg(paint(0x1c1f24))
            .overflow_hidden()
            .border_1()
            .border_color(paint(0x353942))
            .shadow_xl()
            .child(
                col()
                    .w(px(198.))
                    .flex_none()
                    .pt_5()
                    .px_3()
                    .gap_1()
                    .rounded_l(px(18.))
                    .bg(paint(PANEL))
                    .border_r_1()
                    .border_color(paint(LINE))
                    .child(title("Настройки").text_size(px(20.)).ml_3().mb_5())
                    .children(TABS.map(|(tab, symbol, text)| {
                        self.button(
                            text,
                            symbol,
                            text,
                            if e.tab == tab { FG } else { DIM },
                            Action::Edit(Edit::Tab(tab)),
                            cx,
                        )
                        .h(px(40.))
                        .gap_3()
                        .justify_start()
                        .bg(paint(if e.tab == tab { CONTROL } else { PANEL }))
                        .when(e.tab == tab, |el| {
                            el.border_1().border_color(paint(0x353942))
                        })
                    })),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        row()
                            .flex_none()
                            .px_6()
                            .h(px(70.))
                            .justify_between()
                            .child(title(heading).text_size(px(20.)))
                            .child(self.tool("settings-x", "x", "Закрыть", DIM, Action::Close, cx)),
                    )
                    .child(
                        col()
                            .id("settings-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_6()
                            .pt_1()
                            .pb_4()
                            .text_size(px(13.))
                            .child(body),
                    )
                    .child(
                        row()
                            .flex_none()
                            .h(px(72.))
                            .px_6()
                            .border_t_1()
                            .border_color(paint(0x30333a))
                            .justify_end()
                            .child(self.button("cancel", "", "Отмена", FG, Action::Close, cx))
                            .child(self.button("save", "", "Сохранить", BG, Action::Submit, cx)),
                    ),
            )
    }
}
