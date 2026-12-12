use crate::{
    browser::Browser,
    data::{self, List, Store},
    extensions::Extension,
    profile::Profile,
};
use glib::clone;
use gtk::{
    prelude::*,
    Button, Dialog, Entry, Label,
    Orientation::{Horizontal, Vertical},
    ResponseType::{Accept, Apply, Cancel, Close, Help, No, Yes},
};
use std::{fs, path::PathBuf, rc::Rc};
use webkit2gtk::{FindControllerExt, WebContextExt, WebsiteDataManagerExtManual};

pub fn dialog(b: &Browser, title: &str, buttons: &[(&str, gtk::ResponseType)]) -> Dialog {
    let d = Dialog::with_buttons(
        Some(title),
        Some(&b.window),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        buttons,
    );
    if let Some(button) = d
        .widget_for_response(Accept)
        .or_else(|| d.widget_for_response(Close))
    {
        button.style_context().add_class("suggested-action");
    }
    d.content_area().set_margin(20);
    d.content_area().set_spacing(10);
    d.set_default_size(420, -1);
    d
}
pub fn toggle(area: &gtk::Box, text: &str, value: bool) -> gtk::Switch {
    let row = gtk::Box::new(Horizontal, 24);
    let label = Label::new(Some(text));
    label.set_xalign(0.);
    let switch = gtk::Switch::new();
    switch.set_active(value);
    switch.set_valign(gtk::Align::Center);
    switch.set_tooltip_text(Some(text));
    row.pack_start(&label, true, true, 0);
    row.pack_end(&switch, false, false, 0);
    area.add(&row);
    switch
}
fn heading(area: &gtk::Box, text: &str) {
    let label = Label::new(Some(text));
    label.set_xalign(0.);
    label.style_context().add_class("heading");
    area.add(&label);
}
fn choose(b: &Browser, title: &str, folder: bool) -> Option<PathBuf> {
    let d = gtk::FileChooserDialog::with_buttons(
        Some(title),
        Some(&b.window),
        if folder {
            gtk::FileChooserAction::SelectFolder
        } else {
            gtk::FileChooserAction::Open
        },
        &[("Cancel", Cancel), ("Open", Accept)],
    );
    let result = if d.run() == Accept {
        d.filename()
    } else {
        None
    };
    d.close();
    result
}
pub fn confirm(b: &Browser, message: &str) -> bool {
    let d = gtk::MessageDialog::new(
        Some(&b.window),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Question,
        gtk::ButtonsType::OkCancel,
        message,
    );
    let response = d.run();
    d.close();
    response == gtk::ResponseType::Ok
}
pub fn profiles(b: &Rc<Browser>) {
    let d = dialog(
        b,
        "Open profile",
        &[("Cancel", Cancel), ("Open in new window", Accept)],
    );
    let entry = Entry::new();
    entry.set_placeholder_text(Some("New or existing profile name"));
    entry.set_activates_default(true);
    d.set_default_response(Accept);
    let list = gtk::ComboBoxText::new();
    if let Ok(dirs) = fs::read_dir(data::root()) {
        let mut names: Vec<_> = dirs
            .flatten()
            .filter(|d| d.path().join("browser.sqlite").is_file())
            .filter_map(|d| d.file_name().into_string().ok())
            .collect();
        names.sort();
        for name in names {
            list.append_text(&name)
        }
    }
    list.connect_changed(
        clone!(@weak entry =>move|c|if let Some(name)=c.active_text(){entry.set_text(&name)}),
    );
    d.content_area().add(&list);
    d.content_area().add(&entry);
    d.show_all();
    entry.grab_focus();
    let response = d.run();
    d.close();
    if response == Accept {
        match Profile::open(entry.text().trim(), false) {
            Ok(profile) => Browser::open(&b.window.application().unwrap(), profile, vec![], None),
            Err(e) => b.notify(&e.to_string()),
        }
    }
}
pub fn import(b: &Rc<Browser>) {
    let Some(dir) = b.profile.dir.clone() else {
        return b.notify("Open a regular profile to import browser data.");
    };
    let d = dialog(
        b,
        "Import from Chrome",
        &[
            ("Cancel", Cancel),
            ("Open Google Takeout", Help),
            ("Choose file…", Accept),
        ],
    );
    let text=Label::new(Some("Choose a Chrome bookmarks HTML export, a Bookmarks JSON file or a Google Takeout Browser History JSON file. Extract ZIPs first.\n\nOnly HTTP and HTTPS links will be added to this profile. Existing URLs are skipped."));
    text.set_line_wrap(true);
    text.set_max_width_chars(55);
    d.content_area().add(&text);
    d.show_all();
    let response = d.run();
    d.close();
    if response == Help {
        return b.new_tab(Some("https://takeout.google.com/"));
    }
    if response != Accept {
        return;
    }
    let Some(path) = choose(b, "Choose a bookmark or history export", false) else {
        return;
    };
    b.notify("Importing…");
    glib::MainContext::default().spawn_local(clone!(@strong b =>async move{
        let result=gio::spawn_blocking(move||->anyhow::Result<_>{
            anyhow::ensure!(path.is_file() && path.metadata()?.len()<=128*1024*1024,"Select a regular file up to 128 MiB.");
            Store::open(Some(&dir))?.import(&fs::read_to_string(path)?)
        }).await;
        match result{
            Ok(Ok((list,count)))=>{b.refresh();b.notify(&format!("Added {count} new links to {}.",list.title()));}
            Ok(Err(e))=>b.notify(&format!("Import failed: {e}")),
            Err(_)=>b.notify("Import worker stopped."),
        }
    }));
}
pub fn library(b: &Rc<Browser>, list: List) {
    let d = dialog(b, list.title(), &[("Close", Close)]);
    d.set_default_size(640, 500);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Search titles and addresses"));
    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    let rows = gtk::Box::new(Vertical, 3);
    scroll.add(&rows);
    d.content_area().add(&search);
    d.content_area().pack_start(&scroll, true, true, 0);
    if list == List::History {
        let clear = Button::with_label("Clear browsing history");
        clear.connect_clicked(clone!(@weak b,@weak rows =>move|_|{
            if confirm(&b,"Delete this profile’s history?"){
                if let Err(e)=b.profile.db.remove(list,None){return b.notify(&e.to_string())}
                for row in rows.children(){rows.remove(&row)}
            }
        }));
        d.content_area().add(&clear);
    }
    let render = clone!(@weak b,@weak rows,@weak d =>move|query:&str|{
        for row in rows.children(){rows.remove(&row)}
        let items=match b.profile.db.pages(list,query,200){Ok(items)=>items,Err(e)=>return b.notify(&e.to_string())};
        if items.is_empty(){
            let empty=Label::new(Some(if !query.is_empty(){"No matching pages"}else if list==List::History{"Your browsing history is empty."}else{"Press Ctrl+D on a page to add a bookmark."}));
            empty.set_margin_top(32);
            rows.add(&empty);
        }
        for (url,title) in items{
            let row=gtk::Box::new(Horizontal,4);
            let open=Button::new();
            let label=Label::new(Some(&format!("{title}\n{url}")));
            label.set_xalign(0.);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            open.add(&label);
            open.set_tooltip_text(Some(&url));
            open.connect_clicked(clone!(@weak b,@weak d,@strong url=>move|_|{d.response(Close);b.new_tab(Some(&url));}));
            let delete=Button::from_icon_name(Some("edit-delete-symbolic"),gtk::IconSize::Menu);
            delete.set_tooltip_text(Some("Remove"));
            delete.connect_clicked(clone!(@weak b,@weak rows,@weak row=>move|_|{
                if let Err(e)=b.profile.db.remove(list,Some(&url)){return b.notify(&e.to_string())}
                rows.remove(&row);
                b.refresh();
            }));
            row.pack_start(&open,true,true,0);row.add(&delete);rows.add(&row);
        }
        rows.show_all();
    });
    render("");
    search.connect_search_changed(move |entry| render(&entry.text()));
    d.show_all();
    d.run();
    d.close();
}
pub fn settings(b: &Rc<Browser>) {
    let d = dialog(b, "Settings", &[]);
    d.set_default_size(488, -1);
    let stack = gtk::Stack::new();
    let nav = gtk::StackSwitcher::new();
    nav.set_stack(Some(&stack));
    nav.set_halign(gtk::Align::Center);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(140);
    let area = gtk::Box::new(Vertical, 12);
    let sites = gtk::Box::new(Vertical, 12);
    for (pane, title) in [(&area, "General"), (&sites, "Privacy and websites")] {
        pane.set_widget_name("preferences");
        stack.add_titled(pane, title, title);
    }
    d.content_area().add(&nav);
    d.content_area().pack_start(&stack, true, true, 6);
    let db = &b.profile.db;
    heading(&area, "Search and typing");
    let combo = gtk::ComboBoxText::new();
    for (name, _) in data::ENGINES {
        combo.append(Some(name), name)
    }
    combo.set_active_id(Some(&db.get("search", "Google")));
    combo.connect_changed(clone!(@weak b =>move |c|if let Some(id)=c.active_id(){
        if let Err(e)=b.profile.db.set("search",&id){b.notify(&e.to_string())}
    }));
    area.add(&combo);
    let mut group = &area;
    for (key, name, default) in [
        ("spell", "Check spelling", true),
        ("", "Performance", false),
        ("compact", "Limit page caching to save memory", true),
        ("preload", "Preload the web engine at startup", false),
        ("gpu", "Use hardware acceleration when available", true),
        ("smooth", "Smooth scrolling", true),
        ("", "Privacy", false),
        ("history", "Save browsing history", true),
        ("third", "Block third-party cookies", true),
        ("itp", "Limit cross-site tracking", true),
        ("", "Website features", false),
        ("gesture", "Require a click to play media", true),
        ("js", "Enable JavaScript", true),
        ("webgl", "Enable WebGL", true),
        ("images", "Load images", true),
    ] {
        if key.is_empty() {
            if name == "Privacy" {
                group = &sites;
            }
            heading(group, name);
            continue;
        }
        if b.profile.private() && matches!(key, "history" | "preload") {
            continue;
        }
        let check = toggle(group, name, db.flag(key, default));
        check.connect_active_notify(clone!(@weak b =>move|check|{
            if let Err(e)=b.profile.db.set(key,if check.is_active(){"1"}else{"0"}){return b.notify(&e.to_string())}
            b.profile.refresh();
        }));
    }
    d.add_button("Clear site data", Apply);
    if !b.profile.private() {
        d.add_button("Make default", Accept);
    }
    d.add_button("Done", Close)
        .style_context()
        .add_class("suggested-action");
    d.show_all();
    let response = d.run();
    d.close();
    if response == Apply
        && confirm(
            b,
            "Clear cookies, cache and website storage for this profile? You will be signed out.",
        )
    {
        if let Some(manager) = b.profile.engine().context.website_data_manager() {
            let weak = glib::SendWeakRef::from(b.notice.downgrade());
            manager.clear(
                webkit2gtk::WebsiteDataTypes::ALL,
                glib::TimeSpan(0),
                gio::Cancellable::NONE,
                move |result| {
                    glib::idle_add_once(move || {
                        if let Some(label) = weak.upgrade() {
                            label.set_text(if result.is_ok() {
                                "Site data cleared."
                            } else {
                                "Could not clear site data."
                            });
                            label.show();
                        }
                    });
                },
            );
        }
    } else if response == Accept {
        match std::process::Command::new("xdg-settings")
            .args([
                "set",
                "default-web-browser",
                "io.github.bomby.Browser.desktop",
            ])
            .status()
        {
            Ok(s) if s.success() => b.notify("Default browser updated."),
            _ => b.notify(
                "Install the desktop entry first, then select Bomby in your system settings.",
            ),
        }
    }
}
pub fn extensions(b: &Rc<Browser>) {
    if b.profile.private() {
        return b.notify("Extensions are disabled in private windows.");
    }
    let d = dialog(
        b,
        "Extensions",
        &[("Done", Close), ("Load unpacked…", Accept)],
    );
    let area = d.content_area();
    area.add(&Label::new(Some("Manifest V3  ·  Site-specific content scripts and CSS\nReload affected pages after changes.")));
    let db = &b.profile.db;
    let entries = (|| -> rusqlite::Result<Vec<(String, bool)>> {
        let mut stmt =
            db.0.prepare("SELECT name,enabled FROM extensions ORDER BY name")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    })();
    let items = match entries {
        Ok(items) => items,
        Err(e) => return b.notify(&e.to_string()),
    };
    for (name, enabled) in items {
        let row = gtk::Box::new(Horizontal, 6);
        let check = gtk::CheckButton::with_label(&name);
        check.set_active(enabled);
        check.connect_toggled(clone!(@weak b,@strong name=>move|c|{
            if let Err(e)=b.profile.db.0.execute("UPDATE extensions SET enabled=? WHERE name=?",rusqlite::params![c.is_active(),name]){b.notify(&e.to_string())}
        }));
        let remove = Button::with_label("Remove");
        remove.connect_clicked(clone!(@weak b,@weak row,@weak area=>move|_|{
            if let Err(e)=b.profile.db.0.execute("DELETE FROM extensions WHERE name=?",[&name]){return b.notify(&e.to_string())}
            area.remove(&row);
        }));
        row.pack_start(&check, true, true, 0);
        row.add(&remove);
        area.add(&row);
    }
    d.show_all();
    let response = d.run();
    d.close();
    if response == Accept {
        if let Some(folder) = choose(b, "Open extension directory", true) {
            match Extension::load(&folder){
                Ok(ext)=>if confirm(b,&format!("Allow {} to read and change pages on these sites? Only install code you trust.\n\n{}",ext.name,ext.matches.join("\n"))){
                    if let Err(e)=ext.install(db){b.notify(&e.to_string())}else{b.notify("Installed. Reload affected pages.")}
                },
                Err(e)=>b.notify(&e.to_string())
            }
        }
    }
    if let Err(e) = Extension::apply(db, &b.profile.engine().content) {
        b.notify(&e.to_string())
    }
}
pub fn find(b: &Browser, c: webkit2gtk::FindController) {
    let d = dialog(
        b,
        "Find in page",
        &[("Previous", No), ("Next", Yes), ("Close", Close)],
    );
    let entry = Entry::new();
    d.set_default_response(Yes);
    entry.set_activates_default(true);
    entry.connect_changed(clone!(@weak c =>move|e|{
        if e.text().is_empty(){c.search_finish()}else{c.search(&e.text(),(webkit2gtk::FindOptions::CASE_INSENSITIVE|webkit2gtk::FindOptions::WRAP_AROUND).bits(),10000)}
    }));
    d.content_area().add(&entry);
    d.show_all();
    loop {
        match d.run() {
            Yes => c.search_next(),
            No => c.search_previous(),
            _ => break,
        }
    }
    c.search_finish();
    d.close();
}
