use super::*;
use std::{collections::HashMap, sync::Arc};
use zeroize::Zeroizing;
use zparty_native::identity::{self, Identity, PALETTE, Profile};
type Picture = Arc<RenderImage>;
#[derive(Clone)]
pub(super) enum Edit {
    Mode(bool),
    Save,
    Logout,
    Pick,
    Remove,
    Color(&'static str),
}
pub(super) struct Account {
    pub user: Option<Identity>,
    pub register: bool,
    name: Field,
    login: Field,
    current: Field,
    next: Field,
    draft: Profile,
    busy: bool,
    revision: u64,
    pictures: HashMap<String, Picture>,
}
fn picture(data: &str) -> Option<Picture> {
    identity::avatar(data).map(|p| Arc::new(RenderImage::new(vec![image::Frame::new(p)])))
}
fn swatch(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x566c87)
}
impl Account {
    pub fn new(w: &mut Window, cx: &mut Context<Party>) -> Self {
        let name = field("Отображаемое имя", "", false, w, cx);
        let login = field("Логин", "", false, w, cx);
        let current = field("Пароль", "", true, w, cx);
        let next = field("Новый пароль", "", true, w, cx);
        for f in [&login, &current, &next, &name] {
            cx.subscribe_in(f, w, |this, _, ev: &InputEvent, w, cx| {
                if this.panel == Panel::Account
                    && matches!(ev, InputEvent::PressEnter { shift: false, .. })
                {
                    this.act(Action::Submit, w, cx);
                }
            })
            .detach();
        }
        Self {
            user: None,
            register: false,
            name,
            login,
            current,
            next,
            draft: Profile::guest("Гость"),
            busy: false,
            revision: 0,
            pictures: Default::default(),
        }
    }
    pub fn cancel(&mut self, w: &mut Window, cx: &mut Context<Party>) {
        self.revision += 1;
        self.busy = false;
        for f in [&self.current, &self.next] {
            f.update(cx, |v, cx| v.set_value("", w, cx));
        }
    }
    pub fn start(&mut self, name: &str, w: &mut Window, cx: &mut Context<Party>) {
        self.cancel(w, cx);
        self.register = false;
        self.draft = self
            .user
            .as_ref()
            .map(|u| u.profile.clone())
            .unwrap_or_else(|| Profile::guest(name));
        self.name
            .update(cx, |v, cx| v.set_value(self.draft.name.clone(), w, cx));
    }
    pub fn cache(&mut self, members: &[Member]) {
        self.pictures.retain(|d, _| {
            members.iter().any(|m| m.avatar == *d)
                || self.draft.avatar == *d
                || self.user.as_ref().is_some_and(|u| u.profile.avatar == *d)
        });
        for data in members
            .iter()
            .map(|m| &m.avatar)
            .chain(self.user.iter().map(|u| &u.profile.avatar))
        {
            if !data.is_empty()
                && !self.pictures.contains_key(data)
                && let Some(p) = picture(data)
            {
                self.pictures.insert(data.clone(), p);
            }
        }
    }
    fn face(&self, name: &str, size: f32, mine: bool, data: &str, color: &str) -> Div {
        if let Some(p) = self.pictures.get(data) {
            return div()
                .flex_none()
                .size(px(size))
                .rounded_full()
                .overflow_hidden()
                .child(img(p.clone()).size_full());
        }
        avatar(name, size, mine).when(!color.is_empty(), |el| el.bg(rgb(swatch(color))))
    }
    pub fn person(&self, m: &Member, size: f32, mine: bool) -> Div {
        self.face(&m.name, size, mine, &m.avatar, &m.color)
    }
    pub fn me(&self, name: &str, size: f32) -> Div {
        if let Some(u) = &self.user {
            self.face(name, size, true, &u.profile.avatar, &u.profile.color)
        } else {
            avatar(name, size, true)
        }
    }
}
impl Party {
    fn use_identity(&mut self, user: Option<Identity>, w: &mut Window, cx: &mut Context<Self>) {
        let name = user
            .as_ref()
            .map(|u| u.profile.name.clone())
            .unwrap_or_else(|| "Гость".to_string());
        self.account.cancel(w, cx);
        self.account.user = user;
        self.account.draft = Profile::guest(&name);
        self.account.cache(&self.members);
        self.name
            .update(cx, |v, cx| v.set_value(name.clone(), w, cx));
        self.prefs.name = name.clone();
        self.save();
        self.panel = Panel::Home;
        if !self.code.is_empty() {
            self.send(Command::Profile(self.account.user.clone(), name));
        }
        cx.notify();
    }
    pub(super) fn edit_account(&mut self, edit: Edit, w: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.account;
        if a.busy || self.panel != Panel::Account {
            return;
        }
        match edit {
            Edit::Mode(reg) => {
                a.cancel(w, cx);
                a.register = reg;
            }
            Edit::Logout => self.use_identity(None, w, cx),
            Edit::Color(c) => a.draft.color = c.into(),
            Edit::Remove => {
                a.draft.avatar.clear();
                a.cache(&self.members);
            }
            Edit::Pick => {
                let pick = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Выбрать аватар".into()),
                });
                let rev = a.revision;
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(files))) = pick.await else {
                        return;
                    };
                    let Some(file) = files.into_iter().next() else {
                        return;
                    };
                    let result = cx
                        .background_executor()
                        .spawn(async move { identity::thumbnail(&file) })
                        .await;
                    let _ = this.update(cx, |v, cx| {
                        if v.account.revision != rev || v.panel != Panel::Account {
                            return;
                        }
                        match result {
                            Ok(data) => {
                                v.account.draft.avatar = data.clone();
                                v.account.cache(&v.members);
                                if let Some(p) = picture(&data) {
                                    v.account.pictures.insert(data, p);
                                }
                            }
                            Err(e) => v.notice = e.to_string(),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Edit::Save => {
                let Some(folder) = path().map(|p| p.with_file_name("profiles")) else {
                    self.notice = "Папка профилей недоступна".into();
                    return;
                };
                let login = a.login.read(cx).value().trim().to_lowercase();
                let current = Zeroizing::new(a.current.read(cx).value().to_string());
                let next = Zeroizing::new(a.next.read(cx).value().to_string());
                let mut profile = a.draft.clone();
                profile.name = a.name.read(cx).value().trim().to_string();
                let user = a.user.clone();
                let register = a.register;
                a.busy = true;
                let rev = a.revision;
                let task = cx.background_executor().spawn(async move {
                    match user {
                        Some(user) => user.revise(&folder, profile, &current, &next),
                        None if register => Identity::register(&folder, login, &current, profile),
                        None => Identity::unlock(&folder, login, &current),
                    }
                });
                cx.spawn_in(w, async move |view, cx| {
                    let result = task.await;
                    let _ = view.update_in(cx, |v, w, cx| {
                        if v.account.revision != rev || v.panel != Panel::Account {
                            return;
                        }
                        v.account.busy = false;
                        match result {
                            Ok(user) => v.use_identity(Some(user), w, cx),
                            Err(e) => v.notice = e.to_string(),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
    pub(super) fn account_view(&self, cx: &Context<Self>) -> Div {
        let a = &self.account;
        let editing = a.user.is_some();
        let action = Action::Account;
        col().gap_3()
            .map(|el|if let Some(u)=&a.user{el.child(row().justify_between().child(title(format!("@{}",u.login))).child(self.button("logout","log-out","Выйти",RED,action(Edit::Logout),cx)))}else{
                el.child(row().children([(false,"Вход"),(true,"Регистрация")].map(|(r,t)|self.button(t,"",t,if r==a.register{GREEN}else{FG},action(Edit::Mode(r)),cx).flex_1())))
                  .child("Логин").child(Input::new(&a.login))
            })
            .when(editing||a.register,|el|el
                .child(row().child(a.face(&a.name.read(cx).value(),48.,true,&a.draft.avatar,&a.draft.color))
                   .child(self.button("photo","image","Выбрать фото",FG,action(Edit::Pick),cx))
                   .when(!a.draft.avatar.is_empty(),|el|el.child(self.button("remove-photo","trash","Убрать",RED,action(Edit::Remove),cx))))
                .child(row().justify_between().children(PALETTE.map(|c|row().id(c).size(px(23.)).cursor_pointer().rounded_full().bg(rgb(swatch(c))).justify_center().when(c==a.draft.color,|el|el.child(icon("check",15.,0xffffff))).on_click(cx.listener(move|v,_,w,cx|v.act(Action::Account(Edit::Color(c)),w,cx))))))
                .child("Имя в комнате").child(Input::new(&a.name)))
            .child(if editing{"Текущий пароль для смены пароля"}else if a.register{"Пароль · от 10 символов"}else{"Пароль"}).child(Input::new(&a.current))
            .when(editing,|el|el.child(Input::new(&a.next)))
            .child(label("Профиль хранится на этом устройстве. Синхронизации с другими устройствами пока нет."))
            .child(self.button("auth","",if a.busy{"Подождите…"}else if editing{"Сохранить"}else if a.register{"Зарегистрироваться"}else{"Войти"},BG,Action::Submit,cx))
    }
}
