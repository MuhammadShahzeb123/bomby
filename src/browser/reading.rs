//! Lazily constructed, per-window reading panel with profile-local data.
use super::*;
use crate::reading::Saved;

const PAGE: u32 = 40;
const DOCK_WIDTH: i32 = 960;

pub(super) struct Panel {
    widget: gtk::Box,
    drawer: gtk::Box,
    compact: Cell<Option<bool>>,
    items: gtk::Box,
    search: gtk::SearchEntry,
    save: Button,
    pin: Button,
    open: Cell<bool>,
    limit: Cell<u32>,
}

impl Browser {
    pub(super) fn dismiss_reading_drawer(self: &Rc<Self>) {
        if let Some(panel) = self.reading.get().filter(|p| p.is_drawer()) {
            panel.open.set(false);
            panel.fullscreen(self, self.fullscreen.get());
        }
    }

    pub(super) fn toggle_reading(self: &Rc<Self>) {
        if self.profile.private() || self.fullscreen.get() {
            return;
        }
        let panel = self.reading.get_or_init(|| Panel::create(self));
        panel.open.set(!panel.open.get());
        panel.fullscreen(self, false);
        if !panel.open.get() {
            if let Some(web) = self.current() {
                web.grab_focus();
            } else if self.active().is_some_and(|t| t.is_new()) {
                self.location.address.grab_focus();
            }
        }
    }

    pub(super) fn can_save_reading(&self, tab: &Tab) -> bool {
        !self.profile.private()
            && !tab.failed.get()
            && data::reusable_url(&tab.url())
                .is_some_and(|u| !self.profile.db.in_reading(u.as_str()))
    }

    pub(super) fn save_reading(self: &Rc<Self>, tab: &Tab) {
        if !self.can_save_reading(tab) {
            return;
        }
        let title = tab
            .web()
            .as_ref()
            .map(web::title)
            .unwrap_or_else(|| tab.label.text().to_string());
        match self.profile.db.save_reading(&tab.url(), &title, None) {
            Ok(true) => {
                self.reading_changed();
                self.notify("Added to reading list");
            }
            Ok(false) => (),
            Err(e) => self.notify(&e.to_string()),
        }
    }

    pub fn reading_changed(self: &Rc<Self>) {
        for window in Self::windows(&self.profile) {
            if let Some(panel) = window.reading.get().filter(|p| p.widget.is_visible()) {
                panel.render(&window);
            }
        }
    }
}

impl Panel {
    fn create(b: &Rc<Browser>) -> Self {
        let drawer = gtk::Box::new(Horizontal, 0);
        let dismiss = gtk::EventBox::new();
        dismiss.set_widget_name("reading-backdrop");
        dismiss.connect_button_press_event(
            clone!(@weak b => @default-return glib::Propagation::Stop, move |_, _| {
                b.toggle_reading();
                glib::Propagation::Stop
            }),
        );
        drawer.pack_start(&dismiss, true, true, 0);
        dismiss.show();
        drawer.set_no_show_all(true);
        b.overlay.add_overlay(&drawer);
        b.overlay.reorder_overlay(&b.notice, 1);
        let widget = gtk::Box::new(Vertical, 0);
        widget.set_widget_name("reading-panel");
        widget.set_width_request(264);
        let head = gtk::Box::new(Horizontal, 6);
        head.set_widget_name("reading-head");
        head.add(&ui::symbol("reading", 18));
        head.pack_start(&ui::label("Reading list", "heading"), true, true, 4);
        let pin = ui::icon("pin", 17, "Pin reading list to toolbar", "");
        pin.connect_clicked(clone!(@weak b => move |_| {
            let on = b.profile.db.flag("reading_button", false);
            b.set("reading_button", if on {"0"} else {"1"});
        }));
        head.add(&pin);
        let close = ui::icon("close", 17, "Close reading list", "win.reading");
        head.add(&close);
        widget.add(&head);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Search reading list"));
        ui::accessible_name(&search, "Search reading list");
        search.set_width_chars(10);
        search.connect_stop_search(clone!(@weak b=>move |entry| {
            if entry.text().is_empty() {
                b.toggle_reading();
            } else {
                entry.set_text("");
            }
        }));
        search.connect_search_changed(clone!(@weak b=>move |_| {
            if let Some(panel) = b.reading.get().filter(|p|p.widget.is_visible()) {
                panel.limit.set(PAGE);
                panel.render(&b);
            }
        }));
        widget.add(&search);
        let save = Button::with_label("Add current tab");
        save.set_widget_name("reading-save");
        save.connect_clicked(clone!(@weak b => move |_| if let Some(tab)=b.active(){
            b.save_reading(&tab);
        }));
        widget.add(&save);
        let items = gtk::Box::new(Vertical, 0);
        items.set_widget_name("reading-items");
        let scroll = ui::scroll(&items);
        widget.pack_start(&scroll, true, true, 0);
        widget.show_all();
        widget.set_no_show_all(true);
        // Moving the panel between containers inside GTK's allocation
        // callback would invalidate the child enumeration during layout.
        b.split
            .connect_size_allocate(clone!(@weak b=>move |_,size| {
                if b.reading.get().is_some_and(|p| p.widget.is_visible()
                    && p.compact.get() != Some(size.width() < DOCK_WIDTH)) {
                    glib::idle_add_local_once(clone!(@weak b=>move || {
                        if let Some(panel)=b.reading.get().filter(|p|p.widget.is_visible()) {
                            panel.place(&b);
                        }
                    }));
                }
            }));
        // Keep enough of the page visible when dragging the divider.
        b.split.connect_position_notify(|split| {
            let width = split.allocated_width();
            let min = (width / 2).max(610);
            if width >= DOCK_WIDTH && split.position() < min && split.child2().is_some() {
                split.set_position(min);
            }
        });
        let panel = Self {
            widget,
            drawer,
            compact: Cell::new(None),
            items,
            search,
            save,
            pin,
            open: Cell::new(false),
            limit: Cell::new(PAGE),
        };
        panel.pinned(b.profile.db.flag("reading_button", false));
        panel
    }

    pub fn is_drawer(&self) -> bool {
        self.drawer.is_visible()
    }

    fn place(&self, b: &Rc<Browser>) {
        let width = b.split.allocated_width();
        let compact = width < DOCK_WIDTH;
        if self.compact.get() != Some(compact) {
            match self.compact.replace(Some(compact)) {
                Some(true) => self.drawer.remove(&self.widget),
                Some(false) => b.split.remove(&self.widget),
                None => (),
            }
            if compact {
                self.widget.set_width_request(330);
                self.drawer.pack_end(&self.widget, false, false, 0);
            } else {
                self.widget.set_width_request(264);
                b.split.pack2(&self.widget, false, false);
                b.split.set_position(width - 340);
            }
        }
        self.drawer.set_visible(compact);
        if compact {
            self.search.grab_focus();
        }
    }

    pub fn fullscreen(&self, b: &Rc<Browser>, active: bool) {
        let show = self.open.get() && !active;
        self.widget.set_visible(show);
        ui::class(&b.location.reading, "selected", show);
        if show {
            self.place(b);
            self.render(b);
        } else {
            self.drawer.hide();
            ui::clear(&self.items);
        }
    }
    pub fn pinned(&self, pinned: bool) {
        self.pin.set_tooltip_text(Some(if pinned {
            "Unpin reading list from toolbar"
        } else {
            "Pin reading list to toolbar"
        }));
        ui::class(&self.pin, "selected", pinned);
    }

    pub fn update_tab(&self, b: &Browser, url: &str) {
        if !self.widget.is_visible() {
            return;
        }
        let address = data::reusable_url(url);
        let exists = address
            .as_ref()
            .is_some_and(|u| b.profile.db.in_reading(u.as_str()));
        self.save.set_sensitive(
            address.is_some() && !exists && b.active().is_some_and(|t| !t.failed.get()),
        );
        self.save.set_label(if exists {
            "Saved to reading list"
        } else {
            "Add current tab"
        });
    }

    fn render(&self, b: &Rc<Browser>) {
        ui::clear(&self.items);
        if let Some(tab) = b.active() {
            self.update_tab(b, &tab.url());
        }
        let query = self.search.text();
        let limit = self.limit.get();
        let entries = match b
            .profile
            .db
            .reading_items(query.trim(), limit.saturating_add(1))
        {
            Ok(items) => items,
            Err(e) => return b.notify(&e.to_string()),
        };
        if entries.is_empty() {
            let empty = ui::wrap(
                if query.trim().is_empty() {
                    "Save a page here to read later. You can also import your reading list from Google Takeout."
                } else {
                    "No saved pages match your search."
                },
                "muted",
            );
            empty.set_max_width_chars(29);
            empty.set_margin(12);
            self.items.add(&empty);
            if query.trim().is_empty() {
                let import = Button::with_label("Import browser data");
                import.connect_clicked(clone!(@weak b=>move |_| {
                    b.toggle_reading();
                    b.act("import");
                }));
                self.items.add(&import);
            }
        }
        let more = entries.len() > limit as usize;
        let mut group = None;
        for entry in entries.into_iter().take(limit as usize) {
            if group != Some(entry.is_read) {
                group = Some(entry.is_read);
                self.items.add(&ui::label(
                    if entry.is_read { "Read" } else { "Unread" },
                    "reading-group",
                ));
            }
            self.items.add(&row(b, entry));
        }
        if more {
            let next = Button::with_label("Show more");
            next.connect_clicked(clone!(@weak b=>move |_| if let Some(panel)=b.reading.get(){
                panel.limit.set(limit.saturating_add(PAGE));
                panel.render(&b);
            }));
            self.items.add(&next);
        }
        self.items.show_all();
    }
}

fn row(b: &Rc<Browser>, item: Saved) -> gtk::Box {
    let line = gtk::Box::new(Horizontal, 2);
    let Saved {
        url,
        title,
        is_read,
    } = item;
    let host = data::web_url(&url)
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    let open = Button::new();
    open.style_context().add_class("article");
    let summary = gtk::Box::new(Vertical, 3);
    let title = if title.is_empty() { &url } else { &title };
    ui::accessible_name(&open, &format!("Open saved page · {title}"));
    for (text, style) in [(title.as_str(), "reading-title"), (host.as_str(), "muted")] {
        let label = ui::label(text, style);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_single_line_mode(true);
        label.set_max_width_chars(24);
        summary.add(&label);
    }
    open.add(&summary);
    open.set_tooltip_text(Some(&url));
    open.connect_clicked(clone!(@weak b, @strong url=>move |_| {
        if data::reusable_url(&url).is_none() {return;}
        if let Err(e)=b.profile.db.mark_reading(&url,true) {
            return b.notify(&e.to_string());
        }
        b.new_tab(Some(&url));
        b.reading_changed();
    }));
    line.pack_start(&open, true, true, 0);
    let action = if is_read {
        "Mark as unread"
    } else {
        "Mark as read"
    };
    let toggle = ui::icon(if is_read { "undo" } else { "check" }, 16, action, "");
    ui::accessible_name(&toggle, &format!("{action} · {title}"));
    toggle.connect_clicked(clone!(@weak b,@strong url=>move |_| {
        match b.profile.db.mark_reading(&url,!is_read) {
            Ok(())=>b.reading_changed(),
            Err(e)=>b.notify(&e.to_string()),
        }
    }));
    line.add(&toggle);
    let remove = ui::icon("close", 15, "Remove from reading list", "");
    ui::accessible_name(&remove, &format!("Remove saved page · {title}"));
    remove.connect_clicked(clone!(@weak b=>move |_| {
        if dialogs::confirm(&b,"Remove from reading list","Remove","Remove this page from your reading list?") {
            match b.profile.db.remove_reading(&url) {
                Ok(())=>b.reading_changed(),
                Err(e)=>b.notify(&e.to_string()),
            }
        }
    }));
    line.add(&remove);
    line
}
