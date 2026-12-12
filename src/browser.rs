mod actions;
mod addons;
mod failure;
mod location;
mod memory;
mod navigation;
mod permissions;
mod reading;
mod strip;
mod timing;
mod web;

use crate::{
    data::{self, List},
    dialogs,
    profile::Profile,
    settings, ui, vault,
};
use glib::clone;
use gtk::{
    prelude::*,
    ApplicationWindow, Button, Entry, Label,
    Orientation::{Horizontal, Vertical},
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Instant,
};
use webkit2gtk::{WebView, WebViewExt};

use location::Location;
use strip::{Strip, Tab};

thread_local! {
    static WINDOWS:RefCell<Vec<Weak<Browser>>>=const {RefCell::new(Vec::new())};
}

pub struct Browser {
    pub window: ApplicationWindow,
    pub profile: Rc<Profile>,
    strip: Strip,
    location: Location,
    overlay: gtk::Overlay,
    split: gtk::Paned,
    reading: std::cell::OnceCell<reading::Panel>,
    stack: gtk::Stack,
    tabs: RefCell<Vec<Rc<Tab>>>,
    pub notice: Label,
    closed: RefCell<Vec<String>>,
    fullscreen: Cell<bool>,
    site_fullscreen: Cell<bool>,
    pub timing: bool,
    saved: Cell<bool>,
    unload_timer: Cell<Option<glib::SourceId>>,
}

impl Browser {
    fn windows(profile: &Rc<Profile>) -> Vec<Rc<Self>> {
        WINDOWS.with(|all| {
            all.borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .filter(|b| Rc::ptr_eq(&b.profile, profile))
                .collect()
        })
    }
    pub fn open(
        app: &gtk::Application,
        profile: Rc<Profile>,
        urls: Vec<String>,
        timing: Option<Instant>,
    ) {
        let launch = if profile.private() || !Self::windows(&profile).is_empty() {
            crate::session::Launch {
                urls,
                ..Default::default()
            }
        } else {
            crate::session::Launch::first(&profile.db, urls)
        };
        let window = ApplicationWindow::new(app);
        let area = gtk::gdk::Display::default()
            .and_then(|d| d.primary_monitor().or_else(|| d.monitor(0)))
            .map(|m| m.workarea());
        let (w, h) = area
            .map(|r| ((r.width() - 28).min(1240), (r.height() - 80).min(780)))
            .unwrap_or((1240, 760));
        window.set_default_size(w, h);
        window.set_icon(Some(&crate::home::logo(48)));
        window.style_context().add_class("bomby");
        crate::trace(timing, "window created");
        let strip = Strip::new(&window);
        let location = Location::new();
        let layout = gtk::Box::new(Vertical, 0);
        let stack = gtk::Stack::new();
        stack.set_homogeneous(false);
        let overlay = gtk::Overlay::new();
        let notice = ui::label("", "toast");
        notice.set_halign(gtk::Align::Center);
        notice.set_valign(gtk::Align::End);
        notice.set_max_width_chars(72);
        notice.set_line_wrap(true);
        notice.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
        notice.set_no_show_all(true);
        let split = gtk::Paned::new(Horizontal);
        split.set_widget_name("page-split");
        split.pack1(&stack, true, true);
        overlay.add(&split);
        overlay.add_overlay(&notice);
        overlay.set_overlay_pass_through(&notice, true);
        let toolbar = gtk::Box::new(Vertical, 0);
        toolbar.add(&location.bar);
        toolbar.add(&location.bookmarks);
        toolbar.add(&location.challenge);
        layout.pack_start(&toolbar, false, false, 0);
        layout.pack_start(&overlay, true, true, 0);
        window.add(&layout);
        let b = Rc::new(Self {
            window,
            profile,
            strip,
            location,
            overlay,
            split,
            reading: Default::default(),
            stack,
            notice,
            tabs: Default::default(),
            closed: Default::default(),
            fullscreen: Cell::new(false),
            site_fullscreen: Cell::new(false),
            timing: timing.is_some(),
            saved: Cell::new(false),
            unload_timer: Default::default(),
        });
        WINDOWS.with(|all| all.borrow_mut().push(Rc::downgrade(&b)));
        b.window.connect_window_state_event(
            clone!(@weak b => @default-return glib::Propagation::Proceed, move |_, event| {
                let full = gtk::gdk::WindowState::FULLSCREEN;
                if event.changed_mask().contains(full) {
                    let active = event.new_window_state().contains(full);
                    b.fullscreen.set(active);
                    toolbar.set_visible(!active);
                    if let Some(panel) = b.reading.get() {
                        panel.fullscreen(&b, active);
                    }
                    if active {
                        let origin = b
                            .current()
                            .and_then(|web| web.uri())
                            .and_then(|uri| data::web_url(&uri))
                            .map(|url| url.origin().ascii_serialization())
                            .unwrap_or_else(|| "Bomby".into());
                        b.notify(&format!(
                            "{origin}   ·   Press Esc or F11 to exit full screen"
                        ));
                    } else {
                        b.site_fullscreen.set(false);
                        b.notice.hide();
                        b.reveal_tab();
                    }
                }
                glib::Propagation::Proceed
            }),
        );
        let hold = RefCell::new(Some(b.clone()));
        b.window.connect_delete_event(
            clone!(@weak b => @default-return glib::Propagation::Proceed, move |_, _| {
                b.save_session();
                glib::Propagation::Proceed
            }),
        );
        b.window.connect_destroy(move |_| {
            if let Some(b) = hold.borrow_mut().take() {
                if let Some(timer) = b.unload_timer.take() {
                    timer.remove();
                }
                b.save_session();
                WINDOWS.with(|all| {
                    all.borrow_mut()
                        .retain(|w| w.upgrade().is_some_and(|other| !Rc::ptr_eq(&b, &other)))
                });
            }
        });
        crate::trace(timing, "toolbar ready");
        b.actions(app);
        b.bind_location();
        b.bind_strip();
        b.preferences(None);
        crate::trace(timing, "controls bound");
        let first = Cell::new(true);
        b.window.connect_draw(
            clone!(@weak b => @default-return glib::Propagation::Proceed, move |_, _| {
                if first.replace(false) {
                    crate::trace(timing, "first draw");
                    glib::idle_add_local_once(clone!(@weak b => move || b.load_initial_sites(timing)));
                }
                glib::Propagation::Proceed
            }),
        );
        if launch.urls.is_empty() {
            b.new_tab(None);
        } else {
            for (index, url) in launch.urls.into_iter().enumerate() {
                if data::web_url(&url).is_some() {
                    // Set the real title, address and loading indicator before
                    // starting WebKit's processes or loading extensions.
                    let tab = b.queue_site(&url);
                    tab.pinned.set(index < launch.pinned);
                    if index == launch.selected {
                        tab.loading(true);
                        b.activate(&tab);
                    }
                } else if index == launch.selected {
                    b.new_tab(Some(&url));
                } else {
                    b.background(&url);
                }
            }
            if launch.pinned > 0 {
                b.fit_tabs();
            }
        }
        crate::trace(timing, "tabs ready");
        b.window.show_all();
        crate::trace(timing, "window mapped");
        if b.current().is_none() && b.active().is_some_and(|t| t.is_new()) {
            b.location.address.grab_focus();
        }
    }

    fn load_initial_sites(self: &Rc<Self>, timing: Option<Instant>) {
        let lazy = self.profile.db.flag("lazy_tabs", true);
        let tabs = self.tabs.borrow().clone();
        for tab in tabs {
            let active = self.is_active(&tab);
            if !active && lazy {
                tab.loading(false);
                continue;
            }
            if let Some(pending) = tab.pending.take() {
                pending.open(self, &tab);
                if let Some(web) = tab.web().filter(|_| active) {
                    crate::trace(timing, "first web view ready");
                    if !self.location.address.has_focus() {
                        web.grab_focus();
                    }
                }
            }
        }
        if self.profile.db.flag("preload", false) {
            self.profile.engine();
        }
    }

    fn save_session(&self) {
        if self.saved.replace(true) || self.profile.private() {
            return;
        }
        let tabs = self.tabs.borrow();
        let pages = tabs
            .iter()
            .map(|t| (t.url(), t.pinned.get(), self.is_active(t)));
        if let Err(error) = crate::session::save(&self.profile.db, pages) {
            eprintln!("Could not save open tabs: {error}");
        }
    }

    fn exit_fullscreen(&self) {
        if self.site_fullscreen.replace(false) {
            if let Some(web) = self.current() {
                web.evaluate_javascript(
                    "if (document.fullscreenElement) document.exitFullscreen()",
                    Some("bomby.fullscreen"),
                    None,
                    gio::Cancellable::NONE,
                    |_| {},
                );
            }
        }
        self.window.unfullscreen();
    }
    pub(crate) fn style_popup(&self, widget: &impl IsA<gtk::Widget>) {
        ui::class(widget, "bomby", true);
        ui::class(widget, "popup", true);
        ui::class(
            widget,
            "dark",
            self.window.style_context().has_class("dark"),
        );
    }

    fn popup(&self, anchor: &impl IsA<gtk::Widget>) -> gtk::Popover {
        let pop = gtk::Popover::new(Some(anchor));
        pop.set_position(gtk::PositionType::Bottom);
        self.style_popup(&pop);
        pop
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
    pub fn set(self: &Rc<Self>, key: &str, value: &str) {
        if let Err(e) = self.profile.db.set(key, value) {
            return self.notify(&e.to_string());
        }
        if key == "history" && value == "0" || key == "startup" && value != "restore" {
            if let Err(error) = self.profile.db.0.execute(
                "DELETE FROM prefs WHERE key IN ('session','session_active') OR (key='pinned_tabs' AND ?)",
                [key == "history"],
            ) {
                self.notify(&error.to_string());
            }
        }
        self.changed(key);
    }
    pub fn changed(self: &Rc<Self>, key: &str) {
        if matches!(
            key,
            "js" | "images"
                | "gpu"
                | "webgl"
                | "compact"
                | "gesture"
                | "allow_fullscreen"
                | "smooth"
                | "third"
                | "itp"
                | "spell"
                | "minimum_font"
                | "font"
                | "text_only"
                | "language"
                | "reset"
        ) {
            self.profile.refresh();
        }
        for window in Self::windows(&self.profile) {
            window.preferences(Some(key));
        }
    }
    fn preferences(self: &Rc<Self>, key: Option<&str>) {
        let db = &self.profile.db;
        if matches!(key, None | Some("unload_after" | "reset")) {
            self.configure_unloading();
        }
        if matches!(
            key,
            None | Some("extension_pins" | "extension_button" | "reset")
        ) {
            self.extension_buttons();
        }
        if matches!(key, None | Some("reading_button" | "reset")) {
            let pinned = !self.profile.private() && db.flag("reading_button", false);
            self.location.reading.set_visible(pinned);
            if let Some(panel) = self.reading.get() {
                panel.pinned(pinned);
            }
        }
        let theme = db.get("theme", "system");
        let system_dark = gtk::Settings::default().is_some_and(|s| {
            s.is_gtk_application_prefer_dark_theme()
                || s.gtk_theme_name()
                    .is_some_and(|name| name.to_lowercase().contains("dark"))
        });
        let dark = self.profile.private() || theme == "dark" || (theme == "system" && system_dark);
        ui::class(&self.window, "dark", dark);
        ui::class(&self.window, "private", self.profile.private());
        self.location.profile(&self.profile);
        self.location.home.set_visible(db.flag("show_home", true));
        self.strip.search.set_visible(db.flag("tab_search", true));
        self.location
            .extensions
            .set_visible(db.flag("extension_button", true));
        self.location
            .downloads
            .set_visible(db.flag("download_button", true));
        self.location.hint.set_text(&format!(
            "Search {} or type an address",
            db.get("search", "Google")
        ));
        if key.is_none() || matches!(key, Some("bookmarks_bar" | "bookmarks" | "reset")) {
            self.bookmark_bar();
        }
        if let Some(key) = key {
            let tabs = self.tabs.borrow().clone();
            for tab in tabs {
                if matches!(key, "shortcuts" | "bookmarks") && !self.is_active(&tab) {
                    let route = tab.local.borrow().clone();
                    if matches!(
                        (key, route.as_str()),
                        ("shortcuts", "settings/shortcuts" | "settings/appearance")
                            | ("bookmarks", "bookmarks")
                    ) {
                        self.render_local(&tab, &route);
                    }
                }
                if matches!(key, "zoom" | "reset") {
                    if let Some(web) = tab.web() {
                        web.set_zoom_level(self.profile.zoom_for(web.uri().as_deref()));
                    }
                }
                if tab.is_new()
                    && matches!(
                        key,
                        "theme"
                            | "start_design"
                            | "search"
                            | "tools"
                            | "shortcut_mode"
                            | "shortcuts"
                            | "time"
                            | "twelve"
                            | "dim"
                            | "gpu"
                            | "webgl"
                            | "reset"
                    )
                {
                    self.render_local(&tab, "newtab");
                }
            }
        }
        self.refresh();
    }
    pub fn set_site_zoom(&self, host: &str, percent: Option<i32>) {
        if let Err(e) = self.profile.db.set_site_zoom(host, percent) {
            self.notify(&e.to_string());
        }
        let level = percent
            .map(|value| f64::from(value) / 100.)
            .unwrap_or_else(|| self.profile.zoom());
        for window in Self::windows(&self.profile) {
            for web in window.tabs.borrow().iter().filter_map(|tab| tab.web()) {
                if web.uri().as_deref().and_then(data::zoom_host).as_deref() == Some(host) {
                    web.set_zoom_level(level);
                }
            }
        }
    }

    pub fn open_profile(self: &Rc<Self>, name: &str) {
        match Profile::open(name, false) {
            Ok(profile) => Self::open(&self.window.application().unwrap(), profile, vec![], None),
            Err(e) => self.notify(&e.to_string()),
        }
    }
    pub fn current(&self) -> Option<WebView> {
        self.active()?.web()
    }

    pub fn new_tab(self: &Rc<Self>, url: Option<&str>) {
        let tab = self.add_tab(None);
        self.render(&tab, url.unwrap_or("bomby://newtab"));
        self.activate(&tab);
    }
    fn queue_site(self: &Rc<Self>, url: &str) -> Rc<Tab> {
        let tab = self.add_tab(None);
        tab.pending.replace(Some(navigation::Pending::first(url)));
        tab.set_title(
            data::web_url(url)
                .and_then(|u| u.host_str().map(String::from))
                .as_deref()
                .unwrap_or("New tab"),
        );
        tab.icon("globe");
        tab
    }
    fn background(self: &Rc<Self>, url: &str) {
        if data::web_url(url).is_some() && self.profile.db.flag("lazy_tabs", true) {
            self.queue_site(url);
        } else {
            let tab = self.add_tab(None);
            self.render(&tab, url);
        }
    }
    pub fn show_page(self: &Rc<Self>, route: &str) {
        let Some(key) = data::internal(route) else {
            return;
        };
        let base = key.split('/').next().unwrap();
        let existing = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.local.borrow().split('/').next() == Some(base))
            .cloned();
        if let Some(tab) = existing {
            tab.trail.navigate(&tab, route);
            self.render_local(&tab, key);
            self.activate(&tab);
        } else {
            self.new_tab(Some(route));
        }
    }
    pub fn navigate(self: &Rc<Self>, input: &str) {
        self.dismiss_reading_drawer();
        if let Some(tab) = self.active() {
            self.render(&tab, input);
            if tab.is_new() {
                self.location.address.grab_focus();
            } else if let Some(web) = tab.web() {
                web.grab_focus();
            } else if self.location.address.has_focus() && data::internal(input.trim()).is_some() {
                gtk::prelude::GtkWindowExt::set_focus(&self.window, gtk::Widget::NONE);
            }
        }
    }
    fn render(self: &Rc<Self>, tab: &Rc<Tab>, input: &str) {
        let url = match data::resolve(input, &self.profile.db.get("search", "Google")) {
            Ok(url) => url,
            Err(e) => return self.notify(&e.to_string()),
        };
        tab.trail.navigate(tab, &url);
        if let Some(route) = data::internal(&url) {
            self.render_local(tab, route);
        } else if let Some(web) = tab.web().or_else(|| self.attach(tab, &url)) {
            tab.failed.set(false);
            web.load_uri(&url);
        }
        if self.is_active(tab) {
            self.sync_location(true);
        }
    }

    fn render_local(self: &Rc<Self>, tab: &Rc<Tab>, route: &str) {
        tab.reset();
        tab.local.replace(route.to_owned());
        let (title, glyph) = match route.split('/').next().unwrap() {
            "newtab" => ("New tab", "newtab"),
            "bookmarks" => ("Bookmarks", "bookmark"),
            "history" => ("History", "history"),
            "downloads" => ("Downloads", "download"),
            "extensions" => ("Extensions", "extensions"),
            _ => ("Settings", "settings"),
        };
        tab.set_title(title);
        tab.icon(glyph);
        if route == "newtab" {
            tab.body
                .pack_start(&crate::home::build(self), true, true, 0);
        } else {
            let page = settings::build(self, route);
            tab.body.pack_start(&page, true, true, 0);
        }
        tab.body.show_all();
        if self.is_active(tab) {
            self.sync_location(true);
        }
    }
}
