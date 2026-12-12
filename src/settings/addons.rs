use super::*;
use crate::{
    chrome,
    extensions::{self, Extension},
};
use std::cell::Cell;

fn consent(b: &Browser, ext: &Extension) -> bool {
    let dlg = dialogs::dialog(
        b,
        "Review extension access",
        &[
            ("Cancel", gtk::ResponseType::Cancel),
            ("Allow and enable", gtk::ResponseType::Accept),
        ],
    );
    let area = dlg.content_area();
    area.add(&ui::wrap(&ext.name, "heading"));
    area.add(&ui::wrap(
        "Review what this extension can do. Content scripts can read and change matching pages. Enable only code you trust.",
        "body",
    ));
    let text = ui::wrap(&ext.scopes(), "body");
    text.set_selectable(true);
    let scroll = ui::scroll(&text);
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_height(220);
    area.add(&scroll);
    dlg.show_all();
    let result = dlg.run();
    dlg.close();
    result == gtk::ResponseType::Accept
}

fn refresh(b: &Rc<Browser>) {
    if let Err(e) = b.profile.refresh_extensions() {
        return b.notify(&e.to_string());
    }
    b.changed("extension_pins");
    b.notify("Extension settings saved. Reload affected sites.");
}

fn details(b: &Browser) -> anyhow::Result<Vec<(Extension, bool)>> {
    let mut stmt = b
        .profile
        .db
        .0
        .prepare("SELECT contents,enabled FROM extensions ORDER BY name COLLATE NOCASE")?;
    let mut rows = stmt.query([])?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let ext: Extension = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        result.push((ext, row.get(1)?));
    }
    Ok(result)
}
fn set_enabled(b: &Browser, name: &str, active: bool) -> anyhow::Result<bool> {
    let db = &b.profile.db.0;
    let snapshot: String = db.query_row(
        "SELECT contents FROM extensions WHERE name=?",
        [name],
        |row| row.get(0),
    )?;
    if active {
        let ext: Extension = serde_json::from_str(&snapshot)?;
        anyhow::ensure!(ext.name == name, "Extension identity mismatch.");
        if !consent(b, &ext) {
            return Ok(false);
        }
    }
    // A second window can remove or replace this extension while the
    // permission dialog is open. Only enable the exact version reviewed.
    let changed = db.execute(
        "UPDATE extensions SET enabled=? WHERE name=? AND contents=?",
        rusqlite::params![active, name, snapshot],
    )?;
    anyhow::ensure!(
        changed == 1,
        "Extension changed during review. Reload the page."
    );
    Ok(true)
}

fn options(b: &Rc<Browser>, name: &str) {
    use webkit2gtk::WebViewExt;
    let view = match Extension::options_view(&b.profile, name) {
        Ok(view) => view,
        Err(error) => return b.notify(&error.to_string()),
    };
    let dialog = dialogs::dialog(
        b,
        &format!("{name} options"),
        &[("Done", gtk::ResponseType::Close)],
    );
    let (width, height) = b.window.size();
    dialog.set_default_size((width - 72).clamp(350, 720), (height - 90).clamp(260, 560));
    dialog.content_area().pack_start(&view, true, true, 0);
    view.connect_close(clone!(@weak dialog => move |_| dialog.close()));
    dialog.connect_response(|dialog, _| dialog.close());
    dialog.show_all();
}

fn installed(b: &Rc<Browser>, pane: &gtk::Box) {
    ui::clear(pane);
    let entries = match details(b) {
        Ok(items) => items,
        Err(e) => {
            pane.add(&message(&e.to_string()));
            return;
        }
    };
    if entries.is_empty() {
        group(pane).add(&message("No extensions installed. Choose a Chrome profile or a folder with a manifest.json file."));
    }
    for (ext, on) in entries {
        let group = group(pane);
        let name = ext.name.clone();
        let switch = gtk::Switch::new();
        switch.set_active(on);
        switch.set_tooltip_text(Some("Enable extension"));
        ui::accessible_name(&switch, &format!("Enable {name}"));
        let actions = gtk::Box::new(Horizontal, 12);
        switch.set_valign(gtk::Align::Center);
        if ext.has_options() {
            let edit = Button::with_label("Options");
            ui::accessible_name(&edit, &format!("Options for {name}"));
            edit.style_context().add_class("action");
            switch
                .bind_property("active", &edit, "sensitive")
                .sync_create()
                .build();
            edit.connect_clicked(clone!(@weak b, @strong name => move |_| options(&b, &name)));
            actions.add(&edit);
        }
        let remove = ui::icon("trash", 17, "Remove extension", "");
        actions.add(&remove);
        actions.add(&switch);
        let version = if ext.version.is_empty() {
            ext.features()
        } else {
            format!("Version {}  ·  {}", ext.version, ext.features())
        };
        row(&group, &name, &version, &actions);
        let access = gtk::Expander::new(Some("Site access"));
        access.set_margin_start(18);
        access.set_margin_bottom(14);
        access.add(&ui::wrap(&ext.scopes(), "muted"));
        group.add(&access);
        let saved = Cell::new(on);
        switch.connect_active_notify(clone!(@weak b, @strong name => move |s| {
            let active = s.is_active();
            if saved.get() == active {
                return;
            }
            match set_enabled(&b, &name, active) {
                Ok(true) => {
                    saved.set(active);
                    refresh(&b);
                }
                Ok(false) => s.set_active(saved.get()),
                Err(error) => {
                    s.set_active(saved.get());
                    b.notify(&error.to_string());
                }
            }
        }));
        remove.connect_clicked(clone!(@weak b, @weak pane => move |_| {
            if !dialogs::confirm(&b, "Remove extension", "Remove", &format!("Remove {name} and its local storage from this profile?")) {
                return;
            }
            if let Err(e) = b
                .profile
                .db
                .0
                .execute("DELETE FROM extensions WHERE name=?", [&name])
            {
                return b.notify(&e.to_string());
            }
            refresh(&b);
            installed(&b, &pane);
        }));
    }
    pane.show_all();
}
fn import_list(
    b: &Rc<Browser>,
    results: &gtk::Box,
    list: &gtk::Box,
    source: chrome::Source,
    trigger: &Button,
) {
    trigger.set_sensitive(false);
    ui::clear(results);
    results.add(&message("Reading installed extensions…"));
    results.show_all();
    glib::MainContext::default().spawn_local(
        clone!(@weak b, @weak results, @weak list, @weak trigger => async move {
            let response = gio::spawn_blocking(move || extensions::scan(&source.dir)).await;
            trigger.set_sensitive(true);
            ui::clear(&results);
            let entries = match response {
                Ok(Ok(items)) => items,
                Ok(Err(e)) => return b.notify(&e.to_string()),
                Err(_) => return b.notify("Could not read the selected folder."),
            };
            if entries.is_empty() {
                results.add(&message("No installed extensions found in this profile."));
            }
            for item in entries {
                let area = group(&results);
                match item.result {
                    Ok(ext) => {
                        let add = button(
                            &area,
                            &item.name,
                            &format!("{}  ·  {}", item.version, ext.features()),
                            "Add disabled",
                        );
                        add.connect_clicked(
                            clone!(@weak b, @weak list => move |btn| match ext.stage(&b.profile.db) {
                                Ok(added) => {
                                    btn.set_sensitive(false);
                                    btn.set_label(if added {
                                        "Added"
                                    } else {
                                        "Already installed"
                                    });
                                    installed(&b, &list);
                                }
                                Err(e) => b.notify(&e.to_string()),
                            }),
                        );
                    }
                    Err(e) => {
                        let reason = ui::symbol("info", 18);
                        row(&area, &item.name, &format!("Unavailable · {e}"), &reason);
                    }
                }
            }
            results.show_all();
        }),
    );
}

pub(super) fn render(b: &Rc<Browser>, pane: &gtk::Box) {
    if b.profile.private() {
        group(pane).add(&message("Extensions are disabled in private windows."));
        return;
    }
    let area = group(pane);
    let list = gtk::Box::new(Vertical, 10);
    let candidates = gtk::Box::new(Vertical, 8);
    let open = button(
        &area,
        "Load unpacked",
        "Choose a Manifest V2 or V3 folder with content scripts, styles or a local popup.",
        "Choose folder…",
    );
    open.connect_clicked(clone!(@weak b, @weak list => move |_| {
        let Some(dir) = dialogs::choose(&b, "Choose extension folder", true) else {
            return;
        };
        let ext = match Extension::load(&dir) {
            Ok(ext) => ext,
            Err(e) => return b.notify(&e.to_string()),
        };
        if consent(&b, &ext) {
            if let Err(e) = ext.install(&b.profile.db) {
                return b.notify(&e.to_string());
            }
            refresh(&b);
            installed(&b, &list);
        }
    }));
    let sources = chrome::discover();
    if !sources.is_empty() {
        let select = gtk::ComboBoxText::new();
        for src in &sources {
            select.append_text(&src.label());
        }
        select.set_active(Some(0));
        let controls = gtk::Box::new(Horizontal, 8);
        let scan = Button::with_label("Show extensions");
        scan.style_context().add_class("primary");
        controls.add(&select);
        controls.add(&scan);
        row(
            &area,
            "Load from Chrome",
            "Review installed versions.",
            &controls,
        );
        scan.connect_clicked(
            clone!(@weak select, @weak b, @weak candidates, @weak list => move |btn| {
                if let Some(src) = select.active().and_then(|i| sources.get(i as usize)) {
                    import_list(&b, &candidates, &list, src.clone(), btn);
                }
            }),
        );
    }
    let choose = button(
        &area,
        "Another Chrome profile",
        "Select a Default or Profile folder to check compatibility.",
        "Choose profile…",
    );
    choose.connect_clicked(clone!(@weak b, @weak candidates, @weak list => move |btn| {
        let Some(dir) = dialogs::choose(&b, "Select one Chrome profile folder", true) else {
            return;
        };
        match chrome::selected(&dir) {
            Ok(mut profiles) if profiles.len() == 1 => {
                import_list(&b, &candidates, &list, profiles.remove(0), btn)
            }
            Ok(_) => b.notify("Choose an individual profile folder inside User Data."),
            Err(e) => b.notify(&e.to_string()),
        }
    }));
    pane.add(&candidates);
    pane.add(&ui::wrap("Open enabled popups from the toolbar puzzle button. Bomby supports static scripts, styles, local popups and selected extension APIs. Background workers and privileged Chrome APIs are unavailable.","muted"));
    heading(pane, "In this profile");
    pane.add(&list);
    installed(b, &list);
}
pub(super) fn page(b: &Rc<Browser>, page: &gtk::Box) {
    let (header, search) = head("Extensions", "Search extensions");
    page.add(&header);
    let content = column(page);
    render(b, &content);
    search.connect_search_changed(clone!(@weak content => move |s| {
        let query = s.text().to_lowercase();
        if let Some(list) = content
            .children()
            .last()
            .and_then(|c| c.downcast_ref::<gtk::Box>())
        {
            for child in list.children() {
                let matches = query.is_empty() || contains(&child, &query);
                child.set_visible(matches);
            }
        }
    }));
}
fn contains(widget: &gtk::Widget, query: &str) -> bool {
    if let Some(label) = widget.downcast_ref::<Label>() {
        return label.text().to_lowercase().contains(query);
    }
    widget
        .downcast_ref::<gtk::Container>()
        .is_some_and(|group| group.children().iter().any(|w| contains(w, query)))
}
