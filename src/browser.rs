use crate::{
    data::{self, List},
    dialogs,
    profile::Profile,
    vault,
};
use glib::clone;
use gtk::{
    prelude::*,
    ApplicationWindow, Button, Entry, Label, Notebook,
    Orientation::{Horizontal, Vertical},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};
use webkit2gtk::{
    PolicyDecisionExt, PrintOperationExt, ResponsePolicyDecisionExt, WebInspectorExt, WebView,
    WebViewExt,
};

pub struct Browser {
    pub window: ApplicationWindow,
    pub profile: Rc<Profile>,
    tabs: Notebook,
    address: Entry,
    back: Button,
    forward: Button,
    reload: Button,
    star: Button,
    pub notice: Label,
    closed: RefCell<Vec<String>>,
    fullscreen: Cell<bool>,
}
fn icon(name: &str, tip: &str, action: &str) -> Button {
    let b = Button::from_icon_name(Some(name), gtk::IconSize::Menu);
    b.set_tooltip_text(Some(tip));
    if !action.is_empty() {
        b.set_action_name(Some(action));
    }
    b
}
fn set_icon(button: &Button, name: &str) {
    button.set_image(Some(&gtk::Image::from_icon_name(
        Some(name),
        gtk::IconSize::Menu,
    )));
}
fn view(page: &gtk::Widget) -> Option<WebView> {
    page.downcast_ref::<gtk::Box>()?
        .children()
        .first()?
        .clone()
        .downcast()
        .ok()
}
fn title(web: &WebView) -> String {
    web.title()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| web.uri())
        .unwrap_or_else(|| "New tab".into())
        .to_string()
}

impl Browser {
    pub fn open(
        app: &gtk::Application,
        profile: Rc<Profile>,
        urls: Vec<String>,
        timing: Option<Instant>,
    ) {
        let window = ApplicationWindow::new(app);
        window.set_default_size(1120, 760);
        let layout = gtk::Box::new(Vertical, 0);
        let bar = gtk::Box::new(Horizontal, 4);
        bar.set_widget_name("bar");
        let back = icon("go-previous-symbolic", "Back  ·  Alt+Left", "win.back");
        let forward = icon("go-next-symbolic", "Forward  ·  Alt+Right", "win.forward");
        let reload = icon(
            "view-refresh-symbolic",
            "Reload or stop  ·  Ctrl+R",
            "win.reload",
        );
        let address = Entry::new();
        address.set_placeholder_text(Some("Search or enter an address"));
        address.set_input_purpose(gtk::InputPurpose::Url);
        let star = icon(
            "non-starred-symbolic",
            "Bookmark this page  ·  Ctrl+D",
            "win.star",
        );
        let account = Button::with_label(if profile.private() {
            "Private"
        } else {
            &profile.name
        });
        account.set_widget_name("profile");
        if profile.private() {
            account.style_context().add_class("private");
        }
        account.set_action_name(Some("win.profiles"));
        account.set_tooltip_text(Some("Profiles"));
        let menu = gtk::MenuButton::new();
        menu.set_image(Some(&gtk::Image::from_icon_name(
            Some("open-menu-symbolic"),
            gtk::IconSize::Menu,
        )));
        menu.set_tooltip_text(Some("Bomby menu"));
        for b in [&back, &forward, &reload] {
            bar.add(b);
        }
        bar.pack_start(&address, true, true, 4);
        bar.add(&star);
        bar.add(&account);
        bar.add(&menu);
        let tabs = Notebook::new();
        tabs.set_widget_name("tabs");
        tabs.set_scrollable(true);
        let plus = icon("list-add-symbolic", "New tab  ·  Ctrl+T", "win.new");
        tabs.set_action_widget(&plus, gtk::PackType::End);
        plus.show();
        let notice = Label::new(None);
        notice.set_widget_name("notice");
        notice.set_no_show_all(true);
        notice.set_ellipsize(gtk::pango::EllipsizeMode::End);
        layout.pack_start(&bar, false, false, 0);
        layout.pack_start(&notice, false, false, 0);
        layout.pack_start(&tabs, true, true, 0);
        window.add(&layout);
        let b = Rc::new(Self {
            window,
            profile,
            tabs,
            address,
            back,
            forward,
            reload,
            star,
            notice,
            closed: Default::default(),
            fullscreen: Cell::new(false),
        });
        let hold = RefCell::new(Some(b.clone()));
        b.window.connect_destroy(move |_| {
            hold.borrow_mut().take();
        });
        b.actions(app, &menu);
        b.address
            .connect_activate(clone!(@weak b => move|entry| b.navigate(&entry.text())));
        b.tabs
            .connect_switch_page(clone!(@weak b => move|_,page,_| b.update(view(page).as_ref())));
        if let Some(start) = timing {
            let first = Cell::new(true);
            b.window.connect_draw(move |_, _| {
                if first.replace(false) {
                    eprintln!(
                        "Bomby first draw: {:.1} ms",
                        start.elapsed().as_secs_f64() * 1000.
                    );
                }
                glib::Propagation::Proceed
            });
        }
        if urls.is_empty() {
            b.new_tab(None);
        } else {
            for url in urls {
                b.new_tab(Some(&url));
            }
        }
        b.window.show_all();
        if b.current().is_none() {
            b.address.grab_focus();
        }
        if b.profile.db.flag("preload", false) {
            glib::idle_add_local_once(clone!(@weak b => move ||{b.profile.engine();}));
        }
    }
    pub fn notify(&self, text: &str) {
        self.notice.set_text(text);
        self.notice.show();
        let notice = self.notice.clone();
        let msg = text.to_string();
        glib::timeout_add_seconds_local_once(5, move || {
            if notice.text() == msg {
                notice.hide()
            }
        });
    }
    fn actions(self: &Rc<Self>, app: &gtk::Application, menu: &gtk::MenuButton) {
        let model = gio::Menu::new();
        let mut section = gio::Menu::new();
        for (name, label, key) in [
            ("new", "New tab", "<Control>t"),
            ("window", "New window", "<Control>n"),
            ("private", "New private window", "<Control><Shift>n"),
            ("restore", "Reopen closed tab", "<Control><Shift>t"),
            ("separator", "", ""),
            ("bookmarks", "Bookmarks", "<Control><Shift>o"),
            ("history", "History", "<Control>h"),
            ("import", "Import browser data…", ""),
            ("google", "Sign in on Google…", ""),
            ("vault", "Password manager…", ""),
            ("contact", "Contact autofill…", ""),
            ("extensions", "Extensions…", ""),
            ("separator", "", ""),
            ("find", "Find in page…", "<Control>f"),
            ("print", "Print…", "<Control>p"),
            ("zoom-in", "Zoom in", "<Control>plus"),
            ("zoom-out", "Zoom out", "<Control>minus"),
            ("zoom-reset", "Actual size", "<Control>0"),
            ("mute", "Toggle tab audio", "<Control>m"),
            ("fullscreen", "Full screen", "F11"),
            ("inspect", "Developer tools", "F12"),
            ("separator", "", ""),
            ("settings", "Settings…", "<Control>comma"),
            ("close", "Close tab", "<Control>w"),
            ("close-window", "Close window", "<Control><Shift>w"),
            ("focus", "", "<Control>l"),
            ("star", "", "<Control>d"),
            ("back", "", "<Alt>Left"),
            ("forward", "", "<Alt>Right"),
            ("reload", "", "<Control>r"),
            ("refresh", "", "F5"),
            ("force", "", "<Control><Shift>r"),
            ("stop", "", "Escape"),
            ("profiles", "", ""),
            ("next", "", "<Control>Tab"),
            ("prev", "", "<Control><Shift>Tab"),
            ("plus", "", "<Control>equal"),
        ] {
            if name == "separator" {
                model.append_section(None, &section);
                section = gio::Menu::new();
                continue;
            }
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(clone!(@weak self as b => move|_,_| b.act(name)));
            self.window.add_action(&action);
            let id = format!("win.{name}");
            if !key.is_empty() {
                app.set_accels_for_action(&id, &[key]);
            }
            if !label.is_empty() {
                section.append(Some(label), Some(&id));
            }
        }
        model.append_section(None, &section);
        menu.set_menu_model(Some(&model));
    }
    fn act(self: &Rc<Self>, name: &str) {
        let app = self.window.application().unwrap();
        match name {
            "new" => self.new_tab(None),
            "window" => Self::open(&app, self.profile.clone(), vec![], None),
            "private" => Self::open(&app, Profile::open("Private", true).unwrap(), vec![], None),
            "close-window" => self.window.close(),
            "close" => {
                if let Some(page) = self.tabs.nth_page(self.tabs.current_page()) {
                    self.close(&page)
                }
            }
            "next" | "prev" => {
                let n = self.tabs.n_pages();
                if n > 0 {
                    let i = self.tabs.current_page().unwrap_or(0);
                    self.tabs
                        .set_current_page(Some((i + if name == "next" { 1 } else { n - 1 }) % n));
                }
            }
            "restore" => {
                if let Some(url) = self.closed.borrow_mut().pop() {
                    self.new_tab(Some(&url))
                }
            }
            "focus" => {
                self.address.grab_focus();
                self.address.select_region(0, -1)
            }
            "fullscreen" => {
                if self.fullscreen.replace(!self.fullscreen.get()) {
                    self.window.unfullscreen()
                } else {
                    self.window.fullscreen()
                }
            }
            "profiles" => dialogs::profiles(self),
            "bookmarks" => dialogs::library(self, List::Bookmarks),
            "history" => dialogs::library(self, List::History),
            "settings" => dialogs::settings(self),
            "import" => dialogs::import(self),
            "extensions" => dialogs::extensions(self),
            "vault" => vault::open(self, false),
            "contact" => vault::open(self, true),
            "google" => self.new_tab(Some("https://accounts.google.com/")),
            _ => {
                if let Some(web) = self.current() {
                    match name {
                        "back" => web.go_back(),
                        "forward" => web.go_forward(),
                        "reload" | "refresh" => {
                            if web.is_loading() {
                                web.stop_loading()
                            } else {
                                web.reload()
                            }
                        }
                        "stop" => {
                            web.stop_loading();
                            self.update(Some(&web));
                            web.grab_focus();
                        }
                        "force" => web.reload_bypass_cache(),
                        "zoom-in" | "plus" => web.set_zoom_level((web.zoom_level() + 0.1).min(5.)),
                        "zoom-out" => web.set_zoom_level((web.zoom_level() - 0.1).max(0.3)),
                        "zoom-reset" => web.set_zoom_level(1.0),
                        "mute" => web.set_is_muted(!web.is_muted()),
                        "print" => {
                            webkit2gtk::PrintOperation::new(&web).run_dialog(Some(&self.window));
                        }
                        "inspect" => {
                            if let Some(inspector) = web.inspector() {
                                inspector.show()
                            }
                        }
                        "star" => {
                            if let Some(uri) = web.uri() {
                                let db = &self.profile.db;
                                let result = if db.contains(List::Bookmarks, &uri) {
                                    db.remove(List::Bookmarks, Some(&uri))
                                } else {
                                    db.save(List::Bookmarks, &uri, &title(&web))
                                };
                                if let Err(e) = result {
                                    self.notify(&e.to_string())
                                }
                                self.update(Some(&web));
                            }
                        }
                        "find" => {
                            if let Some(controller) = web.find_controller() {
                                dialogs::find(self, controller)
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    pub fn current(&self) -> Option<WebView> {
        view(&self.tabs.nth_page(self.tabs.current_page())?)
    }
    pub fn refresh(&self) {
        self.update(self.current().as_ref());
    }
    fn update(&self, web: Option<&WebView>) {
        let uri = web.and_then(|w| w.uri()).unwrap_or_default();
        let title = web.map(title).unwrap_or_else(|| "New tab".into());
        self.window.set_title(&format!(
            "{} — Bomby{}",
            title,
            if self.profile.private() {
                " Private"
            } else {
                ""
            }
        ));
        self.address.set_text(&uri);
        self.address.set_icon_from_icon_name(
            gtk::EntryIconPosition::Primary,
            Some(
                if web.is_some_and(|w| w.tls_info().is_some_and(|(_, flags)| flags.is_empty()))
                    && uri.starts_with("https://")
                {
                    "channel-secure-symbolic"
                } else if uri.is_empty() {
                    "edit-find-symbolic"
                } else {
                    "dialog-warning-symbolic"
                },
            ),
        );
        self.back
            .set_sensitive(web.is_some_and(|w| w.can_go_back()));
        self.forward
            .set_sensitive(web.is_some_and(|w| w.can_go_forward()));
        self.star.set_sensitive(data::web_url(&uri).is_some());
        set_icon(
            &self.star,
            if self.profile.db.contains(List::Bookmarks, &uri) {
                "starred-symbolic"
            } else {
                "non-starred-symbolic"
            },
        );
        self.reload.set_sensitive(web.is_some());
        self.progress(web);
    }
    fn progress(&self, web: Option<&WebView>) {
        let loading = web.filter(|w| w.is_loading());
        self.address.set_progress_fraction(
            loading
                .map(|w| w.estimated_load_progress())
                .unwrap_or_default(),
        );
        set_icon(
            &self.reload,
            if loading.is_some() {
                "process-stop-symbolic"
            } else {
                "view-refresh-symbolic"
            },
        );
    }
    fn close(&self, page: &gtk::Widget) {
        if let Some(i) = self.tabs.page_num(page) {
            if let Some(url) = view(page)
                .and_then(|v| v.uri())
                .and_then(|s| data::web_url(&s))
            {
                let mut closed = self.closed.borrow_mut();
                if closed.len() >= 25 {
                    closed.remove(0);
                }
                closed.push(url.into());
            }
            self.tabs.remove_page(Some(i));
            if self.tabs.n_pages() == 0 {
                self.window.close();
            }
        }
    }
    fn page(self: &Rc<Self>) -> gtk::Box {
        let page = gtk::Box::new(Vertical, 0);
        let tag = gtk::Box::new(Horizontal, 8);
        let label = Label::new(Some("New tab"));
        label.set_width_chars(17);
        label.set_xalign(0.);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let close = icon("window-close-symbolic", "Close tab", "");
        close.connect_clicked(
            clone!(@weak self as b,@weak page => move |_|b.close(page.upcast_ref())),
        );
        tag.add(&label);
        tag.add(&close);
        tag.show_all();
        page.show();
        let i = self.tabs.append_page(&page, Some(&tag));
        self.tabs.set_tab_reorderable(&page, true);
        self.tabs.set_current_page(Some(i));
        page
    }
    pub fn new_tab(self: &Rc<Self>, url: Option<&str>) {
        let page = self.page();
        if let Some(url) = url {
            self.navigate(url)
        } else {
            page.add(&self.home());
            page.show_all();
            self.address.grab_focus();
        }
    }
    pub fn navigate(self: &Rc<Self>, input: &str) {
        match data::resolve(input, &self.profile.db.get("search", "Google")) {
            Ok(url) => {
                let Some(page) = self
                    .tabs
                    .nth_page(self.tabs.current_page())
                    .and_then(|p| p.downcast::<gtk::Box>().ok())
                else {
                    return;
                };
                let web = self.current().unwrap_or_else(|| self.attach(&page, None));
                web.load_uri(&url);
                web.grab_focus();
            }
            Err(e) => self.notify(&e.to_string()),
        }
    }
    fn attach(self: &Rc<Self>, page: &gtk::Box, related: Option<&WebView>) -> WebView {
        for child in page.children() {
            page.remove(&child);
        }
        let engine = self.profile.engine();
        let builder = WebView::builder()
            .settings(&engine.settings)
            .user_content_manager(&engine.content);
        let web = if let Some(parent) = related {
            builder.related_view(parent)
        } else {
            builder.web_context(&engine.context)
        }
        .build();
        page.pack_start(&web, true, true, 0);
        let tag = self
            .tabs
            .tab_label(page)
            .unwrap()
            .downcast::<gtk::Box>()
            .unwrap();
        let label = tag.children()[0].clone().downcast::<Label>().unwrap();
        web.connect_title_notify(clone!(@weak self as b,@weak label => move|w|{
            label.set_text(&title(w));
            if !b.profile.private() && b.profile.db.flag("history",true) && !w.is_loading(){
                if let Some(url)=w.uri(){
                    if let Err(e)=b.profile.db.0.execute("UPDATE pages SET title=? WHERE list='History' AND url=?",[title(w),url.to_string()]){b.notify(&e.to_string());}
                }
            }
            if b.current().as_ref()==Some(w){b.window.set_title(&format!("{} — Bomby{}",title(w),if b.profile.private(){" Private"}else{""}));}
        }));
        web.connect_uri_notify(
            clone!(@weak self as b => move|w|if b.current().as_ref()==Some(w){b.update(Some(w))}),
        );
        web.connect_estimated_load_progress_notify(
            clone!(@weak self as b =>move|w|if b.current().as_ref()==Some(w){b.progress(Some(w))}),
        );
        web.connect_load_changed(clone!(@weak self as b,@weak label => move|w,event|{
            if event==webkit2gtk::LoadEvent::Finished{
                label.set_text(&title(w));
                if !b.profile.private() && b.profile.db.flag("history",true){
                    if let Some(url)=w.uri().filter(|u|data::web_url(u).is_some()){
                        if let Err(e)=b.profile.db.save(List::History,&url,&title(w)){b.notify(&e.to_string())}
                    }
                }
            }
            if b.current().as_ref()==Some(w) && !b.address.has_focus(){b.update(Some(w))}
        }));
        web.connect_decide_policy(|_, decision, _| {
            if let Some(response) = decision.downcast_ref::<webkit2gtk::ResponsePolicyDecision>() {
                if !response.is_mime_type_supported() {
                    decision.download();
                    return true;
                }
            }
            false
        });
        web.connect_create(
            clone!(@weak self as b => @default-return None,move|parent,action|{
                if !action.is_user_gesture(){return None}
                let page=b.page();
                Some(b.attach(&page,Some(parent)).upcast())
            }),
        );
        web.connect_close(clone!(@weak self as b,@weak page =>move|_|b.close(page.upcast_ref())));
        web.show();
        web
    }
    fn home(self: &Rc<Self>) -> gtk::Box {
        let home = gtk::Box::new(Vertical, 18);
        home.set_vexpand(true);
        home.set_widget_name("home");
        let center = gtk::Box::new(Vertical, 22);
        center.set_halign(gtk::Align::Center);
        center.set_valign(gtk::Align::Center);
        center.set_margin_bottom(60);
        let logo = gtk::Box::new(Horizontal, 12);
        logo.set_halign(gtk::Align::Center);
        let mark = gtk::Image::from_pixbuf(
            gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(include_bytes!(
                "../assets/bomby.svg"
            )))
            .ok()
            .as_ref(),
        );
        logo.add(&mark);
        let brand = Label::new(Some("Bomby"));
        brand.set_widget_name("wordmark");
        logo.add(&brand);
        center.add(&logo);
        let search = Entry::new();
        search.set_width_chars(46);
        search.set_placeholder_text(Some("Search the web or enter an address"));
        search.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("edit-find-symbolic"));
        search.connect_activate(clone!(@weak self as b => move|e| b.navigate(&e.text())));
        center.add(&search);
        if self.profile.private() {
            home.style_context().add_class("private");
            let caption = Label::new(Some(
                "Private window  ·  History is off. Downloads stay on this device.",
            ));
            caption.set_widget_name("caption");
            center.add(&caption);
        } else {
            let shortcuts = gtk::Box::new(Horizontal, 8);
            shortcuts.set_halign(gtk::Align::Center);
            for (name, symbol, action) in [
                ("Bookmarks", "user-bookmarks-symbolic", "bookmarks"),
                ("History", "document-open-recent-symbolic", "history"),
                ("Import", "document-save-symbolic", "import"),
                ("Settings", "preferences-system-symbolic", "settings"),
            ] {
                let b = Button::new();
                let content = gtk::Box::new(Vertical, 7);
                content.add(&gtk::Image::from_icon_name(
                    Some(symbol),
                    gtk::IconSize::LargeToolbar,
                ));
                content.add(&Label::new(Some(name)));
                b.add(&content);
                b.set_action_name(Some(&format!("win.{action}")));
                shortcuts.add(&b);
            }
            center.add(&shortcuts);
        }
        home.pack_start(&center, true, true, 0);
        home
    }
}
