use super::*;

pub(super) struct Location {
    pub bar: gtk::Box,
    pub address: Entry,
    pub hint: Label,
    pub account: Button,
    pub menu: gtk::MenuButton,
    pub home: Button,
    pub capture: Button,
    pub pins: gtk::Box,
    pub extensions: Button,
    pub downloads: Button,
    pub reading: Button,
    pub bookmarks: gtk::Box,
    pub challenge: gtk::Box,
    dismiss: Button,
    back: Button,
    forward: Button,
    reload: Button,
    pub(super) site: Button,
    star: Button,
    omni: gtk::Box,
    progress: gtk::ProgressBar,
    editing: Cell<bool>,
}

impl Location {
    pub fn new() -> Self {
        let bar = gtk::Box::new(Horizontal, 3);
        bar.set_widget_name("bar");
        let back = ui::icon("back", 19, "Back  ·  Alt+Left", "win.back");
        let forward = ui::icon("forward", 19, "Forward  ·  Alt+Right", "win.forward");
        let reload = ui::icon("reload", 19, "Reload  ·  Ctrl+R", "win.reload-button");
        let home = ui::icon("home", 18, "Home  ·  Alt+Home", "win.home");
        let account = Button::new();
        account.set_widget_name("profile");
        account.set_action_name(Some("win.profiles"));
        account.set_focus_on_click(false);
        let menu = gtk::MenuButton::new();
        menu.add(&ui::symbol("menu", 19));
        menu.set_tooltip_text(Some("Customize and control Bomby  ·  Alt+F"));
        menu.set_focus_on_click(false);
        menu.style_context().add_class("icon");
        let extensions = ui::icon("extensions", 19, "Extensions", "win.extension-menu");
        let downloads = ui::icon("download", 19, "Downloads  ·  Ctrl+J", "win.downloads");
        let reading = ui::icon("reading", 19, "Reading list", "win.reading");
        let omni = gtk::Box::new(Horizontal, 6);
        omni.set_widget_name("omnibox");
        let address = Entry::new();
        ui::accessible_name(&address, "Address and search bar");
        address.set_tooltip_text(Some("Search or enter an address  ·  Ctrl+L"));
        address.set_input_purpose(gtk::InputPurpose::Url);
        address.set_has_frame(false);
        address.set_width_chars(8);
        let hint = ui::label("", "hint");
        hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
        hint.set_no_show_all(true);
        hint.show();
        let entry_box = gtk::Overlay::new();
        entry_box.add(&address);
        entry_box.add_overlay(&hint);
        entry_box.set_overlay_pass_through(&hint, true);
        address
            .connect_changed(clone!(@weak hint => move |e| hint.set_visible(e.text().is_empty())));
        let site = ui::icon("search", 16, "Site information", "win.site");
        site.set_widget_name("site-info");
        let star = ui::icon("star", 18, "Bookmark this page  ·  Ctrl+D", "win.star");
        star.set_widget_name("star-page");
        star.set_no_show_all(true);
        omni.add(&site);
        omni.pack_start(&entry_box, true, true, 0);
        omni.add(&star);
        let center = gtk::Overlay::new();
        center.add(&omni);
        let progress = gtk::ProgressBar::new();
        progress.set_widget_name("loading");
        progress.set_no_show_all(true);
        progress.set_valign(gtk::Align::End);
        progress.set_margin_start(17);
        progress.set_margin_end(17);
        center.add_overlay(&progress);
        center.set_overlay_pass_through(&progress, true);
        for button in [&back, &forward, &reload, &home] {
            bar.add(button);
        }
        bar.pack_start(&center, true, true, 6);
        let capture = Button::new();
        capture.set_widget_name("capture");
        capture.set_tooltip_text(Some(
            "Stop camera and microphone access in all tabs of this window",
        ));
        capture.set_no_show_all(true);
        bar.add(&capture);
        let pins = gtk::Box::new(Horizontal, 3);
        pins.set_widget_name("extension-pins");
        pins.set_no_show_all(true);
        bar.add(&pins);
        bar.add(&extensions);
        bar.add(&downloads);
        bar.add(&reading);
        bar.add(&gtk::Separator::new(Vertical));
        bar.add(&account);
        bar.add(&menu);
        bar.show_all();
        for button in [&home, &downloads, &extensions, &reading] {
            button.set_no_show_all(true);
        }
        let bookmarks = gtk::Box::new(Horizontal, 4);
        bookmarks.set_widget_name("bookmarks-bar");
        bookmarks.set_no_show_all(true);
        let challenge = gtk::Box::new(Horizontal, 12);
        challenge.set_widget_name("challenge");
        challenge.pack_start(&ui::wrap("Google is checking this search. Complete the verification below, or change your search engine.","body"),true,true,0);
        for (text, action) in [
            ("Google help", "win.search-help"),
            ("Search settings", "win.search-settings"),
        ] {
            let button = Button::with_label(text);
            button.set_action_name(Some(action));
            challenge.add(&button);
        }
        let dismiss = ui::icon("close", 16, "Dismiss", "");
        challenge.add(&dismiss);
        challenge.show_all();
        challenge.hide();
        challenge.set_no_show_all(true);
        Self {
            bar,
            address,
            hint,
            account,
            menu,
            home,
            extensions,
            downloads,
            reading,
            capture,
            pins,
            bookmarks,
            challenge,
            dismiss,
            back,
            forward,
            reload,
            site,
            star,
            omni,
            progress,
            editing: Cell::new(false),
        }
    }
    pub fn profile(&self, profile: &Profile) {
        let name = profile.display();
        let initial = name
            .chars()
            .next()
            .unwrap_or('B')
            .to_uppercase()
            .collect::<String>();
        self.account.set_label(if profile.private() {
            "Private"
        } else {
            &initial
        });
        ui::accessible_name(&self.account, &format!("Manage profiles · {name}"));
        self.account
            .set_tooltip_text(Some(&format!("{name} · Manage profiles")));
    }
}

impl Browser {
    pub(super) fn bind_location(self: &Rc<Self>) {
        self.location
            .capture
            .connect_clicked(clone!(@weak self as b => move |_| b.stop_capture()));
        let entry = &self.location.address;
        entry.connect_activate(clone!(@weak self as b => move |e| {
            b.location.editing.set(false);
            b.navigate(&e.text());
        }));
        entry.connect_has_focus_notify(clone!(@weak self as b => move |e| {
            ui::class(&b.location.omni, "focused", e.has_focus());
            if e.has_focus() {
                b.complete_from_profile();
            } else {
                b.location.editing.set(false);
                b.sync_location(true);
            }
        }));
        entry.connect_changed(clone!(@weak self as b => move |e| {
            if e.has_focus() {
                b.location.editing.set(true);
            }
        }));
        entry.connect_key_press_event(
            clone!(@weak self as b => @default-return glib::Propagation::Proceed, move |e, event| {
                if event.keyval() == gtk::gdk::keys::constants::Escape {
                    b.sync_location(true);
                    if let Some(web) = b.current() {
                        web.grab_focus();
                    } else {
                        e.select_region(0, -1);
                    }
                    return glib::Propagation::Stop;
                }
                if event.keyval() == gtk::gdk::keys::constants::Return
                    && event.state().contains(gtk::gdk::ModifierType::MOD1_MASK)
                {
                    let input = e.text();
                    if let Ok(url) = data::resolve(&input, &b.profile.db.get("search", "Google")) {
                        b.new_tab(Some(&url));
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }),
        );
        self.location
            .dismiss
            .connect_clicked(clone!(@weak self as b => move |_| {
                if let Some(tab) = b.active() {
                    tab.challenge_dismissed.set(true);
                    b.location.challenge.hide();
                }
            }));
        for (btn, forward) in [(&self.location.back, false), (&self.location.forward, true)] {
            btn.connect_button_press_event(
                clone!(@weak self as b => @default-return glib::Propagation::Proceed, move |_, event| {
                    if event.button() == 3 {
                        b.history_menu(forward, event);
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                }),
            );
        }
        self.window.connect_button_press_event(
            clone!(@weak self as b => @default-return glib::Propagation::Proceed, move |_, event| {
                match event.button() {
                    8 => b.act("back"),
                    9 => b.act("forward"),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }),
        );
    }
    fn complete_from_profile(self: &Rc<Self>) {
        let entry = &self.location.address;
        if self.profile.private() || !self.profile.db.flag("suggest", true) {
            entry.set_completion(gtk::EntryCompletion::NONE);
            return;
        }
        // Keep typed text local. Build a bounded snapshot only on focus, without
        // making HTTP requests or scanning the whole history on every keystroke.
        let model = gtk::ListStore::new(&[String::static_type(), String::static_type()]);
        let mut seen = std::collections::HashSet::new();
        for list in [List::Bookmarks, List::History] {
            if list == List::History && !self.profile.db.flag("history", true) {
                continue;
            }
            if let Ok(items) = self.profile.db.pages(list, "", 150) {
                for (url, title) in items {
                    if data::reusable_url(&url).is_some() && seen.insert(url.clone()) {
                        let name = format!(
                            "{}    {}",
                            crate::files::clean(&title, 50),
                            crate::files::clean(&url, 100)
                        );
                        model.insert_with_values(None, &[(0, &name), (1, &url)]);
                    }
                }
            }
        }
        let completion = gtk::EntryCompletion::new();
        completion.set_model(Some(&model));
        completion.set_text_column(0);
        completion.set_minimum_key_length(2);
        completion.set_match_func(move |_, query, iter| {
            model
                .value(iter, 0)
                .get::<String>()
                .is_ok_and(|s| s.to_lowercase().contains(query))
        });
        completion.connect_match_selected(
            clone!(@weak self as b => @default-return glib::Propagation::Proceed, move |_, model, iter| {
                if let Ok(url) = model.value(iter, 1).get::<String>() {
                    b.navigate(&url);
                }
                glib::Propagation::Stop
            }),
        );
        entry.set_completion(Some(&completion));
    }
    pub(super) fn bookmark_bar(self: &Rc<Self>) {
        let area = &self.location.bookmarks;
        ui::clear(area);
        if !self.profile.db.flag("bookmarks_bar", false) {
            area.hide();
            return;
        }
        let links = gtk::Box::new(Horizontal, 3);
        let viewport = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        viewport.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        viewport.add(&links);
        let mut folders = std::collections::HashMap::<String, gtk::Menu>::new();
        for (url, title, folder) in self.profile.db.toolbar().unwrap_or_default() {
            let name = if title.is_empty() { url.clone() } else { title };
            if !folder.is_empty() {
                let menu = folders.entry(folder.clone()).or_insert_with(|| {
                    let choose = gtk::MenuButton::new();
                    let line = gtk::Box::new(Horizontal, 6);
                    line.add(&ui::symbol("folder", 16));
                    line.add(&ui::label(&crate::files::clean(&folder, 24), "small"));
                    choose.set_tooltip_text(Some(&folder));
                    choose.add(&line);
                    let menu = gtk::Menu::new();
                    self.style_popup(&menu);
                    choose.set_popup(Some(&menu));
                    links.add(&choose);
                    menu
                });
                let item = gtk::MenuItem::with_label(&crate::files::clean(&name, 65));
                item.connect_activate(clone!(@weak self as b => move |_| b.navigate(&url)));
                menu.append(&item);
                item.show();
            } else if links.children().len() < 15 {
                let link = Button::with_label(&crate::files::clean(&name, 20));
                link.set_tooltip_text(Some(&url));
                link.connect_clicked(clone!(@weak self as b => move |_| b.navigate(&url)));
                links.add(&link);
            }
        }
        if links.children().is_empty() {
            links.add(&ui::label("Use Ctrl+D to add a bookmark.", "muted"));
        }
        area.pack_start(&viewport, true, true, 0);
        let all = Button::with_label("All bookmarks");
        all.set_action_name(Some("win.bookmarks"));
        area.add(&all);
        for child in area.children() {
            child.show_all();
        }
        area.show();
    }

    pub fn refresh(&self) {
        self.sync_location(false);
    }
    pub(super) fn sync_location(&self, force: bool) {
        if self.location.capture.is_visible() {
            self.capture_status();
        }
        let Some(tab) = self.active() else {
            return;
        };
        let url = if tab.is_new() {
            String::new()
        } else {
            tab.url()
        };
        let loc = &self.location;
        if let Some(panel) = self.reading.get() {
            panel.update_tab(self, &url);
        }
        let web = tab.web();
        let title = tab.label.text();
        let new_title = format!(
            "{} — Bomby{}",
            title,
            if self.profile.private() {
                " Private"
            } else {
                ""
            }
        );
        if self.window.title().as_deref() != Some(&new_title) {
            self.window.set_title(&new_title);
        }
        if force || !loc.editing.get() {
            if loc.address.text() != url.as_str() {
                loc.address.set_text(&url);
                loc.address.set_position(0);
            }
            loc.editing.set(false);
        }
        let safe = web
            .as_ref()
            .is_some_and(|w| w.tls_info().is_some_and(|(_, flags)| flags.is_empty()))
            && url.starts_with("https://");
        let online = data::web_url(&url).is_some();
        let glyph = if url.is_empty() {
            "search"
        } else if !online {
            "info"
        } else if safe {
            "site"
        } else {
            "warning"
        };
        ui::set_symbol(&loc.site, glyph, 16);
        loc.site.set_tooltip_text(Some(if url.is_empty() {
            "Search settings"
        } else {
            "Site information and settings"
        }));
        loc.back.set_sensitive(
            tab.trail.available(false) || web.as_ref().is_some_and(WebViewExt::can_go_back),
        );
        loc.forward.set_sensitive(
            tab.trail.available(true) || web.as_ref().is_some_and(WebViewExt::can_go_forward),
        );
        loc.site.set_sensitive(!tab.failed.get());
        loc.star.set_visible(online && !tab.failed.get());
        if online {
            let saved = self.profile.db.contains(List::Bookmarks, &url);
            ui::set_symbol(&loc.star, if saved { "saved" } else { "star" }, 18);
            ui::class(&loc.star, "marked", saved);
            loc.star.set_tooltip_text(Some(if saved {
                "Edit bookmark  ·  Ctrl+D"
            } else {
                "Bookmark this page  ·  Ctrl+D"
            }));
        }
        let challenge = !tab.failed.get() && data::google_challenge(&url);
        if !challenge {
            tab.challenge_dismissed.set(false);
        }
        loc.challenge
            .set_visible(challenge && !tab.challenge_dismissed.get());
        self.progress(web.as_ref());
    }
    pub(super) fn progress(&self, web: Option<&WebView>) {
        let loc = &self.location;
        let loading = web.filter(|w| w.is_loading());
        loc.progress.set_visible(loading.is_some());
        loc.progress.set_fraction(
            loading
                .map(|w| w.estimated_load_progress())
                .unwrap_or_default(),
        );
        let busy = loading.is_some();
        ui::set_symbol(&loc.reload, if busy { "close" } else { "reload" }, 19);
        loc.reload.set_tooltip_text(Some(if busy {
            "Stop loading  ·  Esc"
        } else {
            "Reload  ·  Ctrl+R"
        }));
    }
    pub(super) fn site_info(self: &Rc<Self>) {
        if self.active().is_some_and(|t| t.is_new()) {
            return self.act("search-settings");
        }
        let Some(web) = self.current() else {
            return self.act("settings");
        };
        let url = web.uri().as_deref().and_then(data::web_url);
        let Some(url) = url else {
            return;
        };
        let Some(tab) = self.active() else { return };
        let pop = self.popup(&self.location.site);
        pop.set_widget_name("site-card");
        let pages = gtk::Stack::new();
        pages.set_homogeneous(false);
        let content = gtk::Box::new(Vertical, 8);
        content.set_width_request(305);
        pages.add_named(&content, "info");
        content.set_margin(16);
        content.add(&ui::wrap(&url.origin().ascii_serialization(), "heading"));
        let valid =
            url.scheme() == "https" && web.tls_info().is_some_and(|(_, flags)| flags.is_empty());
        content.add(&ui::label(
            if valid {
                "Secure HTTPS connection"
            } else {
                "No verified HTTPS connection"
            },
            "body",
        ));
        content.add(&gtk::Separator::new(Horizontal));
        content.add(&timing::page(
            &tab,
            &web,
            &pages,
            &url.origin().ascii_serialization(),
        ));
        let data = Button::with_label("Manage site data");
        data.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
            pop.popdown();
            b.show_page("bomby://settings/sites");
        }));
        content.add(&data);
        let permissions = Button::with_label("Site permissions");
        permissions.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
            pop.popdown();
            b.show_page("bomby://settings/permissions");
        }));
        content.add(&permissions);
        let settings = Button::with_label("Privacy and site settings");
        settings.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
            pop.popdown();
            b.show_page("bomby://settings/privacy");
        }));
        content.add(&settings);
        pop.add(&pages);
        let signal = web.connect_load_changed(clone!(@weak pop=>move|_,event|{
            if event==webkit2gtk::LoadEvent::Started {pop.hide();}
        }));
        let close = web.connect_unmap(clone!(@weak pop=>move |_|pop.hide()));
        let handlers = RefCell::new(Some((signal, close)));
        pop.connect_hide(clone!(@weak web=>move |_|{
            if let Some((signal,close))=handlers.take() {
                web.disconnect(signal);
                web.disconnect(close);
            }
        }));
        ui::release_on_hide(&pop);
        pop.show_all();
        pop.popup();
    }
}
