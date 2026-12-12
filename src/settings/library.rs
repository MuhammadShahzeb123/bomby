use super::*;
use data::{List, Store};
use rusqlite::params;
use std::path::Path;

struct Item {
    value: String,
    title: String,
    folder: String,
    stamp: i64,
}

fn items(db: &Store, list: Option<List>, query: &str, offset: usize) -> anyhow::Result<Vec<Item>> {
    let sql = if list.is_some() {
        "SELECT p.url,p.title,(SELECT group_concat(folder,' · ') FROM bookmark_paths
           WHERE url=p.url AND p.list='Bookmarks' AND folder<>'' ) AS folders,CAST(p.stamp / 1000000 AS INTEGER)
         FROM pages p WHERE p.list=?1 AND (?2='' OR instr(lower(p.title||' '||p.url||' '||coalesce(folders,'')),lower(?2))>0)
         ORDER BY p.stamp DESC,p.rowid DESC LIMIT 51 OFFSET ?3"
    } else {
        "SELECT path,'','',stamp FROM transfers WHERE instr(lower(path),lower(?2))>0 ORDER BY stamp DESC LIMIT 51 OFFSET ?3"
    };
    let mut stmt = db.0.prepare(sql)?;
    let rows = stmt.query_map(params![list.map(List::title), query, offset as i64], |r| {
        Ok(Item {
            value: r.get(0)?,
            title: r.get(1)?,
            folder: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            stamp: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn show_folder(b: &Browser, path: &Path) {
    if !path.is_dir() {
        return b.notify("That folder is unavailable.");
    }
    if gio::AppInfo::launch_default_for_uri(
        &gio::File::for_path(path).uri(),
        gio::AppLaunchContext::NONE,
    )
    .is_err()
    {
        b.notify("Could not open your file manager.");
    }
}
fn load(b: &Rc<Browser>, pane: &gtk::Box, list: Option<List>, query: &str, offset: usize) {
    if offset == 0 {
        ui::clear(pane);
    }
    let entries = match items(&b.profile.db, list, query, offset) {
        Ok(items) => items,
        Err(e) => return b.notify(&e.to_string()),
    };
    let more = entries.len() > 50;
    let group = group(pane);
    if entries.is_empty() {
        group.add(&message(if query.is_empty() {
            match list {
                Some(List::Bookmarks) => "Use Ctrl+D on a page to add a bookmark.",
                Some(List::History) => "No browsing history in this profile.",
                None => "No completed downloads in this profile.",
            }
        } else {
            "No matches. Try a different search."
        }));
    }
    for item in entries.into_iter().take(50) {
        let title = if list.is_none() {
            Path::new(&item.value)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Download")
                .to_string()
        } else if item.title.trim().is_empty() {
            item.value.clone()
        } else {
            item.title
        };
        let stamp = if item.stamp > 0 {
            glib::DateTime::from_unix_local(item.stamp)
                .ok()
                .and_then(|t| t.format("%b %e, %Y  ·  %H:%M").ok())
                .unwrap_or_default()
        } else {
            "".into()
        };
        let meta = if !item.folder.is_empty() {
            format!("{}  ·  {}", item.folder, item.value)
        } else {
            item.value.clone()
        };
        let open = Button::new();
        let column = gtk::Box::new(Vertical, 2);
        for (text, kind) in [(title, "setting-label"), (meta, "muted")] {
            let label = ui::label(&text, kind);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars(36);
            column.add(&label);
        }
        open.set_tooltip_text(Some(&item.value));
        open.add(&column);
        let value = item.value;
        open.connect_clicked(clone!(@weak b, @strong value => move |_| {
            if list.is_some() {
                b.new_tab(Some(&value));
            } else if let Some(dir) = Path::new(&value).parent() {
                show_folder(&b, dir);
            }
        }));
        let line = gtk::Box::new(Horizontal, 6);
        line.set_margin(7);
        line.pack_start(&open, true, true, 0);
        line.add(&ui::label(&stamp, "muted"));
        if list == Some(List::Bookmarks) {
            let edit = ui::icon("edit", 17, "Edit bookmark", "");
            ui::accessible_name(&edit, &format!("Edit bookmark for {value}"));
            let text = query.to_string();
            edit.connect_clicked(clone!(@weak b, @weak pane, @strong value => move |_| {
                if edit_bookmark(&b,Some(&value)){
                    load(&b,&pane,Some(List::Bookmarks),&text,0);
                }
            }));
            line.add(&edit);
        }
        let delete = ui::icon("trash", 17, "Remove from list", "");
        delete.connect_clicked(clone!(@weak b, @weak group, @weak line => move |_| {
            if list==Some(List::Bookmarks) && !dialogs::confirm(&b,"Remove bookmark","Remove","Remove this bookmark from all its folders?") {
                return;
            }
            let result = if let Some(list) = list {
                b.profile.db.remove(list, Some(&value))
            } else {
                b.profile
                    .db
                    .0
                    .execute("DELETE FROM transfers WHERE path=?", [&value])
                    .map(|_| ())
                    .map_err(Into::into)
            };
            if let Err(e) = result {
                return b.notify(&e.to_string());
            }
            group.remove(&line);
            if list == Some(List::Bookmarks) {
                b.changed("bookmarks");
            }
            if group.children().is_empty() {
                b.act("reload");
            }
        }));
        line.add(&delete);
        group.add(&line);
    }
    if more {
        let next = Button::with_label("Show more");
        next.style_context().add_class("action");
        let text = query.to_string();
        next.connect_clicked(clone!(@weak b, @weak pane, @weak group => move |button| {
            group.remove(button);
            let visible = pane
                .children()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Box>().ok())
                .map(|g| g.children().len())
                .sum();
            load(&b, &pane, list, &text, visible);
        }));
        group.add(&next);
    }
    pane.show_all();
}

pub(super) fn render(b: &Rc<Browser>, page: &gtk::Box, route: &str) {
    let list = match route {
        "bookmarks" => Some(List::Bookmarks),
        "history" => Some(List::History),
        _ => None,
    };
    let title = list.map(List::title).unwrap_or("Downloads");
    let (header, search) = head(title, &format!("Search {}", title.to_lowercase()));
    page.add(&header);
    let pane = column(page);
    let tools = gtk::Box::new(Horizontal, 8);
    let profile = ui::label(&b.profile.display(), "heading");
    profile.set_ellipsize(gtk::pango::EllipsizeMode::End);
    tools.pack_start(&profile, true, true, 0);
    if list == Some(List::Bookmarks) {
        if !b.profile.private() {
            let add = Button::with_label("Add bookmark");
            add.style_context().add_class("primary");
            add.connect_clicked(clone!(@weak b => move |_| {
                if edit_bookmark(&b,None){b.act("reload");}
            }));
            tools.add(&add);
            let export = Button::with_label("Export");
            ui::accessible_name(&export, "Export bookmarks");
            export.style_context().add_class("action");
            export.connect_clicked(clone!(@weak b => move |_| bookmarks::export(&b)));
            tools.add(&export);
            let import = Button::with_label("Import bookmarks");
            import.style_context().add_class("action");
            import.connect_clicked(clone!(@weak b => move |_| b.act("import")));
            tools.add(&import);
        }
    } else {
        if list.is_none() {
            let open = Button::with_label("Open folder");
            open.style_context().add_class("action");
            open.connect_clicked(
                clone!(@weak b => move |_| show_folder(&b, &crate::downloads::directory(&b.profile.db))),
            );
            tools.add(&open);
        }
        let clear = Button::with_label(if list.is_none() {
            "Clear list"
        } else {
            "Clear history"
        });
        clear.style_context().add_class("action");
        clear.connect_clicked(clone!(@weak b => move |_| {
            let sql = if list.is_none() {
                if !dialogs::confirm(
                    &b,
                    "Clear download history",
                    "Clear history",
                    "Remove all downloads from this list? Files will stay on this device.",
                ) {
                    return;
                }
                "DELETE FROM transfers;"
            } else {
                if !dialogs::confirm(
                    &b,
                    "Clear browsing history",
                    "Clear history",
                    "Clear this profile’s history and saved startup session?",
                ) {
                    return;
                }
                "DELETE FROM pages WHERE list='History';DELETE FROM prefs WHERE key IN ('session','session_active','pinned_tabs');"
            };
            if let Err(e) = b.profile.db.0.execute_batch(sql) {
                return b.notify(&e.to_string());
            }
            b.act("reload");
        }));
        tools.add(&clear);
    }
    pane.add(&tools);
    let rows = gtk::Box::new(Vertical, 12);
    pane.add(&rows);
    load(b, &rows, list, "", 0);
    search.connect_search_changed(
        clone!(@weak rows, @weak b => move |e| load(&b, &rows, list, &e.text(), 0)),
    );
}

#[test]
fn folder_search_and_download_records() {
    let db = Store::open(None).unwrap();
    db.save(List::Bookmarks, "https://demo.test/", "Demo")
        .unwrap();
    db.0.execute(
        "INSERT INTO bookmark_paths VALUES ('https://demo.test/','Rust',1)",
        [],
    )
    .unwrap();
    assert_eq!(
        items(&db, Some(List::Bookmarks), "rust", 0).unwrap().len(),
        1
    );
    db.0.execute("INSERT INTO transfers VALUES ('/tmp/a.txt',20)", [])
        .unwrap();
    assert_eq!(items(&db, None, "txt", 0).unwrap()[0].stamp, 20);
}
