#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
mod ui;
use gpui::TaskExt;

use gpui::{
    App, AppContext, AssetSource, Bounds, SharedString, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use std::borrow::Cow;
struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path == "mascot.svg" {
            let original = include_str!("../../public/icon.svg");
            let path = original
                .lines()
                .find(|line| line.contains("fill-rule"))
                .unwrap();
            return Ok(Some(Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">{path}</svg>"#).into_bytes())));
        }
        gpui_kit_assets::AllAssets.load(path)
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_kit_assets::AllAssets.list(path)
    }
}
fn load_fonts(cx: &App) {
    let font: &'static [u8] = include_bytes!("../assets/Inter.ttf");
    if let Err(error) = cx.text_system().add_fonts(vec![Cow::Borrowed(font)]) {
        eprintln!("Inter unavailable: {error}");
    }
}
fn main() {
    #[cfg(feature = "preview")]
    if let Some(dir) = std::env::var_os("ZPARTY_PREVIEW_DIR") {
        preview(std::path::Path::new(&dir)).expect("GPUI offscreen preview");
        return;
    }

    gpui_platform::application()
        .with_assets(Assets)
        .run(|cx: &mut App| {
            load_fonts(cx);
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("ZParty".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(880.), px(590.))),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| ui::Party::new(window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(feature = "preview")]
fn preview(dir: &std::path::Path) -> anyhow::Result<()> {
    use gpui::HeadlessAppContext;
    let platform = gpui_platform::current_platform(true);
    let mut test = HeadlessAppContext::with_platform(
        platform.text_system(),
        std::sync::Arc::new(Assets),
        gpui_platform::current_headless_renderer,
    );
    test.update(|cx| {
        load_fonts(cx);
        gpui_component::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
    });
    std::fs::create_dir_all(dir)?;
    for (name, width, height) in [
        ("member-menu", 1180., 760.),
        ("tile-menu", 1180., 760.),
        ("home", 1180., 760.),
        ("registration", 1180., 760.),
        ("alone", 1180., 760.),
        ("narrow", 880., 590.),
        ("settings", 1180., 760.),
        ("call", 1180., 760.),
        ("emoji", 880., 590.),
        ("invite", 1180., 760.),
        ("screen", 880., 590.),
        ("screen-wide", 1180., 760.),
        ("light", 1180., 760.),
        ("grid", 1180., 760.),
        ("film", 1180., 760.),
        ("stage", 1600., 720.),
        ("duo", 1180., 760.),
        ("many", 880., 590.),
    ] {
        let contextual = matches!(name, "member-menu" | "tile-menu");
        if std::env::var_os("ZPARTY_MENU_PREVIEW").is_some() && !contextual {
            continue;
        }
        let win = test.open_window(size(px(width), px(height)), |w, cx| {
            let view =
                cx.new(|cx| ui::Party::preview(if contextual { "call" } else { name }, w, cx));
            cx.new(|cx| Root::new(view, w, cx))
        })?;
        test.run_until_parked();
        test.update_window(win.into(), |_, w, cx| {
            w.draw(cx).clear(cx);
        })?;
        if contextual {
            use gpui::{InputEvent, MouseButton, MouseDownEvent, MouseUpEvent, point};
            let (button, position) = if name == "member-menu" {
                (MouseButton::Left, point(px(100.), px(206.)))
            } else {
                (MouseButton::Right, point(px(580.), px(485.)))
            };
            test.update_window(win.into(), |_, w, cx| {
                w.simulate_mouse_move(position, cx);
                w.dispatch_event(
                    MouseDownEvent {
                        button,
                        position,
                        click_count: 1,
                        first_mouse: false,
                        modifiers: Default::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
                w.dispatch_event(
                    MouseUpEvent {
                        button,
                        position,
                        click_count: 1,
                        modifiers: Default::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
            })?;
            test.run_until_parked();
            test.advance_clock(std::time::Duration::from_millis(220));
            test.run_until_parked();
            test.update_window(win.into(), |_, w, cx| {
                w.draw(cx).clear(cx);
            })?;
        }
        test.capture_screenshot(win.into())?
            .save(dir.join(format!("{name}.png")))?;
    }
    Ok(())
}
