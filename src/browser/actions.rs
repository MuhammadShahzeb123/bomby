use super::*;
use webkit2gtk::{PrintOperationExt, WebInspectorExt};

impl Browser {
    pub(super) fn actions(self: &Rc<Self>, app: &gtk::Application) {
        for (name, key) in [
            ("new", "<Control>t"),
            ("window", "<Control>n"),
            ("private", "<Control><Shift>n"),
            ("restore", "<Control><Shift>t"),
            ("history", "<Control>h"),
            ("downloads", "<Control>j"),
            ("bookmarks", "<Control><Shift>o"),
            ("reading", ""),
            ("bookmarks-bar", "<Control><Shift>b"),
            ("extensions", ""),
            ("extension-menu", ""),
            ("import", ""),
            ("vault", ""),
            ("contact", ""),
            ("find", "<Control>f"),
            ("print", "<Control>p"),
            ("zoom-in", "<Control>plus"),
            ("zoom-out", "<Control>minus"),
            ("zoom-reset", "<Control>0"),
            ("mute", "<Control>m"),
            ("fullscreen", "F11"),
            ("inspect", "F12"),
            ("settings", "<Control>comma"),
            ("close", "<Control>w"),
            ("close-window", "<Control><Shift>w"),
            ("focus", "<Control>l"),
            ("star", "<Control>d"),
            ("back", "<Alt>Left"),
            ("forward", "<Alt>Right"),
            ("home", "<Alt>Home"),
            ("reload", "<Control>r"),
            ("reload-button", ""),
            ("force", "<Control><Shift>r"),
            ("profiles", "<Control><Shift>m"),
            ("next", "<Control>Tab"),
            ("prev", "<Control><Shift>Tab"),
            ("tab-search", "<Control><Shift>a"),
            ("minimize", ""),
            ("maximize", ""),
            ("menu", "<Alt>f"),
            ("site", ""),
            ("google", ""),
            ("search-help", ""),
            ("search-settings", ""),
            ("clear", "<Control><Shift>Delete"),
        ] {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(clone!(@weak self as b => move |_, _| b.act(name)));
            self.window.add_action(&action);
            let id = format!("win.{name}");
            let mut keys = vec![];
            if !key.is_empty() {
                keys.push(key);
            }
            match name {
                "focus" => keys.extend(["<Alt>d", "<Control>k", "F6"]),
                "next" => keys.push("<Control>Page_Down"),
                "prev" => keys.push("<Control>Page_Up"),
                "zoom-in" => keys.extend(["<Control>equal", "<Control>KP_Add"]),
                "zoom-out" => keys.push("<Control>KP_Subtract"),
                "reload" => keys.push("F5"),
                "force" => keys.push("<Control>F5"),
                "close" => keys.push("<Control>F4"),
                _ => {}
            }
            if !keys.is_empty() {
                app.set_accels_for_action(&id, &keys);
            }
        }
        for number in 1..=9usize {
            let name = format!("tab-{number}");
            let action = gio::SimpleAction::new(&name, None);
            action.connect_activate(clone!(@weak self as b => move |_, _| {
                let index = if number == 9 {
                    b.tabs.borrow().len().saturating_sub(1)
                } else {
                    number - 1
                };
                b.select_index(index);
            }));
            self.window.add_action(&action);
            app.set_accels_for_action(&format!("win.{name}"), &[&format!("<Control>{number}")]);
        }
        // A global Escape accelerator would swallow the key even when there
        // is nothing to stop. Leave it to the focused entry, menu or web page
        // unless the browser itself has a visible action to dismiss.
        self.window.connect_key_press_event(
            clone!(@weak self as b => @default-return glib::Propagation::Proceed, move |_, event| {
                if event.keyval() != gtk::gdk::keys::constants::Escape
                    || !(event.state() & gtk::accelerator_get_default_mod_mask()).is_empty()
                {
                    return glib::Propagation::Proceed;
                }
                if b.fullscreen.get() || b.site_fullscreen.get() {
                    b.exit_fullscreen();
                } else if b.reading.get().is_some_and(|p| p.is_drawer()) {
                    b.toggle_reading();
                } else if let Some(web) = b.current().filter(|w| w.has_focus() && w.is_loading()) {
                    web.stop_loading();
                } else {
                    return glib::Propagation::Proceed;
                }
                glib::Propagation::Stop
            }),
        );
        self.app_menu();
    }

    pub fn act(self: &Rc<Self>, name: &str) {
        let Some(app) = self.window.application() else {
            return;
        };
        if self.fullscreen.get()
            && matches!(name, "focus" | "menu" | "profiles" | "tab-search" | "home")
        {
            self.exit_fullscreen();
        }
        match name {
            "new" => self.new_tab(None),
            "window" => Self::open(&app, self.profile.clone(), vec![], None),
            "private" => match Profile::open("Private", true) {
                Ok(profile) => Self::open(&app, profile, vec![], None),
                Err(e) => self.notify(&e.to_string()),
            },
            "close-window" => self.window.close(),
            "minimize" => self.window.iconify(),
            "maximize" => {
                if self.window.is_maximized() {
                    self.window.unmaximize();
                } else {
                    self.window.maximize();
                }
            }
            "close" => {
                if let Some(tab) = self.active() {
                    self.close_tab(&tab);
                }
            }
            "next" => self.cycle(1),
            "prev" => self.cycle(-1),
            "tab-search" => self.search_tabs(),
            "restore" => {
                let url = self.closed.borrow_mut().pop();
                if let Some(url) = url {
                    self.new_tab(Some(&url));
                } else {
                    self.notify("No recently closed tabs.");
                }
            }
            "focus" => {
                self.dismiss_reading_drawer();
                self.location.address.grab_focus();
                self.location.address.select_region(0, -1);
            }
            "fullscreen" if self.fullscreen.get() => self.exit_fullscreen(),
            "fullscreen" if self.location.capture.is_visible() => {
                self.notify("Stop camera and microphone access before hiding the toolbar.");
            }
            "fullscreen" => self.window.fullscreen(),
            "back" | "forward" => self.travel(name == "forward"),
            "home" => {
                let url = self.profile.db.get("homepage", "");
                if data::web_url(&url).is_some() {
                    self.navigate(&url);
                } else {
                    self.navigate("bomby://newtab");
                }
            }
            "profiles" => self.profile_menu(),
            "reading" => self.toggle_reading(),
            "menu" => self.location.menu.set_active(true),
            "site" => self.site_info(),
            "extension-menu" => self.extensions_menu(),
            "bookmarks" | "history" | "downloads" | "extensions" | "settings" => {
                self.show_page(&format!("bomby://{name}"))
            }
            "import" => self.show_page("bomby://settings/import"),
            "clear" => self.show_page("bomby://settings/privacy"),
            "bookmarks-bar" => self.set(
                "bookmarks_bar",
                if self.profile.db.flag("bookmarks_bar", false) {
                    "0"
                } else {
                    "1"
                },
            ),
            "find" if self.current().is_none() => {
                if let Some(tab) = self.active() {
                    if !settings::focus_search(&tab.body) {
                        self.act("focus");
                    }
                }
            }
            "vault" | "contact" if self.current().is_none() => {
                self.show_page("bomby://settings/autofill")
            }
            "vault" | "contact" => {
                if let Some(tab) = self.active() {
                    tab.activity.protect();
                }
                vault::open(self, name == "contact");
            }
            "google" => self.new_tab(Some("https://accounts.google.com/")),
            "search-help" => {
                self.new_tab(Some("https://support.google.com/websearch/answer/86640"))
            }
            "search-settings" => self.show_page("bomby://settings/search"),
            _ => {
                let Some(web) = self.current() else {
                    if matches!(name, "reload" | "force" | "reload-button") {
                        if let Some(tab) = self.active() {
                            if tab.failed.get() && tab.retry.borrow().is_some() {
                                self.navigate(&tab.url());
                                return;
                            }
                            let route = tab.local.borrow().clone();
                            if !route.is_empty() {
                                self.render_local(&tab, &route);
                            }
                        }
                    }
                    return;
                };
                match name {
                    "reload-button" if web.is_loading() => web.stop_loading(),
                    "reload" | "reload-button" => web.reload(),
                    "force" => web.reload_bypass_cache(),
                    "zoom-in" | "zoom-out" | "zoom-reset" => {
                        let levels = [
                            30, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400,
                            500,
                        ];
                        let current = (web.zoom_level() * 100.).round() as i32;
                        let next = match name {
                            "zoom-in" => levels.into_iter().find(|&n| n > current).unwrap_or(500),
                            "zoom-out" => levels
                                .into_iter()
                                .rev()
                                .find(|&n| n < current)
                                .unwrap_or(30),
                            _ => (self.profile.zoom() * 100.).round() as i32,
                        };
                        if let Some(host) = web.uri().as_deref().and_then(data::zoom_host) {
                            let default = (self.profile.zoom() * 100.).round() as i32;
                            self.set_site_zoom(&host, (next != default).then_some(next));
                        } else {
                            web.set_zoom_level(next as f64 / 100.);
                        }
                        self.notify(&format!("Zoom  {next}%"));
                    }
                    "mute" => web.set_is_muted(!web.is_muted()),
                    "print" => {
                        webkit2gtk::PrintOperation::new(&web).run_dialog(Some(&self.window));
                    }
                    "inspect" => {
                        if let Some(tab) = self.active() {
                            tab.activity.protect();
                        }
                        if let Some(inspector) = web.inspector() {
                            inspector.show();
                        }
                    }
                    "star" => {
                        if let Some(uri) = web.uri() {
                            let db = &self.profile.db;
                            if db.contains(List::Bookmarks, &uri) {
                                settings::edit_bookmark(self, Some(&uri));
                            } else if let Err(e) = db.save(List::Bookmarks, &uri, &web::title(&web))
                            {
                                self.notify(&e.to_string());
                            } else {
                                self.changed("bookmarks");
                                self.notify("Bookmark saved. Select the star to edit it.");
                            }
                        }
                    }
                    "find" => {
                        if let Some(controller) = web.find_controller() {
                            dialogs::find(self, controller);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn app_menu(self: &Rc<Self>) {
        let pop = self.popup(&self.location.menu);
        pop.set_widget_name("app-menu");
        let body = gtk::Box::new(Vertical, 0);
        body.set_width_request(306);
        let scroll = ui::scroll(&body);
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height(610);
        pop.add(&scroll);
        scroll.show_all();
        self.window
            .connect_size_allocate(clone!(@weak scroll => move |_, size| {
                let max = (size.height() - 142).clamp(155, 690);
                if scroll.max_content_height() != max {
                    scroll.set_max_content_height(max);
                }
            }));
        pop.connect_show(
            clone!(@weak self as b, @weak body, @weak scroll => move |pop| {
                ui::class(pop, "dark", b.window.style_context().has_class("dark"));
                ui::clear(&body);
                b.menu_items(pop, &body);
                body.show_all();
                scroll.vadjustment().set_value(0.0);
            }),
        );
        self.location.menu.set_popover(Some(&pop));
    }

    fn menu_items(self: &Rc<Self>, pop: &gtk::Popover, body: &gtk::Box) {
        let web = self.current();
        let audio = if web.as_ref().is_some_and(WebViewExt::is_muted) {
            "Unmute tab"
        } else {
            "Mute tab"
        };
        let bar = if self.profile.db.flag("bookmarks_bar", false) {
            "Hide bookmarks bar"
        } else {
            "Show bookmarks bar"
        };
        for (name, label, icon) in [
            ("new", "New tab", "plus"),
            ("window", "New window", "window"),
            ("private", "New private window", "private"),
            ("restore", "Reopen closed tab", "undo"),
            ("separator", "", ""),
            ("history", "History", "history"),
            ("downloads", "Downloads", "download"),
            ("bookmarks", "Bookmarks", "bookmark"),
            ("reading", "Reading list", "reading"),
            ("bookmarks-bar", bar, "bar"),
            ("extensions", "Extensions", "extensions"),
            ("import", "Import Chrome profiles", "import"),
            ("separator", "", ""),
            ("vault", "Password manager", "key"),
            ("contact", "Contact autofill", "user"),
            ("clear", "Delete browsing data", "trash"),
            ("separator", "", ""),
            ("zoom", "", ""),
            ("find", "Find in page", "search"),
            ("print", "Print…", "print"),
            ("mute", audio, "sound"),
            ("inspect", "Developer tools", "code"),
            ("separator", "", ""),
            ("settings", "Settings", "settings"),
            ("close-window", "Close window", "close"),
        ] {
            match name {
                "separator" => {
                    body.add(&gtk::Separator::new(Horizontal));
                    continue;
                }
                "zoom" => {
                    self.zoom_controls(pop, body, web.as_ref());
                    continue;
                }
                "import" | "vault" | "contact" | "clear" | "reading" if self.profile.private() => {
                    continue
                }
                _ => {}
            }
            let line = gtk::Box::new(Horizontal, 13);
            line.add(&ui::symbol(icon, 17));
            line.pack_start(&ui::label(label, "menu-command"), true, true, 0);
            let shortcut = self.window.application().and_then(|app| {
                app.accels_for_action(&format!("win.{name}"))
                    .into_iter()
                    .next()
            });
            if let Some(key) = shortcut {
                let (code, modifiers) = gtk::accelerator_parse(&key);
                if let Some(hint) = gtk::accelerator_get_label(code, modifiers) {
                    line.add(&ui::label(&hint, "key-hint"));
                }
            }
            let item = Button::new();
            ui::accessible_name(&item, label);
            item.add(&line);
            item.style_context().add_class("command");
            item.set_sensitive(match name {
                "print" | "mute" | "inspect" => web.is_some(),
                "find" => self.active().is_some_and(|tab| !tab.is_new()),
                "restore" => !self.closed.borrow().is_empty(),
                _ => true,
            });
            item.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
                pop.popdown();
                b.act(name);
            }));
            body.add(&item);
        }
    }

    fn zoom_controls(self: &Rc<Self>, pop: &gtk::Popover, body: &gtk::Box, web: Option<&WebView>) {
        let line = gtk::Box::new(Horizontal, 4);
        line.set_widget_name("menu-zoom");
        line.add(&ui::symbol("zoom", 17));
        let text = ui::label("Zoom", "menu-command");
        text.set_margin_start(9);
        line.pack_start(&text, true, true, 0);
        let level = web.map(WebViewExt::zoom_level).unwrap_or(1.0);
        let reset = Button::with_label(&format!("{:.0}%", level * 100.));
        reset.set_tooltip_text(Some("Reset zoom  ·  Ctrl+0"));
        let minus = ui::icon("minimize", 17, "Zoom out  ·  Ctrl+−", "");
        let plus = ui::icon("plus", 17, "Zoom in  ·  Ctrl++", "");
        for (btn, command) in [
            (&minus, "zoom-out"),
            (&reset, "zoom-reset"),
            (&plus, "zoom-in"),
        ] {
            btn.set_sensitive(web.is_some());
            btn.connect_clicked(clone!(@weak self as b, @weak reset => move |_| {
                b.act(command);
                if let Some(w) = b.current() {
                    reset.set_label(&format!("{:.0}%", w.zoom_level() * 100.));
                }
            }));
            line.add(btn);
        }
        let full = ui::icon("full", 17, "Toggle full screen  ·  F11", "");
        full.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
            pop.popdown();
            b.act("fullscreen");
        }));
        line.add(&full);
        body.add(&line);
    }

    fn profile_menu(self: &Rc<Self>) {
        let pop = self.popup(&self.location.account);
        pop.set_widget_name("profiles-menu");
        let content = gtk::Box::new(Vertical, 4);
        content.set_margin(6);
        content.set_width_request(264);
        let card = gtk::Box::new(Horizontal, 13);
        card.set_widget_name("identity");
        let private = self.profile.private();
        let preferred = !private && self.profile.name == data::startup_profile(&data::root());
        let name = self.profile.display();
        let avatar = gtk::Box::new(Horizontal, 0);
        avatar.set_widget_name("avatar");
        avatar.set_valign(gtk::Align::Center);
        if private {
            avatar.pack_start(&ui::symbol("private", 23), true, true, 0);
        } else {
            let initial = name
                .chars()
                .next()
                .unwrap_or('B')
                .to_uppercase()
                .collect::<String>();
            let letter = ui::label(&initial, "heading");
            letter.set_xalign(0.5);
            avatar.pack_start(&letter, true, true, 0);
        }
        let profile = gtk::Box::new(Vertical, 2);
        let current = ui::label(&name, "heading");
        current.set_max_width_chars(17);
        current.set_ellipsize(gtk::pango::EllipsizeMode::End);
        profile.add(&current);
        profile.add(&ui::label(
            if private {
                "Temporary session"
            } else if preferred {
                "Startup profile"
            } else {
                "Current profile"
            },
            "muted",
        ));
        card.add(&avatar);
        card.add(&profile);
        content.add(&card);
        if !private {
            let profiles = gtk::Box::new(Vertical, 0);
            for (name, display) in data::profiles() {
                if self.profile.name == name {
                    continue;
                }
                let choose = Button::new();
                let line = gtk::Box::new(Horizontal, 10);
                line.add(&ui::symbol("user", 17));
                let label = ui::label(&display, "body");
                label.set_max_width_chars(23);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                line.add(&label);
                choose.set_tooltip_text(Some(&name));
                choose.add(&line);
                choose.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
                    pop.popdown();
                    b.open_profile(&name);
                }));
                profiles.add(&choose);
            }
            if !profiles.children().is_empty() {
                content.add(&gtk::Separator::new(Horizontal));
                let scroll = ui::scroll(&profiles);
                scroll
                    .set_max_content_height((self.window.allocated_height() - 410).clamp(55, 220));
                scroll.set_propagate_natural_height(true);
                content.add(&scroll);
            }
        }
        content.add(&gtk::Separator::new(Horizontal));
        for (title, action, icon) in [
            ("Add or open a profile", "add", "plus"),
            ("Use this profile at startup", "prefer", "power"),
            ("Import Chrome profiles", "import", "import"),
            ("Manage profiles", "profiles", "settings"),
            ("New private window", "private", "private"),
        ] {
            if private && action != "add" || preferred && action == "prefer" {
                continue;
            }
            let item = Button::new();
            ui::accessible_name(&item, title);
            let line = gtk::Box::new(Horizontal, 12);
            line.add(&ui::symbol(icon, 17));
            line.add(&ui::label(title, "body"));
            item.add(&line);
            item.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
                pop.popdown();
                match action {
                    "add" => dialogs::profiles(&b),
                    "prefer" => settings::prefer_profile(&b),
                    "profiles" => b.show_page("bomby://settings/profiles"),
                    _ => b.act(action),
                }
            }));
            content.add(&item);
        }
        pop.add(&content);
        ui::release_on_hide(&pop);
        pop.show_all();
        pop.popup();
    }
}
