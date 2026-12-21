use js_sys::Function;
use wasm_bindgen::prelude::*;
use web_sys::{Element, Event, HtmlButtonElement, HtmlElement, HtmlInputElement};

fn child(parent: &Element, tag: &str, text: &str) -> Result<Element, JsValue> {
    let doc = parent.owner_document().ok_or("Missing document")?;
    let node = doc.create_element(tag)?;
    if !text.is_empty() {
        node.set_text_content(Some(text));
    }
    parent.append_child(&node)?;
    Ok(node)
}
fn input(
    root: &Element,
    label: &str,
    hint: &str,
    limit: i32,
    initial: &str,
) -> Result<HtmlInputElement, JsValue> {
    let label = child(root, "label", label)?;
    let field: HtmlInputElement = child(&label, "input", "")?.unchecked_into();
    field.set_max_length(limit);
    field.set_autocomplete("off");
    field.set_placeholder(hint);
    field.set_value(initial);
    Ok(field)
}

#[wasm_bindgen]
pub fn invite_code(raw: &str) -> Option<String> {
    let code: String = raw
        .rsplit('#')
        .next()?
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == 16
        && code
            .bytes()
            .all(|c| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&c)))
    .then_some(code)
}

#[wasm_bindgen]
pub struct RoomForm {
    root: HtmlElement,
    input: Closure<dyn FnMut(Event)>,
    submit: Closure<dyn FnMut(Event)>,
}
#[wasm_bindgen]
impl RoomForm {
    #[wasm_bindgen(constructor)]
    pub fn new(
        root: HtmlElement,
        create: bool,
        initial: &str,
        guest: Option<String>,
        accept: Function,
    ) -> Result<RoomForm, JsValue> {
        root.set_text_content(None);
        let field = if create {
            input(&root, "Название канала", "Новая комната", 48, "")?
        } else {
            let field = input(
                &root,
                "Код приглашения",
                "Вставьте код или ссылку",
                160,
                initial,
            )?;
            field.set_attribute("autofocus", "")?;
            field
        };
        let password = input(&root, "Пароль комнаты", "Необязательно", 128, "")?;
        password.set_type("password");
        let name = guest
            .map(|name| input(&root, "Ваше имя", "Гость", 24, &name))
            .transpose()?;
        child(&root, "small", "Микрофон и камера при входе выключены.")?;
        let button: HtmlButtonElement = child(
            &root,
            "button",
            if create {
                "Создать"
            } else {
                "Войти"
            },
        )?
        .unchecked_into();
        button.set_class_name("primary");
        let validate = {
            let field = field.clone();
            move || {
                let value = field.value();
                button.set_disabled(if create {
                    value.trim().is_empty()
                } else {
                    invite_code(&value).is_none()
                })
            }
        };
        validate();
        let input = Closure::new(move |_: Event| validate());
        let submit = Closure::new(move |e: Event| {
            e.prevent_default();
            let key = if create {
                field.value().trim().to_owned()
            } else {
                let Some(code) = invite_code(&field.value()) else {
                    return;
                };
                code
            };
            if key.is_empty() {
                return;
            }
            let nick = name
                .as_ref()
                .map(HtmlInputElement::value)
                .unwrap_or_default();
            let _ = accept.call3(
                &JsValue::UNDEFINED,
                &key.into(),
                &nick.into(),
                &password.value().into(),
            );
        });
        root.add_event_listener_with_callback("input", input.as_ref().unchecked_ref())?;
        root.add_event_listener_with_callback("submit", submit.as_ref().unchecked_ref())?;
        Ok(Self {
            root,
            input,
            submit,
        })
    }
}
impl Drop for RoomForm {
    fn drop(&mut self) {
        let _ = self
            .root
            .remove_event_listener_with_callback("input", self.input.as_ref().unchecked_ref());
        let _ = self
            .root
            .remove_event_listener_with_callback("submit", self.submit.as_ref().unchecked_ref());
        self.root.set_text_content(None);
    }
}

#[wasm_bindgen]
pub struct QualityPicker {
    root: HtmlElement,
    click: Closure<dyn FnMut(Event)>,
    controls: Vec<(Element, u32, bool)>,
    original: HtmlElement,
}
#[wasm_bindgen]
impl QualityPicker {
    #[wasm_bindgen(constructor)]
    pub fn new(root: HtmlElement, select: Function) -> Result<QualityPicker, JsValue> {
        root.set_text_content(None);
        let mut controls = Vec::new();
        let mut original = None;
        for (is_size, legend, values) in [
            (true, "Разрешение", &[480, 720, 1080, 1440, 2160, 0][..]),
            (false, "Частота кадров", &[30, 60][..]),
        ] {
            let field = child(&root, "fieldset", "")?;
            child(&field, "legend", legend)?;
            let group = child(&field, "div", "")?;
            group.set_class_name(if is_size {
                "segmented sizes"
            } else {
                "segmented"
            });
            for &n in values {
                let text = if !is_size {
                    format!("{n} FPS")
                } else if n == 0 {
                    "Оригинал".into()
                } else {
                    format!("{n}p")
                };
                let button = child(&group, "button", &text)?;
                button.set_attribute("type", "button")?;
                button.set_attribute(
                    if is_size {
                        "data-resolution"
                    } else {
                        "data-fps"
                    },
                    &n.to_string(),
                )?;
                controls.push((button, n, is_size));
            }
            if is_size {
                original = Some(
                    child(
                        &root,
                        "small",
                        "Размер исходного окна или экрана, включая широкоформатные дисплеи.",
                    )?
                    .unchecked_into(),
                );
            }
        }
        let click = Closure::new(move |event: Event| {
            let Some(el) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            for key in ["resolution", "fps"] {
                if let Some(n) = el
                    .get_attribute(&format!("data-{key}"))
                    .and_then(|x| x.parse::<u32>().ok())
                {
                    let _ = select.call2(&JsValue::UNDEFINED, &key.into(), &n.into());
                }
            }
        });
        root.add_event_listener_with_callback("click", click.as_ref().unchecked_ref())?;
        Ok(Self {
            root,
            controls,
            original: original.unwrap(),
            click,
        })
    }
    pub fn update(&self, resolution: u32, fps: u32) -> Result<(), JsValue> {
        for (button, n, size) in &self.controls {
            let value = if *size { resolution } else { fps };
            button.set_attribute("aria-pressed", if value == *n { "true" } else { "false" })?;
        }
        self.original.set_hidden(resolution != 0);
        Ok(())
    }
}
impl Drop for QualityPicker {
    fn drop(&mut self) {
        let _ = self
            .root
            .remove_event_listener_with_callback("click", self.click.as_ref().unchecked_ref());
        self.root.set_text_content(None);
    }
}

#[wasm_bindgen]
pub fn fit_gallery(root: &HtmlElement, count: u32) -> Result<(), JsValue> {
    if count == 0 {
        return Ok(());
    }
    let w = f64::from(root.client_width());
    let h = f64::from(root.client_height());
    let n = f64::from(count);
    let mut cols = (n * w / (h.max(1.) * 1.44))
        .sqrt()
        .round()
        .min(n)
        .min((w / 148.).floor())
        .max(1.);
    if count == 3 && w < 2.5 * h {
        cols = 2.;
    }
    let rows = (n / cols).ceil();
    let width = (w - 8. * (cols - 1.)) / cols - 0.1;
    let height = ((h - 8. * (rows - 1.)) / rows - 0.1).max(if w < 500. { 88. } else { 110. });
    for (prop, value) in [
        ("--tile-width", width),
        ("--tile-height", height),
        ("--frame", w),
    ] {
        root.style().set_property(prop, &format!("{value}px"))?;
    }
    Ok(())
}
#[test]
fn accepts_full_invites_and_compact_codes() {
    let expected = Some("ABCD2345EFGH6789".to_string());
    assert_eq!(
        invite_code("https://example.test/#abcd-2345-EFGH-6789"),
        expected
    );
    assert_eq!(invite_code("ABCD 2345 EFGH 6789"), expected);
    assert!(invite_code("invalid").is_none());
}
