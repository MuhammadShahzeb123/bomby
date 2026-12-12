//! Native browser pages. Routes are handled by the window, never by scripts
//! inside a web document.
mod addons;
mod bookmarks;
pub(crate) use bookmarks::edit as edit_bookmark;
mod library;
mod migration;
pub(crate) use migration::{check_for_visits, prefer_profile};
mod options;
mod permissions;
mod shortcuts;
mod system;
pub(crate) use shortcuts::add as add_shortcut;
mod sites;

use crate::{browser::Browser, data, dialogs, ui};
use glib::clone;
use gtk::{
    prelude::*,
    Button, Entry, Label,
    Orientation::{Horizontal, Vertical},
};
use std::rc::Rc;

struct Section {
    key: &'static str,
    title: &'static str,
    glyph: &'static str,
    terms: &'static str,
}

const fn section(
    key: &'static str,
    title: &'static str,
    glyph: &'static str,
    terms: &'static str,
) -> Section {
    Section {
        key,
        title,
        glyph,
        terms,
    }
}

const SECTIONS:&[Section]=&[
    section("profiles","Your profiles","user","Change your name, add a profile, choose the startup profile, refresh local Chrome history or open Google Accounts"),
    section("import","Import browser data","download","Chrome and Chromium profiles, bookmarks, history, settings, extensions and Google Takeout"),
    section("autofill","Autofill and passwords","key","Password manager, contact details, passkeys and desktop keyring"),
    section("privacy","Privacy and security","shield","Clear browsing data, cookies, site permissions, JavaScript, images, full screen, tracking prevention and history"),
    section("permissions","Site permissions","shield","Ask or block location, camera, microphone, notifications and embedded sign-ins"),
    section("sites","Site data","site","View, search and delete cookies, local storage, cache and service workers by website"),
    section("performance","Performance","gauge","Memory saver, automatic tab unloading, background tabs, preloading, page cache and smooth scrolling"),
    section("appearance","Appearance","paint","Color theme, light and dark mode, Liquid Glass, new tab, shortcuts, toolbar, home button, reading list and bookmarks bar"),
    section("shortcuts","New tab shortcuts","home","Add, edit and reorder custom website links on new tabs"),
    section("search","Search engine","search","Default search provider, Google, DuckDuckGo, Bing, Brave, address suggestions and CAPTCHA help"),
    section("default","Default browser","window","Use Bomby for web links"),
    section("startup","On startup","power","Restore tabs, new tab or open specific pages"),
    section("languages","Languages","globe","Preferred website language and spell checking"),
    section("downloads","Downloads","download","Download folder, location and prompts"),
    section("accessibility","Accessibility","access","Default zoom, site zoom levels, font size and text-only zoom"),
    section("system","System","system","Graphics acceleration, hardware, GPU, WebGL, system proxy, browser diagnostics, troubleshooting and page timing"),
    section("reset","Reset settings","reload","Restore original defaults"),
    section("extensions","Extensions","extensions","Load unpacked, import from Chrome, review access, enable or remove extensions"),
    section("about","About Bomby","info","Version, WebKitGTK, updates and project information"),
];

fn head(title: &str, hint: &str) -> (gtk::Box, gtk::SearchEntry) {
    let line = gtk::Box::new(Horizontal, 18);
    line.set_widget_name("page-head");
    let name = gtk::Box::new(Horizontal, 10);
    name.add(&gtk::Image::from_pixbuf(Some(&crate::home::logo(27))));
    name.add(&ui::label(title, "page-title"));
    name.set_width_request(215);
    line.add(&name);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(hint));
    ui::accessible_name(&search, hint);
    search.set_width_chars(10);
    search.set_valign(gtk::Align::Center);
    let slot = gtk::Overlay::new();
    let spacer = gtk::Box::new(Horizontal, 0);
    spacer.set_height_request(40);
    slot.add(&spacer);
    slot.add_overlay(&search);
    line.pack_start(&slot, true, true, 0);
    let sidebar = title == "Settings";
    line.connect_size_allocate(clone!(@weak search => move |_, size| {
        // Keep both edges of the search input aligned with the content column.
        // An overlay keeps these margins out of the window minimum width.
        let rail = if sidebar && size.width() >= 880 {
            242
        } else {
            0
        };
        let gutter = ((size.width() - rail - 730) / 2).max(0);
        let start = (gutter + rail - 254).max(0);
        let end = (gutter - 21).max(0);
        if search.margin_start() != start || search.margin_end() != end {
            glib::idle_add_local_once(
                clone!(@weak search => move || {
                    search.set_margin_start(start);
                    search.set_margin_end(end);
                }),
            );
        }
    }));
    (line, search)
}
fn column(parent: &gtk::Box) -> gtk::Box {
    let content = gtk::Box::new(Vertical, 16);
    content.set_widget_name("page-column");
    content.set_valign(gtk::Align::Start);
    content.set_margin_top(24);
    content.set_margin_bottom(42);
    let scroll = ui::scroll(&content);
    scroll.set_widget_name("page-scroll");
    scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::Automatic);
    scroll.connect_size_allocate(clone!(@weak content => move |_, size| {
        let margin = ((size.width() - 730) / 2).max(18);
        if content.margin_start() != margin {
            glib::idle_add_local_once(
                clone!(@weak content => move || {
                    content.set_margin_start(margin);
                    content.set_margin_end(margin);
                }),
            );
        }
    }));
    parent.pack_start(&scroll, true, true, 0);
    content
}

fn link(b: &Rc<Browser>, section: &Section) -> Button {
    let btn = Button::new();
    ui::accessible_name(&btn, section.title);
    let line = gtk::Box::new(Horizontal, 15);
    line.add(&ui::symbol(section.glyph, 18));
    let title = ui::label(section.title, "nav-text");
    title.set_no_show_all(true);
    title.show();
    line.add(&title);
    if section.key == "extensions" {
        line.pack_end(&ui::symbol("external", 15), false, false, 0);
    }
    btn.add(&line);
    let key = section.key;
    btn.connect_clicked(clone!(@weak b => move |_| {
        if key == "extensions" {
            b.act("extensions");
        } else {
            b.show_page(&format!("bomby://settings/{key}"));
        }
    }));
    btn
}
fn navigation(b: &Rc<Browser>, parent: &gtk::Box, current: &str) {
    let sidebar = gtk::Box::new(Vertical, 1);
    sidebar.set_widget_name("navigation");
    let mut rows = Vec::new();
    for section in SECTIONS {
        if matches!(section.key, "sites" | "permissions" | "shortcuts") {
            continue;
        }
        if matches!(section.key, "languages" | "extensions") {
            sidebar.add(&gtk::Separator::new(Horizontal));
        }
        let btn = link(b, section);
        if let Some(line) = btn.child().and_then(|w| w.downcast::<gtk::Box>().ok()) {
            let labels: Vec<_> = line.children().into_iter().skip(1).collect();
            for label in &labels {
                label.show();
                label.set_no_show_all(true);
            }
            rows.push((btn.clone(), section.title, labels));
        }
        ui::class(
            &btn,
            "selected",
            section.key == current
                || (section.key == "privacy" && matches!(current, "sites" | "permissions"))
                || (section.key == "appearance" && current == "shortcuts"),
        );
        sidebar.pack_start(&btn, false, false, 0);
    }
    let scroll = ui::scroll(&sidebar);
    scroll.set_widget_name("side-scroll");
    scroll.set_width_request(242);
    parent.pack_start(&scroll, false, false, 0);
    let small = std::cell::Cell::new(false);
    parent.connect_size_allocate(clone!(@weak scroll => move |_, size| {
        let compact = size.width() < 880;
        if compact != small.replace(compact) {
            glib::idle_add_local_once(
                clone!(@weak scroll, @strong rows => move || {
                    scroll.set_width_request(if compact { 68 } else { 242 });
                    for (button, title, labels) in &rows {
                        button.set_tooltip_text(compact.then_some(*title));
                        for label in labels {
                            label.set_visible(!compact);
                        }
                    }
                    ui::class(&scroll, "condensed", compact);
                }),
            );
        }
    }));
}
fn matching(query: &str) -> Vec<&'static Section> {
    let query = query.trim().to_lowercase();
    let mut matches: Vec<_> = SECTIONS
        .iter()
        .filter(|section| {
            let text = format!("{} {}", section.title, section.terms).to_lowercase();
            query.split_whitespace().all(|word| text.contains(word))
        })
        .collect();
    matches.sort_by_key(|section| {
        let title = section.title.to_lowercase();
        (!title.starts_with(&query), !title.contains(&query))
    });
    matches
}

fn search_results(b: &Rc<Browser>, pane: &gtk::Box, query: &str, current: &str) {
    ui::clear(pane);
    if query.trim().is_empty() {
        fill(b, pane, current);
        return;
    }
    pane.add(&ui::label("Search results", "section-heading"));
    let list = group(pane);
    for section in matching(query) {
        let btn = link(b, section);
        if let Some(child) = btn.child() {
            btn.remove(&child);
        }
        let arrow = ui::symbol("right", 17);
        btn.add(&line(section.title, section.terms, &arrow));
        btn.style_context().add_class("search-result");
        ui::accessible_name(&btn, section.title);
        list.add(&btn);
    }
    if list.children().is_empty() {
        list.add(&message(
            "No matching settings. Try a word like cookies, startup or zoom.",
        ));
    }
    pane.show_all();
}

pub fn focus_search(area: &impl IsA<gtk::Container>) -> bool {
    for child in area.children() {
        if let Some(field) = child.downcast_ref::<gtk::SearchEntry>() {
            field.grab_focus();
            field.select_region(0, -1);
            return true;
        }
        if let Some(group) = child.downcast_ref::<gtk::Container>() {
            if focus_search(group) {
                return true;
            }
        }
    }
    false
}

#[test]
fn settings_search_ranks_titles_before_descriptions() {
    assert_eq!(matching("Extensions")[0].key, "extensions");
    assert_eq!(matching("hardware ACCELERATION")[0].key, "system");
    assert_eq!(matching("cookies")[0].key, "privacy");
    assert_eq!(matching("import")[0].key, "import");
    assert_eq!(matching("microphone")[0].key, "permissions");
    assert_eq!(matching("diagnostics")[0].key, "system");
    assert_eq!(matching("refresh history")[0].key, "profiles");
    assert_eq!(matching("unload background tabs")[0].key, "performance");
}
fn fill(b: &Rc<Browser>, pane: &gtk::Box, key: &str) {
    if let Some(section) = SECTIONS.iter().find(|s| s.key == key) {
        pane.add(&ui::label(section.title, "section-heading"));
    }
    match key {
        "profiles" => migration::profiles(b, pane),
        "sites" => sites::render(b, pane),
        "permissions" => permissions::render(b, pane),
        "shortcuts" => shortcuts::render(b, pane),
        "import" => migration::import_page(b, pane),
        "extensions" => addons::render(b, pane),
        _ => options::render(b, pane, key),
    }
    pane.show_all();
}

pub fn build(b: &Rc<Browser>, route: &str) -> gtk::Box {
    let page = gtk::Box::new(Vertical, 0);
    page.set_widget_name("local-page");
    if matches!(route, "bookmarks" | "history" | "downloads") {
        library::render(b, &page, route);
        return page;
    }
    if route == "extensions" {
        addons::page(b, &page);
        return page;
    }
    let section = route.strip_prefix("settings/").unwrap_or("profiles");
    let key = SECTIONS
        .iter()
        .find(|s| s.key == section)
        .map(|s| s.key)
        .unwrap_or("profiles");
    let (header, search) = head("Settings", "Search settings");
    page.add(&header);
    let body = gtk::Box::new(Horizontal, 0);
    navigation(b, &body, key);
    let pane = column(&body);
    fill(b, &pane, key);
    search.connect_search_changed(clone!(@weak pane, @weak b => move |entry| {
        search_results(&b, &pane, &entry.text(), key);
    }));
    search.connect_activate(clone!(@weak b => move |entry| {
        let query = entry.text();
        if query.trim().is_empty() {
            return;
        }
        if let Some(hit) = matching(&query).first() {
            if hit.key == "extensions" {
                b.act("extensions");
            } else {
                b.show_page(&format!("bomby://settings/{}", hit.key));
            }
        }
    }));
    search.connect_stop_search(|entry| entry.set_text(""));
    page.pack_start(&body, true, true, 0);
    page
}
fn field(area: &gtk::Box, label: &str, value: &str) -> Entry {
    area.add(&ui::label(label, "setting-label"));
    let entry = Entry::new();
    entry.set_text(value);
    entry.set_activates_default(true);
    ui::accessible_name(&entry, label);
    area.add(&entry);
    entry
}

fn group(parent: &gtk::Box) -> gtk::Box {
    let area = gtk::Box::new(Vertical, 0);
    area.style_context().add_class("group");
    parent.pack_start(&area, false, false, 0);
    area
}
fn heading(pane: &gtk::Box, name: &str) {
    pane.add(&ui::label(name, "group-title"));
}
fn message(text: &str) -> Label {
    let label = ui::wrap(text, "message");
    label.set_margin(18);
    label
}
fn line(title: &str, description: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(Horizontal, 14);
    row.style_context().add_class("setting-row");
    let copy = gtk::Box::new(Vertical, 3);
    copy.set_valign(gtk::Align::Center);
    copy.add(&ui::wrap(title, "setting-label"));
    if !description.is_empty() {
        copy.add(&ui::wrap(description, "muted"));
    }
    if let Some(switch) = widget.as_ref().downcast_ref::<gtk::Switch>() {
        // Keep one keyboard stop and give the label the same mouse and
        // touch behavior as the associated switch. The targets are siblings.
        let label = gtk::EventBox::new();
        label.set_visible_window(false);
        label.add(&copy);
        use gtk::gdk::EventMask;
        label.add_events(
            EventMask::BUTTON_PRESS_MASK
                | EventMask::BUTTON_RELEASE_MASK
                | EventMask::LEAVE_NOTIFY_MASK,
        );
        let pressed = Rc::new(std::cell::Cell::new(false));
        label.connect_button_press_event(clone!(@strong pressed => move |_,event| {
            pressed.set(event.button() == 1);
            glib::Propagation::Proceed
        }));
        label.connect_leave_notify_event(clone!(@strong pressed => move |_,_| {
            pressed.set(false);
            glib::Propagation::Proceed
        }));
        label.connect_button_release_event(
            clone!(@weak switch => @default-return glib::Propagation::Proceed, move |_,event| {
                if pressed.replace(false) && event.button() == 1 && switch.is_sensitive() {
                    switch.set_active(!switch.is_active());
                }
                glib::Propagation::Proceed
            }),
        );
        row.pack_start(&label, true, true, 0);
    } else {
        row.pack_start(&copy, true, true, 0);
    }
    widget.set_valign(gtk::Align::Center);
    row.pack_end(widget, false, false, 0);
    row
}
fn row(
    parent: &gtk::Box,
    title: &str,
    description: &str,
    widget: &impl IsA<gtk::Widget>,
) -> gtk::Box {
    if !parent.children().is_empty() {
        parent.add(&gtk::Separator::new(Horizontal));
    }
    let item = line(title, description, widget);
    parent.pack_start(&item, false, false, 0);
    item
}
fn button(parent: &gtk::Box, title: &str, description: &str, action: &str) -> Button {
    let control = Button::with_label(action);
    control.style_context().add_class("action");
    row(parent, title, description, &control);
    control
}
fn toggle(
    b: &Rc<Browser>,
    area: &gtk::Box,
    key: &'static str,
    title: &str,
    description: &str,
    default: bool,
) {
    let switch = gtk::Switch::new();
    switch.set_active(b.profile.db.flag(key, default));
    switch.set_tooltip_text(Some(title));
    ui::accessible_name(&switch, title);
    row(area, title, description, &switch);
    switch.connect_active_notify(
        clone!(@weak b => move |s| b.set(key, if s.is_active() { "1" } else { "0" })),
    );
}
fn choice(
    b: &Rc<Browser>,
    area: &gtk::Box,
    key: &'static str,
    title: &str,
    default: &str,
    choices: &[(&str, &str)],
) -> gtk::ComboBoxText {
    let combo = gtk::ComboBoxText::new();
    ui::accessible_name(&combo, title);
    let value = b.profile.db.get(key, default);
    for &(id, label) in choices {
        combo.append(Some(id), label);
    }
    if !choices.iter().any(|(id, _)| *id == value) {
        combo.append(Some(&value), &value);
    }
    combo.set_active_id(Some(&value));
    combo.connect_changed(clone!(@weak b => move |c| {
        if let Some(id) = c.active_id() {
            b.set(key, &id);
        }
    }));
    row(area, title, "", &combo);
    combo
}
