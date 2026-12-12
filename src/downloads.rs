use crate::{data::Store, files, profile::Profile};
use glib::clone;
use gtk::prelude::*;
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};
use webkit2gtk::{Download, DownloadExt};

pub fn directory(db: &Store) -> PathBuf {
    let custom = PathBuf::from(db.get("download_path", ""));
    if custom.is_absolute() && custom.is_dir() {
        return custom;
    }
    glib::user_special_dir(glib::UserDirectory::Downloads)
        .unwrap_or_else(|| glib::home_dir().join("Downloads"))
}

fn safe_name(suggested: &str) -> String {
    Path::new(suggested)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| {
            !s.starts_with('.') && !s.contains('\\') && s.len() <= 224 && files::clean(s, 224) == *s
        })
        .unwrap_or("download")
        .to_owned()
}

fn available(folder: &Path, filename: &str) -> Option<PathBuf> {
    let path = folder.join(filename);
    let stem = path.file_stem()?.to_str()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    (0..1000)
        .map(|i| {
            if i == 0 {
                path.clone()
            } else {
                folder.join(format!("{stem} ({i}){ext}"))
            }
        })
        .find(|f| {
            f.symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
}

fn choose(parent: Option<&gtk::Window>, folder: &Path, filename: &str) -> Option<PathBuf> {
    let dialog = gtk::FileChooserDialog::with_buttons(
        Some("Save download"),
        parent,
        gtk::FileChooserAction::Save,
        &[
            ("Cancel", gtk::ResponseType::Cancel),
            ("Save", gtk::ResponseType::Accept),
        ],
    );
    dialog.set_current_name(filename);
    dialog.set_local_only(true);
    dialog.set_do_overwrite_confirmation(true);
    if folder.is_dir() {
        dialog.set_current_folder(folder);
    }
    let path = if dialog.run() == gtk::ResponseType::Accept {
        dialog.filename()
    } else {
        None
    };
    dialog.close();
    path
}

pub fn started(profile: &Rc<Profile>, d: &Download) {
    d.connect_decide_destination(
        clone!(@weak profile => @default-return false, move |download, suggested| {
            let parent = download
                .web_view()
                .and_then(|w| w.toplevel())
                .and_then(|w| w.downcast::<gtk::Window>().ok());
            let filename = safe_name(suggested);
            let folder = directory(&profile.db);
            let automatic = if profile.db.flag("ask_download", true)
                || !folder.is_dir()
                || filename.to_lowercase().ends_with(".desktop")
            {
                None
            } else {
                available(&folder, &filename)
            };
            let confirm = automatic.is_none();
            let Some(path) = automatic.or_else(|| choose(parent.as_ref(), &folder, &filename))
            else {
                download.cancel();
                return true;
            };
            download.set_allow_overwrite(confirm);
            download.set_destination(&gio::File::for_path(&path).uri());
            let buttons = [
                ("Cancel download", gtk::ResponseType::Cancel),
                ("Hide", gtk::ResponseType::Close),
            ];
            let progress = gtk::Dialog::with_buttons(
                Some("Downloading"),
                parent.as_ref(),
                gtk::DialogFlags::DESTROY_WITH_PARENT,
                &buttons,
            );
            crate::ui::class(&progress, "bomby", true);
            crate::ui::class(&progress, "popup", true);
            crate::ui::class(&progress, "dark", parent.as_ref().is_some_and(|p| p.style_context().has_class("dark")));
            crate::dialogs::frame(&progress, "Downloading", &buttons);
            let content = progress.content_area();
            content.set_spacing(12);
            let label = crate::ui::label(&filename, "body");
            label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            label.set_max_width_chars(42);
            content.add(&label);
            let bar = gtk::ProgressBar::new();
            bar.set_size_request(340, 22);
            bar.set_show_text(true);
            content.add(&bar);
            progress.connect_response(
                clone!(@weak download => move |dialog, resp| {
                    dialog.hide();
                    if resp == gtk::ResponseType::Cancel {
                        download.cancel();
                    }
                }),
            );
            download.connect_estimated_progress_notify(move |d| {
                bar.set_fraction(d.estimated_progress())
            });
            let failed = Rc::new(Cell::new(false));
            download.connect_failed(
                clone!(@strong failed, @weak progress => move |_, err| {
                    failed.set(true);
                    if progress.is_visible() {
                        let msg = gtk::MessageDialog::new(
                            Some(&progress),
                            gtk::DialogFlags::MODAL,
                            gtk::MessageType::Error,
                            gtk::ButtonsType::Close,
                            &err.to_string(),
                        );
                        msg.run();
                        msg.close();
                    }
                }),
            );
            download.connect_finished(
                clone!(@weak profile, @strong progress => move |_| {
                    if !failed.get() && path.is_file() && !profile.private() {
                        let _ = profile.db.0.execute(
                            "INSERT OR REPLACE INTO transfers VALUES (?,unixepoch())",
                            [path.to_string_lossy()],
                        );
                    }
                    progress.close();
                }),
            );
            progress.show_all();
            true
        }),
    );
}

#[test]
fn no_path_traversal_or_unprompted_overwrite() {
    assert_eq!(safe_name("../../outside.zip"), "outside.zip");
    assert_eq!(safe_name(".profile"), "download");
    assert_eq!(safe_name("a\u{202e}pdf.exe"), "download");
    let dir = files::fixture("downloads");
    std::fs::write(dir.join("notes.txt"), "old").unwrap();
    assert_eq!(
        available(&dir, "notes.txt").unwrap(),
        dir.join("notes (1).txt")
    );
    std::fs::remove_dir_all(dir).unwrap();
}
