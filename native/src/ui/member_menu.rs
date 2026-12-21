use super::*;
use gpui_component::{
    menu::{PopupMenu, PopupMenuItem},
    slider::{Slider, SliderEvent, SliderState},
};

impl Party {
    pub(super) fn member_menu(
        &self,
        id: String,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let view = cx.weak_entity();
        move |mut menu, _, cx| {
            let Some(entity) = view.upgrade() else {
                return menu;
            };
            let v = entity.read(cx);
            let Some(m) = v.members.iter().find(|m| m.id == id) else {
                return menu;
            };
            let mine = id == v.me;
            let focus = v.focused() && v.focused_member().is_some_and(|p| p.id == id);
            let mut rows = vec![];
            for (slot, index) in [("screen", 2), ("music", 1)] {
                let Some(token) = m.streams.get(slot) else {
                    continue;
                };
                let active = v.watching.contains(&format!("{id}:{slot}:{token}"));
                let (text, action) = match (mine, slot) {
                    (true, "screen") => (
                        format!("Остановить показ · {}", v.viewers),
                        Action::Share(None),
                    ),
                    (true, _) => (
                        format!("Завершить пати · {}", v.audience),
                        Action::StopMusic,
                    ),
                    (false, "screen") => (
                        (if active {
                            "Не смотреть"
                        } else {
                            "Смотреть"
                        })
                        .into(),
                        Action::Watch(id.clone(), token.clone()),
                    ),
                    (false, _) => (
                        (if active {
                            "Не слушать"
                        } else {
                            "Слушать"
                        })
                        .into(),
                        Action::Listen(id.clone(), token.clone()),
                    ),
                };
                let audio = active && (index == 1 || m.live("system"));
                rows.push((text, action, audio.then_some(index)));
            }
            menu = menu.min_w(px(216.)).label(m.name.clone());
            let item = |title: String, action: Action| {
                let view = view.clone();
                let id = id.clone();
                let generation = v.generation;
                PopupMenuItem::new(title).on_click(move |_, w, cx| {
                    let _ = view.update(cx, |v, cx| {
                        if v.generation == generation && v.members.iter().any(|m| m.id == id) {
                            v.act(action.clone(), w, cx)
                        }
                    });
                })
            };
            let focus_item = item(
                if focus {
                    "Вернуть сетку"
                } else {
                    "В фокус"
                }
                .into(),
                Action::Focus((!focus).then(|| id.clone())),
            );
            let entries: Vec<_> = rows
                .into_iter()
                .map(|(title, action, gain)| (item(title, action), gain))
                .collect();
            let generation = v.generation;
            let levels: [u8; 3] =
                std::array::from_fn(|i| v.levels.get(&(id.clone(), i)).copied().unwrap_or(100));
            let mut volume = |index: usize| {
                let key = id.clone();
                let view = view.clone();
                let slider = cx.new(|_| {
                    SliderState::new()
                        .min(0.)
                        .max(100.)
                        .step(1.)
                        .default_value(levels[index] as f32)
                });
                cx.subscribe(&slider, move |_, _, event: &SliderEvent, cx| {
                    let (SliderEvent::Change(n) | SliderEvent::Release(n)) = event;
                    let level = n.end().round() as u8;
                    let _ = view.update(cx, |v, _| {
                        if v.generation == generation {
                            v.levels.insert((key.clone(), index), level);
                            v.send(Command::Gain(key.clone(), index, level));
                        }
                    });
                })
                .detach();
                let title = ["Голос", "Пати", "Звук показа"][index];
                PopupMenuItem::element(move |_, _| {
                    row()
                        .w_full()
                        .gap_2()
                        .child(label(title).text_size(px(12.)))
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&slider)
                                    .accessibility_label(title)
                                    .bg(paint(GREEN))
                                    .text_color(paint(GREEN)),
                            ),
                        )
                })
                .accessibility_label(title)
            };
            for (action, index) in entries {
                menu = menu.item(action);
                if let Some(i) = index {
                    menu = menu.item(volume(i));
                }
            }
            if !mine {
                menu = menu.separator().item(volume(0));
            }
            menu.separator().item(focus_item)
        }
    }
}
