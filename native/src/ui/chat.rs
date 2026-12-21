use super::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};
use zparty_native::gifs::{self, Gif};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Picker {
    Closed,
    Emoji,
    Gifs,
}
#[derive(Clone)]
pub(super) enum Edit {
    Show(Picker),
    Group(usize),
    Insert(&'static str),
    Page(usize),
    Website,
    Send(Gif),
    Reload(String),
}
type Key = (String, bool);
pub(super) struct Media {
    pub picker: Picker,
    pub unread: usize,
    group: usize,
    search: Field,
    revision: u64,
    offset: usize,
    more: bool,
    results: Vec<Gif>,
    status: String,
    images: HashMap<Key, Arc<RenderImage>>,
    queue: VecDeque<Key>,
    active: Vec<Key>,
    recent: VecDeque<String>,
}
impl Media {
    pub fn new(w: &mut Window, cx: &mut Context<Party>) -> Self {
        let search = field("Поиск GIF", "", false, w, cx);
        cx.subscribe(&search, |v, _, ev: &InputEvent, cx| {
            if v.media.picker == Picker::Gifs && matches!(ev, InputEvent::Change) {
                v.search_gifs(0, cx);
            }
        })
        .detach();
        Self {
            picker: Picker::Closed,
            group: 0,
            unread: 0,
            search,
            revision: 0,
            offset: 0,
            more: false,
            results: vec![],
            status: String::new(),
            images: Default::default(),
            queue: Default::default(),
            active: vec![],
            recent: Default::default(),
        }
    }
    fn clear_page(&mut self) {
        self.revision += 1;
        self.results.clear();
        self.more = false;
        self.images.retain(|(_, preview), _| !*preview);
        self.queue.retain(|(_, preview)| !*preview);
    }
    pub fn close(&mut self) {
        if self.picker != Picker::Closed {
            self.picker = Picker::Closed;
            self.clear_page();
        }
    }
    pub fn reset(&mut self) {
        self.close();
        self.images.clear();
        self.recent.clear();
        self.queue.clear();
        self.unread = 0;
    }
}
impl Party {
    pub(super) fn load_gif(&mut self, id: String, preview: bool, cx: &mut Context<Self>) {
        let key = (id.clone(), preview);
        let m = &mut self.media;
        if !preview {
            m.recent.retain(|v| *v != id);
            m.recent.push_back(id);
            if m.recent.len() > 6
                && let Some(old) = m.recent.pop_front()
            {
                let old = (old, false);
                m.queue.retain(|k| k != &old);
                if let Some(img) = m.images.remove(&old) {
                    cx.drop_image(img, None);
                }
            }
        }
        if !m.images.contains_key(&key) && !m.active.contains(&key) && !m.queue.contains(&key) {
            m.queue.push_back(key);
        }
        self.pump_images(cx);
    }
    fn pump_images(&mut self, cx: &mut Context<Self>) {
        while self.media.active.len() < 3
            && let Some(key) = self.media.queue.pop_front()
        {
            self.media.active.push(key.clone());
            let (id, preview) = key.clone();
            let task = cx
                .background_executor()
                .spawn(async move { gifs::load(&id, preview) });
            cx.spawn(async move |view, cx| {
                let result = task.await;
                let _ = view.update(cx, |v, cx| {
                    let m = &mut v.media;
                    m.active.retain(|k| k != &key);
                    let visible = if preview {
                        m.results.iter().any(|g| g.id == key.0)
                    } else {
                        m.recent.contains(&key.0)
                    };
                    if visible && let Ok(frames) = result {
                        m.images.insert(key, Arc::new(RenderImage::new(frames)));
                    }
                    v.pump_images(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }
    fn search_gifs(&mut self, offset: usize, cx: &mut Context<Self>) {
        let m = &mut self.media;
        m.clear_page();
        m.offset = offset;
        let revision = m.revision;
        if gifs::key().is_none() {
            m.status = "Откройте GIPHY и вставьте ссылку на GIF в чат.".into();
            cx.notify();
            return;
        }
        m.status = "Загрузка…".into();
        let q = m
            .search
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(100)
            .collect::<String>();
        cx.notify();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(330))
                .await;
            if view
                .update(cx, |v, _| v.media.revision != revision)
                .unwrap_or(true)
            {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { gifs::search(&q, offset) })
                .await;
            let _ = view.update(cx, |v, cx| {
                if v.media.revision != revision {
                    return;
                }
                match result {
                    Ok((rows, more)) => {
                        v.media.status = if rows.is_empty() {
                            "Ничего не найдено".into()
                        } else {
                            String::new()
                        };
                        v.media.more = more;
                        v.media.results = rows.clone();
                        for g in rows {
                            v.load_gif(g.id, true, cx);
                        }
                    }
                    Err(e) => v.media.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn edit_media(&mut self, edit: Edit, w: &mut Window, cx: &mut Context<Self>) {
        match edit {
            Edit::Show(p) => {
                let old = self.media.picker;
                self.media.close();
                if old != p {
                    self.media.picker = p;
                }
                if self.media.picker == Picker::Gifs {
                    self.media.search.update(cx, |i, cx| i.focus(w, cx));
                    self.search_gifs(0, cx);
                }
            }
            Edit::Group(i) => self.media.group = i,
            Edit::Insert(s) => self.message.update(cx, |i, cx| {
                i.insert(s, w, cx);
                i.focus(w, cx);
            }),
            Edit::Website => {
                cx.open_url(gifs::website(&self.media.search.read(cx).value()).as_str())
            }
            Edit::Page(offset) => self.search_gifs(offset, cx),
            Edit::Reload(id) => self.load_gif(id, false, cx),
            Edit::Send(g) => {
                self.send(Command::Gif(g));
                self.media.close();
                self.message.update(cx, |i, cx| i.focus(w, cx));
            }
        }
    }
    pub(super) fn chat_picker(&self, cx: &Context<Self>) -> impl IntoElement {
        let m = &self.media;
        let act = Action::Media;
        let emoji = m.picker == Picker::Emoji;
        col()
            .absolute()
            .right_3()
            .bottom(px(94.))
            .w(px(356.))
            .max_h(relative(0.7))
            .p_3()
            .gap_2()
            .rounded_xl()
            .bg(paint(0x1c1f24))
            .border_1()
            .border_color(paint(0x353942))
            .shadow_lg()
            .occlude()
            .child(
                row()
                    .justify_between()
                    .child(title(if emoji { "Смайлы" } else { "GIF" }))
                    .child(self.tool(
                        "close-media",
                        "x",
                        "Закрыть",
                        DIM,
                        act(Edit::Show(Picker::Closed)),
                        cx,
                    )),
            )
            .map(|el| {
                if emoji {
                    let group = emojis::Group::iter().nth(m.group).unwrap();
                    el.child(
                        row().gap_0().justify_between().children(
                            ["🙂", "👋", "🐱", "🍕", "🚀", "🎸", "💡", "❤️", "🏁"]
                                .into_iter()
                                .enumerate()
                                .map(|(i, s)| {
                                    self.button(
                                        format!("group-{i}"),
                                        "",
                                        s,
                                        if i == m.group { GREEN } else { FG },
                                        act(Edit::Group(i)),
                                        cx,
                                    )
                                    .px_0()
                                    .size(px(34.))
                                    .text_size(px(18.))
                                }),
                        ),
                    )
                    .child(
                        div()
                            .id(("emoji", m.group))
                            .flex()
                            .flex_wrap()
                            .overflow_y_scroll()
                            .min_h_0()
                            .h(px(210.))
                            .children(group.emojis().map(|emoji| {
                                let s = emoji.as_str();
                                div()
                                    .id(s)
                                    .size(px(35.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(21.))
                                    .cursor_pointer()
                                    .rounded_md()
                                    .hover(|el| el.bg(paint(CONTROL)))
                                    .child(s)
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.act(Action::Media(Edit::Insert(s)), w, cx)
                                    }))
                            })),
                    )
                } else {
                    el.child(Input::new(&m.search))
                        .when(!m.status.is_empty(), |el| {
                            el.child(label(m.status.clone())).child(self.button(
                                "giphy",
                                "external-link",
                                "Открыть GIPHY",
                                FG,
                                act(Edit::Website),
                                cx,
                            ))
                        })
                        .when(!m.results.is_empty(), |el| {
                            el.child(
                                div()
                                    .id(("giphy-results", m.revision as usize))
                                    .flex()
                                    .flex_wrap()
                                    .overflow_y_scroll()
                                    .min_h_0()
                                    .h(px(192.))
                                    .gap_1()
                                    .children(m.results.iter().enumerate().map(|(i, g)| {
                                        let action = Edit::Send(g.clone());
                                        let key = (g.id.clone(), true);
                                        row()
                                            .id(("thumb", i))
                                            .w(px(104.))
                                            .h(px(94.))
                                            .justify_center()
                                            .rounded_md()
                                            .bg(paint(CONTROL))
                                            .overflow_hidden()
                                            .map(|el| {
                                                if let Some(p) = m.images.get(&key) {
                                                    el.cursor_pointer()
                                                        .child(
                                                            img(p.clone())
                                                                .size_full()
                                                                .object_fit(ObjectFit::Contain),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |v, _, w, cx| {
                                                                v.act(
                                                                    Action::Media(action.clone()),
                                                                    w,
                                                                    cx,
                                                                )
                                                            },
                                                        ))
                                                } else {
                                                    el.child(label(
                                                        if m.queue.contains(&key)
                                                            || m.active.contains(&key)
                                                        {
                                                            "…"
                                                        } else {
                                                            "Недоступно"
                                                        },
                                                    ))
                                                }
                                            })
                                    })),
                            )
                        })
                        .child(
                            row()
                                .justify_between()
                                .when(m.offset > 0, |el| {
                                    el.child(self.tool(
                                        "prev",
                                        "chevron-left",
                                        "Назад",
                                        FG,
                                        act(Edit::Page(m.offset.saturating_sub(12))),
                                        cx,
                                    ))
                                })
                                .child(label("Powered by GIPHY"))
                                .when(m.more, |el| {
                                    el.child(self.tool(
                                        "next",
                                        "chevron-right",
                                        "Далее",
                                        FG,
                                        act(Edit::Page(m.offset + 12)),
                                        cx,
                                    ))
                                }),
                        )
                }
            })
    }
    pub(super) fn chat_view(&self, cx: &Context<Self>) -> Div {
        let act = Action::Media;
        col()
            .flex_none()
            .w(px(284.))
            .h_full()
            .border_l_1()
            .border_color(paint(LINE))
            .p_3()
            .gap_2()
            .child(row().justify_between().child(title("Чат")).child(self.tool(
                "hide-chat",
                "x",
                "Закрыть чат",
                DIM,
                Action::Chat,
                cx,
            )))
            .child(
                col()
                    .id("messages")
                    .track_scroll(&self.history)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_3()
                    .children(
                        self.messages
                            .iter()
                            .enumerate()
                            .map(|(i, (author, body, gif))| {
                                col()
                                    .flex_none()
                                    .gap_1()
                                    .child(label(author.clone()).text_color(paint(GREEN)))
                                    .map(|el| {
                                        let Some(id) = gif else {
                                            return el.child(body.clone());
                                        };
                                        let key = (id.clone(), false);
                                        if let Some(p) = self.media.images.get(&key) {
                                            el.child(
                                                img(p.clone())
                                                    .w_full()
                                                    .h(px(150.))
                                                    .object_fit(ObjectFit::Contain)
                                                    .rounded_md(),
                                            )
                                        } else if self.media.active.contains(&key)
                                            || self.media.queue.contains(&key)
                                        {
                                            el.child(label("Загрузка GIF…"))
                                        } else {
                                            el.child(self.button(
                                                format!("load-{i}"),
                                                "play",
                                                &format!("GIF · {body}"),
                                                FG,
                                                act(Edit::Reload(id.clone())),
                                                cx,
                                            ))
                                        }
                                    })
                            }),
                    ),
            )
            .child(
                row()
                    .gap_1()
                    .child(self.tool(
                        "emoji",
                        "face-slightly-smiling",
                        "Смайлы",
                        if self.media.picker == Picker::Emoji {
                            GREEN
                        } else {
                            FG
                        },
                        act(Edit::Show(Picker::Emoji)),
                        cx,
                    ))
                    .child(
                        self.button(
                            "gifs",
                            "",
                            "GIF",
                            if self.media.picker == Picker::Gifs {
                                GREEN
                            } else {
                                FG
                            },
                            act(Edit::Show(Picker::Gifs)),
                            cx,
                        )
                        .px_2()
                        .h(px(27.))
                        .text_size(px(12.)),
                    ),
            )
            .child(
                row()
                    .gap_1()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.message)))
                    .child(self.tool("send", "send-horizontal", "Отправить", FG, Action::Send, cx)),
            )
    }
}
