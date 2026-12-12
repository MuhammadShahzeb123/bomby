//! User-selected exports only. Read a strict allowlist of Chrome entries in
//! place. Never unpack an archive to disk or interpret an archive path as a
//! local filename. All entries in a ZIP import share one SQLite transaction.
use crate::{
    chrome,
    data::{self, List, Store},
    files,
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;
use serde_json::Value;
use std::{
    fs::OpenOptions,
    io::{BufReader, Read, Seek},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use zip::ZipArchive;

const MIB: u64 = 1024 * 1024;
const MAX_ENTRY: u64 = 128 * MIB;

#[derive(Default, Debug)]
pub struct Counts {
    pub bookmarks: usize,
    pub history: usize,
    pub settings: usize,
    pub reading: usize,
}

#[derive(Deserialize)]
struct HistoryPage {
    url: String,
    #[serde(default)]
    title: String,
    time_usec: Option<i64>,
}

#[derive(Deserialize)]
struct ExportedLinks {
    #[serde(rename = "Browser History")]
    visits: Option<Vec<HistoryPage>>,
    roots: Option<std::collections::BTreeMap<String, chrome::Bookmark>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Export {
    Pages(List),
    Preferences,
    Reading,
}

fn reading_file(name: &str) -> bool {
    matches!(
        name,
        "ReadingList.html" | "Reading List.html" | "Reading_List.html"
    )
}

// Takeout encodes PreferenceSpecifics.value as a JSON string. Accept only
// these keys, with no arbitrary URLs, startup pages or security overrides.
fn import_preferences(db: &Store, text: &str) -> Result<usize> {
    let export: Value = serde_json::from_str(text).context("Invalid Chrome settings export.")?;
    let mut prefs = serde_json::json!({});
    let mut has_list = false;
    for key in ["Preferences", "Priority Preferences"] {
        let Some(items) = export[key].as_array() else {
            continue;
        };
        has_list = true;
        for value in items {
            let item = value.get("preference").unwrap_or(value);
            let Some(name) = item["name"].as_str() else {
                continue;
            };
            if !matches!(
                name,
                "browser.show_home_button"
                    | "bookmark_bar.show_on_all_tabs"
                    | "browser.enable_spellchecking"
                    | "webkit.webprefs.default_font_size"
                    | "intl.selected_languages"
                    | "partition.default_zoom_level"
            ) {
                continue;
            }
            let Some(raw) = item["value"].as_str().filter(|s| s.len() <= 4096) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(raw) else {
                continue;
            };
            let mut field = &mut prefs;
            for part in name.split('.') {
                field = &mut field[part];
            }
            *field = value;
        }
    }
    ensure!(has_list, "No Chrome preferences in the selected file.");
    chrome::apply_preferences(db, &prefs)
}

fn read_text(source: impl Read) -> Result<String> {
    let mut text = String::new();
    source.take(MAX_ENTRY + 1).read_to_string(&mut text)?;
    ensure!(
        text.len() as u64 <= MAX_ENTRY && !text.contains('\0'),
        "Choose a text export up to 128 MiB."
    );
    Ok(text)
}

fn archive_entry(name: &str) -> Option<Export> {
    let file = name
        .strip_prefix("Takeout/Chrome/")
        .or_else(|| name.strip_prefix("Chrome/"))?;
    match file {
        "Bookmarks.html" | "Bookmarks.json" | "Bookmarks" => Some(Export::Pages(List::Bookmarks)),
        "BrowserHistory.json" | "Browser History.json" | "History.json" => {
            Some(Export::Pages(List::History))
        }
        "SyncSettings.json" | "Settings.json" => Some(Export::Preferences),
        name if reading_file(name) => Some(Export::Reading),
        _ => None,
    }
}

// Chrome exports the reading list as HTML. No code, images or external
// resources are loaded. Only import links the user can visit in Bomby.
fn reading_list(db: &Store, text: &str) -> Result<usize> {
    let data = text.trim_start_matches('\u{feff}').trim_start();
    ensure!(
        data.starts_with('<'),
        "Choose a Chrome reading list HTML file."
    );
    let doc = Html::parse_document(data);
    let mut count = 0;
    for link in doc.select(&Selector::parse("a[href]").unwrap()) {
        let Some(url) = link.value().attr("href").and_then(data::reusable_url) else {
            continue;
        };
        let stamp = link
            .value()
            .attr("add_date")
            .and_then(|v| v.parse::<i64>().ok());
        count +=
            usize::from(db.save_reading(url.as_str(), &link.text().collect::<String>(), stamp)?);
    }
    Ok(count)
}

fn folder(link: ElementRef<'_>) -> (String, bool) {
    let mut folders = Vec::new();
    let mut toolbar = false;
    for parent in link.ancestors().filter_map(ElementRef::wrap).take(100) {
        if parent.value().name() != "dl" {
            continue;
        }
        let heading = parent.prev_siblings().filter_map(ElementRef::wrap).next();
        let Some(heading) = heading.filter(|el| el.value().name() == "h3") else {
            continue;
        };
        if heading
            .value()
            .attr("personal_toolbar_folder")
            .is_some_and(|s| s.eq_ignore_ascii_case("true"))
        {
            toolbar = true;
        } else {
            folders.push(files::clean(&heading.text().collect::<String>(), 100));
        }
    }
    folders.reverse();
    (folders.join(" › "), toolbar)
}

impl Store {
    pub fn import_file(&self, path: &Path) -> Result<Counts> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .context("Cannot open the selected export.")?;
        let meta = file.metadata()?;
        ensure!(meta.is_file(), "Choose a regular file.");
        let mut reader = BufReader::new(file);
        let mut first = [0; 4];
        reader
            .read_exact(&mut first)
            .context("The export file is empty or incomplete.")?;
        reader.rewind()?;
        if first.starts_with(b"PK") {
            ensure!(
                meta.len() <= 2048 * MIB,
                "Choose a Takeout ZIP up to 2 GiB or export just Chrome."
            );
            return self.import_archive(reader);
        }
        ensure!(
            meta.len() <= MAX_ENTRY,
            "Choose an HTML or JSON export up to 128 MiB."
        );
        let text = read_text(reader)?;
        let mut counts = Counts::default();
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if reading_file(name) {
            let tx = self.0.unchecked_transaction()?;
            counts.reading = reading_list(self, &text)?;
            tx.commit()?;
        } else if matches!(name, "SyncSettings.json" | "Settings.json") {
            let tx = self.0.unchecked_transaction()?;
            counts.settings = import_preferences(self, &text)?;
            tx.commit()?;
        } else {
            let (list, count) = self.import(&text)?;
            match list {
                List::Bookmarks => counts.bookmarks = count,
                List::History => counts.history = count,
            }
        }
        Ok(counts)
    }

    fn import_archive(&self, input: impl Read + Seek) -> Result<Counts> {
        let mut zip = ZipArchive::new(input).context("Choose a valid Google Takeout ZIP file.")?;
        ensure!(
            zip.len() <= 20_000,
            "Too many entries. Create a Chrome-only Takeout export."
        );
        let entries: Vec<_> = zip
            .file_names()
            .flatten()
            .filter_map(|name| archive_entry(&name).map(|list| (name.into_owned(), list)))
            .collect();
        ensure!(!entries.is_empty(), "No supported Chrome data in this ZIP. Select Chrome in Takeout or choose an exported HTML or JSON file.");
        ensure!(entries.len() <= 8, "Unexpected number of Chrome exports.");
        let mut counts = Counts::default();
        let mut remaining = 2 * MAX_ENTRY;
        let tx = self.0.unchecked_transaction()?;
        for (name, expected) in entries {
            let item = zip
                .by_name(&name)
                .context("Unable to read a Chrome entry. Choose an unencrypted Takeout ZIP.")?;
            ensure!(
                item.is_file() && !item.is_symlink() && !item.encrypted(),
                "The export must contain ordinary files."
            );
            ensure!(
                item.size() <= MAX_ENTRY.min(remaining),
                "Chrome exports may be up to 128 MiB each and 256 MiB combined."
            );
            let text = read_text(item)?;
            remaining = remaining
                .checked_sub(text.len() as u64)
                .context("Chrome export exceeds 256 MiB.")?;
            if expected == Export::Preferences {
                counts.settings += import_preferences(self, &text)?;
                continue;
            }
            if expected == Export::Reading {
                counts.reading += reading_list(self, &text)?;
                continue;
            }
            let (list, count) = self.import_contents(&text)?;
            ensure!(
                Export::Pages(list) == expected,
                "The contents of {name} do not match its format."
            );
            match list {
                List::Bookmarks => counts.bookmarks += count,
                List::History => counts.history += count,
            }
        }
        tx.commit()?;
        Ok(counts)
    }

    pub fn import(&self, source: &str) -> Result<(List, usize)> {
        let tx = self.0.unchecked_transaction()?;
        let result = self.import_contents(source)?;
        tx.commit()?;
        Ok(result)
    }

    fn import_contents(&self, source: &str) -> Result<(List, usize)> {
        let data = source.trim_start_matches('\u{feff}').trim_start();
        if data.starts_with('<') {
            ensure!(
                data.chars()
                    .take(2048)
                    .collect::<String>()
                    .to_ascii_lowercase()
                    .contains("netscape-bookmark-file"),
                "Select a Chrome bookmarks HTML export."
            );
            let doc = Html::parse_document(data);
            let mut insert = self.0.prepare_cached("INSERT OR IGNORE INTO pages VALUES ('Bookmarks',?,?,coalesce(?,unixepoch()*1000000))")?;
            let mut paths = self
                .0
                .prepare_cached("INSERT OR IGNORE INTO bookmark_paths VALUES (?,?,?)")?;
            let mut count = 0;
            for link in doc.select(&Selector::parse("a[href]").unwrap()) {
                let Some(url) = link.value().attr("href").and_then(data::reusable_url) else {
                    continue;
                };
                let title = files::clean(&link.text().collect::<String>(), 512);
                let stamp = link
                    .value()
                    .attr("add_date")
                    .and_then(|v| v.parse::<i64>().ok())
                    .and_then(|v| v.checked_mul(1_000_000));
                count += insert.execute(params![url.as_str(), title, stamp])?;
                let (folder, bar) = folder(link);
                paths.execute(params![url.as_str(), folder, bar])?;
            }
            return Ok((List::Bookmarks, count));
        }
        // Typed deserialization avoids retaining unrelated fields, such as favicons.
        let links: ExportedLinks = serde_json::from_str(data)
            .context("Expected Chrome bookmarks or unencrypted Google Takeout history JSON.")?;
        if let Some(visits) = links.visits {
            let mut insert = self.0.prepare_cached("INSERT OR IGNORE INTO pages VALUES ('History',?,?,coalesce(?,unixepoch()*1000000))")?;
            let mut count = 0;
            for item in visits {
                if let Some(url) = data::reusable_url(&item.url) {
                    count += insert.execute(params![
                        url.as_str(),
                        files::clean(&item.title, 512),
                        item.time_usec
                    ])?;
                }
            }
            Ok((List::History, count))
        } else {
            let count = chrome::add_bookmarks(
                self,
                links
                    .roots
                    .context("Expected Chrome bookmarks or Google Takeout history JSON.")?,
            )?;
            Ok((List::Bookmarks, count))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::{SimpleFileOptions, ZipWriter};

    fn zip(items: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in items {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        let mut data = writer.finish().unwrap();
        data.set_position(0);
        data
    }

    const LINKS: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p><DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
<DL><p><DT><H3>Projects</H3>
<DL><p><DT><A HREF="https://rust-lang.org/">Rust</A>
<DT><A HREF="javascript:alert(1)">Unsafe</A>
</DL><p></DL><p></DL><p>"#;
    const HISTORY: &str = r#"{"Browser History":[{"url":"https://example.net/","title":"Sample","time_usec":111222333},{"url":"https://invalid.test/?code=demo"}]}"#;

    #[test]
    fn zip_import_only_reads_chrome_bookmarks_and_history() {
        let db = Store::open(None).unwrap();
        let data = zip(&[
            ("Takeout/Chrome/Bookmarks.html", LINKS),
            ("Takeout/Chrome/BrowserHistory.json", HISTORY),
            ("Takeout/Chrome/Autofill.json", "ignored"),
            ("Takeout/Chrome/../Bookmarks.html", "ignored"),
            ("../Takeout/Chrome/BrowserHistory.json", "ignored"),
            ("Takeout/Other/Bookmarks.html", "ignored"),
        ]);
        let counts = db.import_archive(data.clone()).unwrap();
        assert_eq!((counts.bookmarks, counts.history), (1, 1));
        assert_eq!(
            db.toolbar().unwrap(),
            vec![(
                "https://rust-lang.org/".into(),
                "Rust".into(),
                "Projects".into()
            )]
        );
        let second = db.import_archive(data).unwrap();
        assert_eq!((second.bookmarks, second.history), (0, 0));
    }

    #[test]
    fn exported_reading_list_is_a_separate_collection_and_never_opens_links() {
        let db = Store::open(None).unwrap();
        let html = r#"<!doctype html><body>
            <a href="https://docs.example/about">Read <b>this</b> &amp; that</a>
            <a href="https://docs.example/about">Duplicate</a>
            <a href="data:text/html,test">Skipped</a>
            <a href="https://docs.example/?access_token=demo">Skipped</a>
            <a href="../page">Skipped</a>"#;
        let archive = zip(&[
            ("Takeout/Chrome/Reading List.html", html),
            ("Takeout/Another/Reading List.html", "ignored"),
            ("Takeout/Chrome/../ReadingList.html", "ignored"),
        ]);
        let counts = db.import_archive(archive.clone()).unwrap();
        assert_eq!(
            (counts.reading, counts.bookmarks, counts.history),
            (1, 0, 0)
        );
        let saved = db.reading_items("", 50).unwrap();
        assert_eq!(saved[0].title, "Read this & that");
        assert!(!saved[0].is_read);
        db.mark_reading(&saved[0].url, true).unwrap();
        assert_eq!(db.import_archive(archive).unwrap().reading, 0);
        assert!(db.reading_items("", 50).unwrap()[0].is_read);
        let folder = files::fixture("reading");
        let path = folder.join("ReadingList.html");
        std::fs::write(&path, LINKS).unwrap();
        assert_eq!(db.import_file(&path).unwrap().reading, 1);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(db.pages(List::Bookmarks, "", 1).unwrap().is_empty());
        assert!(db.pages(List::History, "", 1).unwrap().is_empty());
    }

    #[test]
    fn settings_import_is_limited_and_preserves_existing_choices() {
        let db = Store::open(None).unwrap();
        db.set("show_home", "0").unwrap();
        let data = zip(&[(
            "Takeout/Chrome/SyncSettings.json",
            r#"{
            "Preferences":[
                {"name":"browser.show_home_button", "value":"true"},
                {"name":"bookmark_bar.show_on_all_tabs", "value":"true"},
                {"name":"homepage","value":"\"https://other.invalid/\""},
                {"name":"profile.name","value":"\"Wrong name\""},
                {"name":"webkit.webprefs.default_font_size","value":"18"},
                {"name":"profile.default_content_setting_values.javascript","value":"1"}
            ],
            "Priority Preferences":[
                {"preference":{"name":"browser.enable_spellchecking","value":"false"}}
            ]
        }"#,
        )]);
        let counts = db.import_archive(data.clone()).unwrap();
        assert_eq!(counts.settings, 3);
        assert!(db.flag("bookmarks_bar", false));
        assert!(!db.flag("show_home", true));
        assert!(!db.flag("spell", true));
        assert_eq!(db.get("font", ""), "18");
        for key in ["homepage", "display_name", "js", "imported_preferences"] {
            assert_eq!(db.get(key, ""), "");
        }
        assert_eq!(db.import_archive(data).unwrap().settings, 0);
    }

    #[test]
    fn zip_errors_roll_back_the_entire_import() {
        let db = Store::open(None).unwrap();
        assert!(db
            .import_archive(zip(&[("Takeout/Chrome/Autofill.json", "other")]))
            .is_err());
        assert!(db
            .import_archive(zip(&[
                ("Chrome/Bookmarks.html", LINKS),
                ("Chrome/BrowserHistory.json", "invalid")
            ]))
            .is_err());
        assert!(db.pages(List::Bookmarks, "", 100).unwrap().is_empty());
        assert!(db
            .import_archive(zip(&[("Chrome/Bookmarks.html", HISTORY)]))
            .is_err());
        assert!(db.pages(List::History, "", 100).unwrap().is_empty());
    }
}
