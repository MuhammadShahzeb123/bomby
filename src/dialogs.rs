use crate::{
    browser::Browser,
    data::{self, Store},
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
