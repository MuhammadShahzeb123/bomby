use super::*;
use gtk::gdk;

pub(super) struct Strip {
    pub search: Button,
    row: gtk::Box,
    viewport: gtk::ScrolledWindow,
}

impl Strip {
    pub fn new(window: &ApplicationWindow) -> Self {
        let header = gtk::Box::new(Horizontal, 0);
        header.set_widget_name("strip");
        let search = ui::icon(
            "chevron",
            17,
            "Search tabs  ·  Ctrl+Shift+A",
            "win.tab-search",
        );
        search.set_widget_name("tab-search");
        search.show_all();
        search.set_no_show_all(true);
        let row = gtk::Box::new(Horizontal, 0);
        row.set_widget_name("tab-row");
        let viewport = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        viewport.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        viewport.set_propagate_natural_width(true);
        viewport.set_min_content_width(54);
        viewport.add(&row);
        let plus = ui::icon("plus", 20, "New tab  ·  Ctrl+T", "win.new");
        plus.set_widget_name("new-tab");
        header.add(&search);
        header.pack_start(&viewport, false, false, 0);
        header.add(&plus);
        // Space after + is part of the native titlebar, including double-click
        // maximize, window-manager menu and drag-to-move.
        let handle = gtk::Box::new(Horizontal, 0);
        handle.set_width_request(24);
        header.pack_start(&handle, true, true, 0);
        let min = ui::icon("minimize", 18, "Minimize", "win.minimize");
        let max = ui::icon("maximize", 16, "Maximize", "win.maximize");
        let close = ui::icon(
            "close",
            18,
            "Close window  ·  Ctrl+Shift+W",
            "win.close-window",
        );
        close.style_context().add_class("danger");
        window.connect_is_maximized_notify(clone!(@weak max => move |w| {
            let restore = w.is_maximized();
            ui::set_symbol(&max, if restore { "restore" } else { "maximize" }, 16);
            max.set_tooltip_text(Some(if restore { "Restore" } else { "Maximize" }));
        }));
        for control in [&min, &max, &close] {
            control.style_context().add_class("window-control");
            header.pack_end(control, false, false, 0);
        }
        // End-packed widgets are allocated starting at the outer edge.
        header.reorder_child(&close, 4);
        header.reorder_child(&max, 5);
        header.reorder_child(&min, 6);
        header.show_all();
        window.set_titlebar(Some(&header));
        Self {
            search,
            row,
            viewport,
        }
    }
}

pub(super) struct Tab {
    pub body: gtk::Box,
    tag: gtk::Box,
    select: Button,
    close: Button,
    pub label: Label,
    glyph: gtk::Box,
    spinner: gtk::Spinner,
    pub sound: Button,
    pub local: RefCell<String>,
    pub pending: RefCell<Option<navigation::Pending>>,
    pub content: RefCell<Option<WebView>>,
    pub metrics: Cell<timing::Load>,
    pub failed: Cell<bool>,
    pub retry: RefCell<Option<String>>,
    pub trail: navigation::Trail,
    pub challenge_dismissed: Cell<bool>,
    pub pinned: Cell<bool>,
    pub activity: memory::Activity,
    drag: gtk::GestureDrag,
}

impl Tab {
    fn new() -> Rc<Self> {
        let body = gtk::Box::new(Vertical, 0);
        let tag = gtk::Box::new(Horizontal, 0);
        tag.style_context().add_class("tab");
        let select = Button::new();
        select.set_focus_on_click(false);
        select.style_context().add_class("select");
        let line = gtk::Box::new(Horizontal, 9);
        let label = ui::label("New tab", "tab-title");
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(1);
        let close = ui::icon("close", 15, "Close tab  ·  Ctrl+W", "");
        close.style_context().add_class("tab-end");
        let sound = ui::icon("sound", 16, "Mute tab", "");
        sound.style_context().add_class("tab-audio");
        sound.show_all();
        sound.set_no_show_all(true);
        sound.hide();
        let glyph = gtk::Box::new(Horizontal, 0);
        glyph.set_size_request(16, 16);
        glyph.set_valign(gtk::Align::Center);
        let spinner = gtk::Spinner::new();
        spinner.set_size_request(16, 16);
        spinner.set_no_show_all(true);
        line.add(&glyph);
        line.add(&spinner);
        line.pack_start(&label, true, true, 0);
        select.add(&line);
        tag.pack_start(&select, true, true, 0);
        tag.add(&sound);
        tag.add(&close);
        tag.show_all();
        glyph.set_no_show_all(true);
        close.set_no_show_all(true);
        label.set_no_show_all(true);
        body.show();
        Rc::new(Self {
            body,
            tag,
            drag: gtk::GestureDrag::new(&select),
            select,
            close,
            label,
            glyph,
            spinner,
            sound,
            local: Default::default(),
            pending: Default::default(),
            content: Default::default(),
            metrics: Default::default(),
            failed: Cell::new(false),
            retry: Default::default(),
            trail: Default::default(),
            challenge_dismissed: Cell::new(false),
            pinned: Cell::new(false),
            activity: Default::default(),
        })
    }

    pub fn icon(&self, name: &'static str) {
        ui::clear(&self.glyph);
        if name == "newtab" {
            self.glyph
                .add(&gtk::Image::from_pixbuf(Some(&crate::home::logo(16))));
        } else {
            self.glyph.add(&ui::symbol(name, 16));
        }
        for child in self.glyph.children() {
            child.show();
        }
    }
    pub fn favicon(&self, icon: &gtk::gdk_pixbuf::Pixbuf) {
        ui::clear(&self.glyph);
        let img = gtk::Image::from_pixbuf(Some(icon));
        img.show();
        self.glyph.add(&img);
    }
    pub fn set_title(&self, title: &str) {
        let s = crate::files::clean(title, 512);
        self.label.set_text(&s);
        self.select.set_tooltip_text(Some(&s));
    }
    pub fn loading(&self, loading: bool) {
        self.glyph.set_visible(!loading);
        self.spinner.set_visible(loading);
        if loading {
            self.spinner.start();
        } else {
            self.spinner.stop();
        }
    }
    pub fn web(&self) -> Option<WebView> {
        self.content.borrow().clone()
    }
    pub fn is_new(&self) -> bool {
        *self.local.borrow() == "newtab"
    }
    pub fn url(&self) -> String {
        if let Some(url) = self.retry.borrow().as_ref() {
            return url.clone();
        }
        if let Some(pending) = self.pending.borrow().as_ref() {
            return pending.url.clone();
        }
        if !self.local.borrow().is_empty() {
            return format!("bomby://{}", self.local.borrow());
        }
        self.web().and_then(|w| w.uri()).unwrap_or_default().into()
    }
    pub fn reset(&self) {
        self.activity.reset();
        self.pending.take();
        ui::class(&self.tag, "unloaded", false);
        self.retry.take();
        self.local.borrow_mut().clear();
        self.content.take();
        ui::clear(&self.body);
        self.metrics.take();
        self.failed.set(false);
        self.challenge_dismissed.set(false);
        self.sound.hide();
        self.loading(false);
    }
}

fn tab_width(available: i32, n: usize, pinned: usize) -> i32 {
    ((available - 248 - pinned as i32 * 48) / (n.saturating_sub(pinned).max(1) as i32))
        .clamp(112, 226)
}

impl Browser {
    pub(super) fn active(&self) -> Option<Rc<Tab>> {
        let body = self.stack.visible_child()?;
        self.tabs.borrow().iter().find(|t| t.body == body).cloned()
    }
    pub(super) fn is_active(&self, tab: &Tab) -> bool {
        self.stack.visible_child().as_ref() == Some(tab.body.upcast_ref())
    }
    fn index(&self, tab: &Tab) -> Option<usize> {
        self.tabs.borrow().iter().position(|t| t.body == tab.body)
    }
    pub(super) fn bind_strip(self: &Rc<Self>) {
        let last = Cell::new(0);
        self.window
            .connect_size_allocate(clone!(@weak self as b => move |_, size| {
                if last.replace(size.width()) != size.width() {
                    glib::idle_add_local_once(clone!(@weak b => move || {
                        b.fit_tabs();
                        b.fit_extension_buttons();
                    }));
                }
            }));
        self.strip.viewport.connect_scroll_event(
            clone!(@weak self as b => @default-return glib::Propagation::Proceed, move |_, event| {
                let step = match event.direction() {
                    gdk::ScrollDirection::Up | gdk::ScrollDirection::Left => -1,
                    gdk::ScrollDirection::Down | gdk::ScrollDirection::Right => 1,
                    _ => return glib::Propagation::Proceed,
                };
                b.cycle(step);
                glib::Propagation::Stop
            }),
        );
    }
    pub(super) fn fit_tabs(self: &Rc<Self>) {
        let tabs = self.tabs.borrow();
        let w = self.window.allocated_width();
        let width = tab_width(
            if w <= 1 { 1240 } else { w },
            tabs.len(),
            tabs.iter().filter(|t| t.pinned.get()).count(),
        );
        for t in tabs.iter() {
            let pinned = t.pinned.get();
            let target = if pinned { 48 } else { width };
            if t.tag.width_request() != target {
                t.tag.set_width_request(target);
            }
            t.label.set_visible(!pinned);
            t.close.set_visible(!pinned);
            ui::class(&t.tag, "pinned", pinned);
        }
        self.reveal_tab();
    }
    pub(super) fn reveal_tab(self: &Rc<Self>) {
        glib::idle_add_local_once(clone!(@weak self as b => move || {
            if let Some(t) = b.active() {
                let a = t.tag.allocation();
                let adj = b.strip.viewport.hadjustment();
                adj.clamp_page(a.x() as f64, (a.x() + a.width()) as f64);
            }
        }));
    }
    fn move_to(self: &Rc<Self>, tab: &Rc<Tab>, position: usize) {
        let Some(old) = self.index(tab) else {
            return;
        };
        let mut tabs = self.tabs.borrow_mut();
        let value = tabs.remove(old);
        let pins = tabs.iter().take_while(|t| t.pinned.get()).count();
        let pos = if tab.pinned.get() {
            position.min(pins)
        } else {
            position.clamp(pins, tabs.len())
        };
        tabs.insert(pos, value);
        drop(tabs);
        self.strip.row.reorder_child(&tab.tag, pos as i32);
        self.fit_tabs();
    }
    pub(super) fn add_tab(self: &Rc<Self>, after: Option<&Rc<Tab>>) -> Rc<Tab> {
        let tab = Tab::new();
        tab.close
            .connect_clicked(clone!(@weak self as b, @weak tab => move |_| b.close_tab(&tab)));
        tab.sound.connect_clicked(clone!(@weak tab => move |_| {
            if let Some(w) = tab.web() {
                w.set_is_muted(!w.is_muted());
            }
        }));

        tab.select
            .connect_clicked(clone!(@weak self as b, @weak tab => move |_| {
                if !b.is_active(&tab) {
                    b.activate(&tab);
                }
            }));
        tab.select.connect_button_press_event(
            clone!(@weak self as b, @weak tab => @default-return glib::Propagation::Proceed, move |_, event| {
                match event.button() {
                    2 => b.close_tab(&tab),
                    3 => b.tab_menu(&tab, event),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }),
        );
        // A tab owns its primary-button drag. Otherwise the native GTK
        // titlebar gesture moves the entire window before we can reorder.
        tab.drag
            .set_propagation_phase(gtk::PropagationPhase::Capture);
        tab.drag
            .connect_drag_begin(clone!(@weak self as b, @weak tab => move |gesture, _, _| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                b.activate(&tab);
            }));
        tab.drag
            .connect_drag_update(clone!(@weak self as b, @weak tab => move |gesture, _, _| {
                let Some(event) = gesture.last_event(gesture.current_sequence().as_ref()) else {
                    return;
                };
                let Some((x, _)) = event.root_coords() else {
                    return;
                };
                let Some(origin) = b.window.window().map(|w| w.origin().1) else {
                    return;
                };
                let Some((left, _)) = tab.tag.translate_coordinates(&b.window, 0, 0) else {
                    return;
                };
                let Some(index) = b.index(&tab) else { return };
                let width = tab.tag.allocated_width() as f64;
                let shift = ((x - f64::from(origin + left)) / width - 0.5).round() as isize;
                if shift != 0 {
                    b.move_to(&tab, index.saturating_add_signed(shift));
                }
            }));
        self.tabs.borrow_mut().push(tab.clone());
        self.strip.row.add(&tab.tag);
        self.stack.add(&tab.body);
        if let Some(index) = after.and_then(|t| self.index(t)) {
            self.move_to(&tab, index + 1);
        }
        self.fit_tabs();
        tab
    }
    pub(super) fn activate(self: &Rc<Self>, tab: &Rc<Tab>) {
        tab.activity.restart();
        self.dismiss_reading_drawer();
        if self.fullscreen.get() && !self.is_active(tab) {
            self.exit_fullscreen();
        }
        self.stack.set_visible_child(&tab.body);
        for t in self.tabs.borrow().iter() {
            ui::class(&t.tag, "active", t.body == tab.body);
        }
        if self.window.is_mapped() {
            let pending = tab.pending.take();
            if let Some(pending) = pending {
                pending.open(self, tab);
            }
        }
        self.sync_location(true);
        self.reveal_tab();
        if tab.is_new() {
            self.location.address.grab_focus();
            self.location.address.select_region(0, -1);
        } else if let Some(web) = tab.web() {
            web.grab_focus();
        } else if self.location.address.has_focus() {
            gtk::prelude::GtkWindowExt::set_focus(&self.window, gtk::Widget::NONE);
        }
    }
    pub(super) fn cycle(self: &Rc<Self>, offset: isize) {
        let Some(index) = self.active().and_then(|tab| self.index(&tab)) else {
            return;
        };
        let n = self.tabs.borrow().len() as isize;
        self.select_index((index as isize + offset).rem_euclid(n) as usize);
    }
    pub(super) fn select_index(self: &Rc<Self>, index: usize) {
        let selected = self.tabs.borrow().get(index).cloned();
        if let Some(tab) = selected {
            self.activate(&tab);
        }
    }
    pub(super) fn close_tab(self: &Rc<Self>, tab: &Rc<Tab>) {
        let Some(index) = self.index(tab) else {
            return;
        };
        let was_active = self.is_active(tab);
        if self.tabs.borrow().len() == 1 {
            // Destroying the last tab also closes its window. Preserve the
            // URL while it is still available to the startup session.
            self.save_session();
        }
        if was_active && self.fullscreen.get() {
            self.exit_fullscreen();
        }
        let url = tab.url();
        if data::internal(&url).is_some() || data::reusable_url(&url).is_some() {
            let mut closed = self.closed.borrow_mut();
            if closed.len() >= 25 {
                closed.remove(0);
            }
            closed.push(url);
        }
        self.tabs.borrow_mut().remove(index);
        self.strip.row.remove(&tab.tag);
        self.stack.remove(&tab.body);
        tab.reset();
        self.capture_status();
        let n = self.tabs.borrow().len();
        if n == 0 {
            self.window.close();
            return;
        }
        if was_active {
            self.select_index(index.min(n - 1));
        }
        self.fit_tabs();
    }
    pub(super) fn can_unload(&self, tab: &Tab) -> bool {
        use webkit2gtk::MediaCaptureState;
        !self.is_active(tab)
            && !tab.pinned.get()
            && !tab.failed.get()
            && tab.web().is_some_and(|w| {
                !w.is_loading()
                    && !w.is_playing_audio()
                    && w.camera_capture_state() == MediaCaptureState::None
                    && w.display_capture_state() == MediaCaptureState::None
                    && w.microphone_capture_state() == MediaCaptureState::None
                    && w.uri().as_deref().and_then(data::reusable_url).is_some()
            })
    }

    pub(crate) fn unload_background(&self) {
        self.unload(None);
    }

    pub(super) fn release_web_view(&self, tab: &Tab) -> bool {
        let Some(web) = tab.web() else {
            return false;
        };
        let pending = navigation::Pending::unload(tab.url(), &web);
        tab.reset();
        tab.pending.replace(Some(pending));
        ui::class(&tab.tag, "unloaded", true);
        tab.select
            .set_tooltip_text(Some(&format!("{} · Unloaded", tab.label.text())));
        true
    }

    // The manual action can include pages with user input. Show their names
    // first and recheck all of them after the modal confirmation.
    fn unload(&self, only: Option<&Rc<Tab>>) {
        let targets: Vec<_> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| only.is_none_or(|selected| Rc::ptr_eq(t, selected)) && self.can_unload(t))
            .map(|t| (t.clone(), t.url()))
            .collect();
        if targets.is_empty() {
            return self.notify("No background tabs can be unloaded right now.");
        }
        let count = targets.len();
        let title = if count == 1 {
            "Unload one tab?".to_string()
        } else {
            format!("Unload {count} tabs?")
        };
        let prompt = dialogs::dialog(
            self,
            &title,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Unload", gtk::ResponseType::Accept),
            ],
        );
        prompt.content_area().add(&ui::wrap(
            "These pages will reload when you select their tabs. Unsaved changes may be lost.",
            "body",
        ));
        let names = gtk::Box::new(Vertical, 6);
        for (tab, _) in &targets {
            let item = ui::label(&tab.label.text(), "muted");
            item.set_max_width_chars(44);
            item.set_ellipsize(gtk::pango::EllipsizeMode::End);
            names.add(&item);
        }
        let area = ui::scroll(&names);
        area.set_propagate_natural_height(true);
        area.set_max_content_height(180);
        prompt.content_area().add(&area);
        prompt.show_all();
        let response = prompt.run();
        prompt.close();
        if response != gtk::ResponseType::Accept {
            return;
        }
        let mut removed = 0;
        for (tab, url) in targets {
            if self.index(&tab).is_none() || !self.can_unload(&tab) || tab.url() != url {
                continue;
            }
            if self.release_web_view(&tab) {
                removed += 1;
            }
        }
        match removed {
            0 => self.notify("The selected tabs changed. No tabs unloaded."),
            1 => self.notify("Unloaded one tab."),
            n => self.notify(&format!("Unloaded {n} tabs.")),
        }
    }

    fn tab_menu(self: &Rc<Self>, tab: &Rc<Tab>, event: &gdk::EventButton) {
        let menu = gtk::Menu::new();
        self.style_popup(&menu);
        let pin = if tab.pinned.get() {
            "Unpin tab"
        } else {
            "Pin tab"
        };
        let muted = tab.web().is_some_and(|w| w.is_muted());
        for (text, action) in [
            ("New tab to the right", "new"),
            ("Reload", "reload"),
            ("Duplicate", "duplicate"),
            ("Add tab to reading list", "read"),
            (pin, "pin"),
            (if muted { "Unmute tab" } else { "Mute tab" }, "mute"),
            ("Unload tab", "unload"),
            ("Close tab", "close"),
            ("Close other tabs", "others"),
            ("Close tabs to the right", "right"),
            ("Reopen closed tab", "restore"),
        ] {
            if action == "read" && self.profile.private() {
                continue;
            }
            let item = gtk::MenuItem::with_label(text);
            item.set_sensitive(match action {
                "read" => self.can_save_reading(tab),
                "mute" => tab.web().is_some(),
                "unload" => self.can_unload(tab),
                "reload" => tab.web().is_some() || tab.retry.borrow().is_some(),
                "restore" => !self.closed.borrow().is_empty(),
                _ => true,
            });
            item.connect_activate(clone!(@weak self as b, @weak tab => move |_| match action {
                "new" | "duplicate" => {
                    let other = b.add_tab(Some(&tab));
                    if action == "new" {
                        b.render_local(&other, "newtab");
                    } else {
                        b.render(&other, &tab.url());
                    }
                    b.activate(&other);
                }
                "pin" => {
                    tab.activity.restart();
                    tab.pinned.set(!tab.pinned.get());
                    b.move_to(&tab, 0);
                }
                "close" => b.close_tab(&tab),
                "read" => b.save_reading(&tab),
                "unload" => b.unload(Some(&tab)),
                "restore" => b.act("restore"),
                "mute" => {
                    if let Some(w) = tab.web() {
                        w.set_is_muted(!w.is_muted());
                    }
                }
                "reload" => {
                    if let Some(w) = tab.web() {
                        w.reload();
                    } else if tab.failed.get() {
                        b.render(&tab, &tab.url());
                    }
                }
                _ => {
                    let tabs = b.tabs.borrow().clone();
                    let from = if action == "right" {
                        b.index(&tab).unwrap_or_default() + 1
                    } else {
                        0
                    };
                    for other in tabs.into_iter().skip(from).rev() {
                        if !other.pinned.get() && other.body != tab.body {
                            b.close_tab(&other);
                        }
                    }
                }
            }));
            menu.append(&item);
        }
        menu.show_all();
        menu.popup_easy(event.button(), event.time());
    }

    pub(super) fn search_tabs(self: &Rc<Self>) {
        let anchor = if self.strip.search.is_visible() {
            &self.strip.search
        } else {
            &self.location.account
        };
        let pop = self.popup(anchor);
        pop.set_widget_name("open-tabs");
        let content = gtk::Box::new(Vertical, 9);
        content.set_margin(9);
        content.set_width_request(350);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Search open tabs"));
        ui::accessible_name(&search, "Search open tabs");
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        let mut keywords = Vec::new();
        for (index, tab) in self.tabs.borrow().iter().enumerate() {
            let line = gtk::Box::new(Horizontal, 12);
            let name = tab.label.text();
            let uri = tab.url();
            let secondary = data::web_url(&uri)
                .and_then(|u| {
                    u.host_str()
                        .map(|s| s.strip_prefix("www.").unwrap_or(s).to_owned())
                })
                .unwrap_or_else(|| {
                    if tab.is_new() {
                        format!("Tab {}", index + 1)
                    } else {
                        uri.clone()
                    }
                });
            let active = self.is_active(tab);
            let icon = if tab.pinned.get() {
                "pin"
            } else if active {
                "check"
            } else if !tab.local.borrow().is_empty() {
                "window"
            } else {
                "globe"
            };
            line.add(&ui::symbol(icon, 17));
            let titles = gtk::Box::new(Vertical, 1);
            for (txt, class) in [
                (name.as_str(), "tab-caption"),
                (secondary.as_str(), "muted"),
            ] {
                let item = ui::label(txt, class);
                item.set_ellipsize(gtk::pango::EllipsizeMode::End);
                item.set_max_width_chars(28);
                titles.add(&item);
            }
            line.pack_start(&titles, true, true, 0);
            let close = ui::icon("close", 15, "Close tab", "");
            close.set_valign(gtk::Align::Center);
            close.connect_clicked(clone!(@weak self as b, @weak tab, @weak pop => move |_| {
                pop.popdown();
                b.close_tab(&tab);
            }));
            line.add(&close);
            let row = gtk::ListBoxRow::new();
            row.add(&line);
            ui::class(&row, "current", active);
            ui::accessible_name(&row, &name);
            list.add(&row);
            keywords.push(format!("{name} {uri}").to_lowercase());
        }
        let empty = ui::label("No matching tabs", "muted");
        empty.set_margin(12);
        empty.set_xalign(0.5);
        empty.show();
        list.set_placeholder(Some(&empty));
        let scroll = ui::scroll(&list);
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height((self.window.allocated_height() - 215).clamp(115, 410));
        content.add(&search);
        content.add(&scroll);
        if !self.closed.borrow().is_empty() {
            let reopen = Button::with_label("Reopen closed tab");
            reopen.connect_clicked(clone!(@weak pop, @weak self as b => move |_| {
                pop.popdown();
                b.act("restore");
            }));
            content.add(&reopen);
        }
        pop.add(&content);
        list.connect_row_activated(clone!(@weak self as b, @weak pop => move |_, row| {
            pop.popdown();
            b.select_index(row.index() as usize);
        }));
        search.connect_changed(clone!(@weak list => move |entry| {
            let query = entry.text().trim().to_lowercase();
            for (row, key) in list.children().iter().zip(&keywords) {
                row.set_visible(key.contains(&query));
            }
        }));
        search.connect_activate(clone!(@weak list => move |_| {
            if let Some(row) = list.children().into_iter().find(WidgetExt::is_visible) {
                row.activate();
            }
        }));
        search.connect_key_press_event(
            clone!(@weak list => @default-return glib::Propagation::Proceed, move |_, event| {
                if event.keyval() == gdk::keys::constants::Down {
                    if let Some(row) = list.children().into_iter().find(WidgetExt::is_visible) {
                        row.grab_focus();
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            }),
        );
        ui::release_on_hide(&pop);
        pop.show_all();
        pop.popup();
        search.grab_focus();
    }
}

#[test]
fn tab_width_reserves_space_for_plus_and_window_buttons() {
    assert_eq!(tab_width(1200, 1, 0), 226);
    assert_eq!(tab_width(1200, 5, 0), 190);
    assert_eq!(tab_width(690, 14, 2), 112);
}
