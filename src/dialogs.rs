use crate::{
    browser::Browser,
    data::{self, Store},
    ui,
};
use glib::clone;
use gtk::{
    prelude::*,
    Dialog, Entry,
    ResponseType::{Accept, Cancel, Close, No, Yes},
};
use std::{path::PathBuf, rc::Rc};
use webkit2gtk::FindControllerExt;

pub fn dialog(b: &Browser, title: &str, buttons: &[(&str, gtk::ResponseType)]) -> Dialog {
    let d = Dialog::with_buttons(
        Some(title),
        Some(&b.window),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        buttons,
    );
    b.style_popup(&d);
    frame(&d, title, buttons);
    d.set_default_size(420, -1);
    d
}

/// Keep the same title, drag surface and controls on X11 and Wayland.
/// File pickers are owned by GTK and retain their platform layout.
pub(crate) fn frame(d: &Dialog, title: &str, buttons: &[(&str, gtk::ResponseType)]) {
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    header.set_widget_name("dialog-head");
    let heading = ui::label(title, "heading");
    heading.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let dismiss = ui::icon("close", 17, "Dismiss dialog", "");
    dismiss.connect_clicked(clone!(@weak d => move |_| d.response(gtk::ResponseType::DeleteEvent)));
    header.pack_start(&heading, true, true, 0);
    header.add(&dismiss);
    header.show_all();
    d.set_titlebar(Some(&header));
    ui::class(d, "browser-dialog", true);
    let primary = [Accept, Yes, Close]
        .into_iter()
        .find(|response| buttons.iter().any(|(_, id)| id == response));
    for &(_, response) in buttons {
        if let Some(button) = d.widget_for_response(response) {
            if let Some(area) = button.parent() {
                ui::class(&area, "dialog-actions", true);
            }
            ui::class(&button, "dialog-action", true);
            ui::class(&button, "suggested-action", Some(response) == primary);
        }
    }
    let area = d.content_area();
    area.set_margin_start(20);
    area.set_margin_end(20);
    area.set_margin_top(14);
    area.set_margin_bottom(20);
    d.content_area().set_spacing(10);
}
pub fn choose(b: &Browser, title: &str, folder: bool) -> Option<PathBuf> {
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
    d.set_local_only(true);
    if !folder {
        let downloads = crate::downloads::directory(&b.profile.db);
        if downloads.is_dir() {
            d.set_current_folder(downloads);
        }
    }
    let result = if d.run() == Accept {
        d.filename()
    } else {
        None
    };
    d.close();
    result
}
pub fn confirm(b: &Browser, title: &str, action: &str, message: &str) -> bool {
    let d = dialog(b, title, &[("Cancel", Cancel), (action, Accept)]);
    d.content_area().add(&ui::wrap(message, "body"));
    d.set_default_response(Cancel);
    d.show_all();
    let response = d.run();
    d.close();
    response == Accept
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
    for (name, label) in data::profiles() {
        list.append(Some(&name), &label);
    }
    list.connect_changed(clone!(@weak entry => move |c| {
        if let Some(name) = c.active_id() {
            entry.set_text(&name)
        }
    }));
    d.content_area().add(&list);
    d.content_area().add(&entry);
    d.show_all();
    entry.grab_focus();
    let response = d.run();
    d.close();
    if response == Accept {
        b.open_profile(entry.text().trim());
    }
}
pub fn import(b: &Rc<Browser>) {
    let Some(dir) = b.profile.dir.clone() else {
        return b.notify("Open a regular profile to import browser data.");
    };
    let Some(path) = choose(b, "Choose a Google Takeout ZIP or Chrome export", false) else {
        return;
    };
    b.notify("Importing…");
    let hold = b.window.application().unwrap().hold();
    glib::MainContext::default().spawn_local(clone!(@strong b => async move {
        let _hold = hold;
        let result =
            gio::spawn_blocking(move || Store::open(Some(&dir))?.import_file(&path)).await;
        match result {
            Ok(Ok(counts)) => {
                b.changed("bookmarks");
                if counts.reading > 0 {
                    b.reading_changed();
                }
                if counts.settings > 0 {
                    b.changed("language");
                    b.changed("zoom");
                }
                b.notify(&format!(
                    "Added {} bookmarks, {} history entries, {} reading list items and {} settings.",
                    counts.bookmarks, counts.history, counts.reading, counts.settings
                ));
            }
            Ok(Err(e)) => b.notify(&format!("Import failed · {e}")),
            Err(_) => b.notify("Import worker stopped."),
        }
    }));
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
    entry.connect_changed(clone!(@weak c => move |e| {
        if e.text().is_empty() {
            c.search_finish()
        } else {
            c.search(
                &e.text(),
                (webkit2gtk::FindOptions::CASE_INSENSITIVE
                    | webkit2gtk::FindOptions::WRAP_AROUND)
                    .bits(),
                10000,
            )
        }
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
