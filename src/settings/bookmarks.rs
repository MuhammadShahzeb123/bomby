use super::*;
use crate::bookmarks::{self, Bookmark};
use gtk::ResponseType::{Accept, Cancel, Reject};

fn field(area: &gtk::Box, label: &str, value: &str) -> Entry {
    area.add(&ui::label(label, "setting-label"));
    let entry = Entry::new();
    entry.set_text(value);
    entry.set_activates_default(true);
    ui::accessible_name(&entry, label);
    area.add(&entry);
    entry
}

pub(crate) fn edit(b: &Rc<Browser>, url: Option<&str>) -> bool {
    let db = &b.profile.db;
    let old = match url.map(|url| Bookmark::load(db, url)).transpose() {
        Ok(item) => item,
        Err(e) => {
            b.notify(&e.to_string());
            return false;
        }
    };
    let adding = old.is_none();
    let mut buttons = vec![("Cancel", Cancel), ("Save", Accept)];
    if !adding {
        buttons.insert(0, ("Remove", Reject));
    }
    let dlg = dialogs::dialog(
        b,
        if adding {
            "Add bookmark"
        } else {
            "Edit bookmark"
        },
        &buttons,
    );
    dlg.set_default_response(Accept);
    dlg.set_default_size(488, -1);
    let area = dlg.content_area();
    let bookmark = old.clone().unwrap_or_else(|| Bookmark {
        url: String::new(),
        name: String::new(),
        folders: vec![(String::new(), true)],
    });
    let title = field(&area, "Bookmark name", &bookmark.name);
    title.set_max_length(512);
    let address = field(&area, "Web address", &bookmark.url);
    address.set_input_purpose(gtk::InputPurpose::Url);
    address.set_placeholder_text(Some("https://example.org/"));
    let multiple = bookmark.folders.len() > 1;
    area.add(&ui::label(
        if multiple { "Folders" } else { "Folder" },
        "setting-label",
    ));
    let entries = gtk::Box::new(Vertical, 8);
    let mut paths = Vec::new();
    let folders = gtk::ListStore::new(&[String::static_type()]);
    if let Ok(mut query)=db.0.prepare("SELECT DISTINCT folder FROM bookmark_paths WHERE folder<>'' ORDER BY folder COLLATE NOCASE LIMIT 500") {
        if let Ok(results)=query.query_map([],|row|row.get::<_,String>(0)) {
            for path in results.flatten() {
                folders.insert_with_values(None,&[(0,&path)]);
            }
        }
    }
    // A heavily duplicated link must not create thousands of widgets.
    // Always retain any remaining placements when saving the edited rows.
    for (index, (folder, bar)) in bookmark.folders.iter().take(32).enumerate() {
        let row = gtk::Box::new(Horizontal, 12);
        let name = Entry::new();
        name.set_text(folder);
        ui::accessible_name(&name, &format!("Bookmark folder {}", index + 1));
        name.set_width_chars(12);
        name.set_placeholder_text(Some("No folder"));
        name.set_activates_default(true);
        let completion = gtk::EntryCompletion::new();
        completion.set_model(Some(&folders));
        completion.set_text_column(0);
        name.set_completion(Some(&completion));
        row.pack_start(&name, true, true, 0);
        let toolbar = gtk::CheckButton::with_label("Bookmarks bar");
        toolbar.set_active(*bar);
        row.add(&toolbar);
        entries.add(&row);
        paths.push((name, toolbar));
    }
    if bookmark.folders.len() > 32 {
        entries.add(&ui::wrap(
            "Other folder locations will stay unchanged.",
            "muted",
        ));
    }
    let scroll = ui::scroll(&entries);
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_height(156);
    area.add(&scroll);
    if multiple {
        area.add(&ui::wrap(
            "Name and address apply to every copy. Removing this bookmark removes all its copies.",
            "muted",
        ));
    }
    let error = ui::wrap("", "muted");
    error.set_no_show_all(true);
    area.add(&error);
    dlg.show_all();
    title.grab_focus();
    title.select_region(0, -1);
    let changed = loop {
        let result = match dlg.run() {
            Accept => {
                let mut value = bookmark.clone();
                value.name = title.text().into();
                value.url = address.text().into();
                for (location, (folder, bar)) in value.folders.iter_mut().zip(&paths) {
                    *location = (folder.text().into(), bar.is_active());
                }
                value.save(db, old.as_ref())
            }
            Reject if !adding => db.remove(data::List::Bookmarks, Some(&bookmark.url)),
            _ => break false,
        };
        match result {
            Ok(()) => break true,
            Err(e) => {
                error.set_text(&e.to_string());
                error.show();
            }
        }
    };
    dlg.close();
    if changed {
        b.changed("bookmarks");
    }
    changed
}

pub(super) fn export(b: &Rc<Browser>) {
    let Some(dir) = b.profile.dir.clone() else {
        return;
    };
    let dialog = gtk::FileChooserDialog::with_buttons(
        Some("Export bookmarks"),
        Some(&b.window),
        gtk::FileChooserAction::Save,
        &[("Cancel", Cancel), ("Save", Accept)],
    );
    dialog.set_current_name("Bookmarks.html");
    dialog.set_local_only(true);
    dialog.set_do_overwrite_confirmation(true);
    let folder = crate::downloads::directory(&b.profile.db);
    if folder.is_dir() {
        dialog.set_current_folder(folder);
    }
    let path = (dialog.run() == Accept)
        .then(|| dialog.filename())
        .flatten();
    dialog.close();
    let Some(path) = path else { return };
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("html") || s.eq_ignore_ascii_case("htm"))
    {
        return b.notify("Choose a filename ending in .html or .htm.");
    }
    glib::MainContext::default().spawn_local(clone!(@weak b => async move {
        match gio::spawn_blocking(move || bookmarks::export(&dir,&path)).await {
            Ok(Ok(1)) => b.notify("Exported one bookmark."),
            Ok(Ok(count)) => b.notify(&format!("Exported {count} bookmark links.")),
            Ok(Err(e)) => b.notify(&e.to_string()),
            Err(_) => b.notify("Bookmark export interrupted."),
        }
    }));
}
