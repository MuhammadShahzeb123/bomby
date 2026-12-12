//! User-initiated, one-way migration from local Chrome and Chromium profiles.
//! Read only the explicit file types below. A Google web login is independent
//! of these local files. The source profile is never opened as a Bomby profile.
pub(crate) mod visits;

use crate::{
    data::{self, Store},
    extensions, files,
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashSet,
    env, fs,
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    path::{Path, PathBuf},
};

const MIB: u64 = 1024 * 1024;
const CHROME_EPOCH: i64 = 11_644_473_600_000_000;

#[derive(Clone, Debug)]
pub struct Source {
    pub dir: PathBuf,
    pub browser: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryActivity {
    Idle,
    BrowserOpen,
    PendingWrite,
}

impl Source {
    /// Chromium on Linux may hold back writes even while the SQLite file
    /// remains readable. The process marker can also be stale. Use its
    /// presence as a hint only, without reading or following the link.
    pub fn history_activity(&self) -> HistoryActivity {
        if !files::regular(&self.dir.join("History")) {
            return HistoryActivity::Idle;
        }
        if self
            .dir
            .parent()
            .is_some_and(|p| p.join("SingletonLock").is_symlink())
        {
            return HistoryActivity::BrowserOpen;
        }
        // Chrome on Linux removes SingletonLock before tearing down the
        // history backend. A reader can still see the previous snapshot
        // until SQLite truncates or unlinks the transaction journal.
        if self
            .dir
            .join("History-journal")
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
        {
            return HistoryActivity::PendingWrite;
        }
        HistoryActivity::Idle
    }

    pub fn folder(&self) -> &str {
        self.dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Profile")
    }
    pub fn label(&self) -> String {
        format!("{} · {}", self.browser, files::clean(self.folder(), 64))
    }
    fn fingerprint(&self) -> String {
        glib::compute_checksum_for_data(glib::ChecksumType::Sha256, self.dir.as_os_str().as_bytes())
            .expect("SHA256")
            .to_string()
    }
    fn slug(&self) -> String {
        let slug: String = self
            .folder()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        format!(
            "{}-{}",
            self.browser.split_whitespace().next().unwrap_or("Chrome"),
            slug.chars().take(17).collect::<String>()
        )
    }
}

fn looks_like_profile(path: &Path) -> bool {
    files::directory(path)
        && (["Preferences", "Bookmarks", "AccountBookmarks", "History"]
            .iter()
            .any(|file| files::regular(&path.join(file)))
            || files::directory(&path.join("Extensions")))
}

fn scan_dir(path: &Path, browser: &'static str, single: bool) -> Result<Vec<Source>> {
    ensure!(
        files::directory(path),
        "Select a Chrome user data folder or profile."
    );
    let dir = path.canonicalize()?;
    if single && looks_like_profile(&dir) {
        return Ok(vec![Source { dir, browser }]);
    }
    let mut list = Vec::new();
    for dir in files::subdirs(&dir)? {
        let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if (name == "Default"
            || name
                .strip_prefix("Profile ")
                .and_then(|n| n.parse::<u32>().ok())
                .is_some())
            && looks_like_profile(&dir)
        {
            list.push(Source { dir, browser });
        }
    }
    list.sort_by_key(|src| {
        src.folder()
            .strip_prefix("Profile ")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0)
    });
    Ok(list)
}

pub fn selected(path: &Path) -> Result<Vec<Source>> {
    let list = scan_dir(path, "Chrome", true)?;
    ensure!(
        !list.is_empty(),
        "No profiles found. Choose User Data, Default, or a Profile folder."
    );
    Ok(list)
}

pub fn discover() -> Vec<Source> {
    let home = glib::home_dir();
    let mut locations = vec![];
    let valid_env = |key| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if let Some(dir) = valid_env("CHROME_USER_DATA_DIR") {
        locations.push((dir, "Chrome"));
    }
    let mut roots = vec![glib::user_config_dir(), home.join(".config")];
    if let Some(dir) = valid_env("CHROME_CONFIG_HOME") {
        roots.insert(0, dir);
    }
    for root in roots {
        for (dir, browser) in [
            ("google-chrome", "Chrome"),
            ("google-chrome-beta", "Chrome Beta"),
            ("google-chrome-unstable", "Chrome Dev"),
            ("chromium", "Chromium"),
        ] {
            locations.push((root.join(dir), browser));
        }
    }
    for (dir, browser) in [
        ("snap/chromium/common/chromium", "Chromium"),
        (".var/app/com.google.Chrome/config/google-chrome", "Chrome"),
        (".var/app/org.chromium.Chromium/config/chromium", "Chromium"),
    ] {
        locations.push((home.join(dir), browser));
    }
    let mut seen = HashSet::new();
    locations
        .into_iter()
        .flat_map(|(path, browser)| scan_dir(&path, browser, false).unwrap_or_default())
        .filter(|src| seen.insert(src.dir.clone()))
        .collect()
}

#[derive(Clone, Copy)]
pub struct Options {
    pub bookmarks: bool,
    pub history: bool,
    pub settings: bool,
    pub extensions: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            bookmarks: true,
            history: true,
            settings: true,
            extensions: true,
        }
    }
}
#[derive(Default, Debug)]
pub struct Report {
    pub profile: String,
    pub display: String,
    pub bookmarks: usize,
    pub history: usize,
    pub settings: usize,
    pub extensions: usize,
    pub issues: Vec<String>,
}

fn destination(root: &Path, source: &Source) -> Result<(String, Store)> {
    // Different windows can launch workers at the same time. Hold the lock
    // only while finding or reserving a destination and recording its mapping.
    static ALLOCATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = ALLOCATE.lock().unwrap_or_else(|e| e.into_inner());
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)?;
    let key = source.fingerprint();
    let base = source.slug();
    let mut free = None;
    // A folder selected manually may be labelled Chrome even if discovery
    // called it Chromium. The canonical source fingerprint identifies it.
    // Include numbered destinations left by earlier name collisions.
    let suffix = base.split_once('-').context("Missing profile slug")?.1;
    let names = files::subdirs(root)?.into_iter().filter(|path| {
        let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
            return false;
        };
        let Some(("Chrome" | "Chromium", folder)) = name.split_once('-') else {
            return false;
        };
        folder == suffix
            || folder
                .strip_prefix(suffix)
                .and_then(|rest| rest.strip_prefix('-'))
                .is_some_and(|n| n.parse::<u16>().is_ok())
    });
    for dir in names {
        if files::regular(&dir.join("browser.sqlite"))
            && Store::read_only(&dir).is_ok_and(|db| db.get("import_source", "") == key)
        {
            let name = dir.file_name().unwrap().to_string_lossy().to_string();
            return Ok((name, Store::open(Some(&dir))?));
        }
    }
    for n in 1..1000 {
        let name = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        match fs::DirBuilder::new().mode(0o700).create(root.join(&name)) {
            Ok(()) => {
                free = Some(name);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    let name = free.context("No free profile names")?;
    let db = Store::open(Some(&root.join(&name)))?;
    let tx = db.0.unchecked_transaction()?;
    db.set("import_source", &key)?;
    db.set("display_name", &source.label())?;
    tx.commit()?;
    Ok((name, db))
}

fn stamp(time: i64) -> i64 {
    time.saturating_sub(CHROME_EPOCH).max(0)
}

#[derive(Deserialize)]
pub(crate) struct Bookmark {
    #[serde(default)]
    name: String,
    #[serde(default)]
    children: Vec<Bookmark>,
    url: Option<String>,
    date_added: Option<String>,
}
#[derive(Deserialize)]
struct BookmarkFile {
    roots: std::collections::BTreeMap<String, Bookmark>,
}

fn bookmarks(db: &Store, contents: &str) -> Result<usize> {
    let file: BookmarkFile = serde_json::from_str(contents)?;
    add_bookmarks(db, file.roots)
}

pub(crate) fn add_bookmarks(
    db: &Store,
    roots: std::collections::BTreeMap<String, Bookmark>,
) -> Result<usize> {
    let mut insert =
        db.0.prepare_cached("INSERT OR IGNORE INTO pages VALUES ('Bookmarks',?,?,?)")?;
    let mut folders =
        db.0.prepare_cached("INSERT OR IGNORE INTO bookmark_paths VALUES (?,?,?)")?;
    let mut count = 0;
    for (root, tree) in roots {
        let bar = root == "bookmark_bar";
        let folder = if bar {
            String::new()
        } else {
            files::clean(&tree.name, 100)
        };
        let mut todo = vec![(tree, folder, true)];
        while let Some((node, mut path, is_root)) = todo.pop() {
            if let Some(url) = node.url.as_deref().and_then(data::reusable_url) {
                let time = node
                    .date_added
                    .and_then(|s| s.parse::<i64>().ok())
                    .map(stamp)
                    .unwrap_or_default();
                count +=
                    insert.execute(params![url.as_str(), files::clean(&node.name, 512), time])?;
                folders.execute(params![url.as_str(), path, bar])?;
            } else if !node.children.is_empty() {
                if !is_root {
                    if !path.is_empty() {
                        path.push_str(" › ");
                    }
                    path.push_str(&files::clean(&node.name, 100));
                }
                for child in node.children.into_iter().rev() {
                    todo.push((child, path.clone(), false));
                }
            }
        }
    }
    Ok(count)
}

fn provider(prefs: &Value) -> Option<&'static str> {
    let template = &prefs["default_search_provider_data"]["template_url_data"];
    let key = template["keyword"]
        .as_str()
        .or_else(|| prefs["default_search_provider"]["keyword"].as_str())?;
    match key.trim_start_matches("www.") {
        "google.com" => Some("Google"),
        "duckduckgo.com" => Some("DuckDuckGo"),
        "bing.com" => Some("Bing"),
        "search.brave.com" | "brave.com" => Some("Brave"),
        _ => None,
    }
}

const SETTINGS_VERSION: u32 = 3;

fn settings_version(db: &Store) -> u32 {
    db.get("chrome_settings_version", "").parse().unwrap_or(0)
}

fn settings(db: &Store, dir: &Path, scanned: bool) -> Result<usize> {
    let prefs: Value = serde_json::from_str(&files::text(dir, "Preferences", 32 * MIB)?)?;
    ensure!(prefs.is_object(), "Expected a Preferences object");
    let mut count = 0;
    if !db.flag("imported_preferences", false) {
        if let Some(name) = prefs["profile"]["name"]
            .as_str()
            .map(|s| files::clean(s, 64))
            .filter(|s| !s.is_empty())
        {
            db.set("display_name", &name)?;
        }
        count += apply_preferences(db, &prefs)? + site_zoom(db, &prefs)?;
        db.set("imported_preferences", "1")?;
    }
    // A profile migrated by an older Bomby can receive newly supported
    // settings once without replaying preferences the user already changed.
    let version = settings_version(db);
    if version < 2 {
        count += crate::shortcuts::import(db, &prefs)? + blocked_permissions(db, &prefs)?;
    }
    if version < 3 {
        count += crate::session::import_pins(db, &prefs)?;
    }
    if scanned && !db.flag("imported_extension_pins", false) {
        count += extensions::import_pins(db, &prefs)?;
        db.set("imported_extension_pins", "1")?;
    }
    if version < SETTINGS_VERSION {
        db.set("chrome_settings_version", &SETTINGS_VERSION.to_string())?;
    }
    Ok(count)
}

fn blocked_permissions(db: &Store, prefs: &Value) -> Result<usize> {
    use crate::permission::Permission::*;
    let profile = &prefs["profile"];
    let mut count = 0;
    for (key, kind) in [
        ("media_stream_camera", Camera),
        ("media_stream_mic", Microphone),
        ("geolocation", Location),
        ("notifications", Notifications),
    ] {
        // 2 is CONTENT_SETTING_BLOCK. Neither the global allow setting
        // nor any per-site grant is a permission to use a device in Bomby.
        if profile["default_content_setting_values"][key] == 2 {
            count +=
                db.0.execute("INSERT OR IGNORE INTO prefs VALUES (?, '0')", [kind.key()])?;
        }
        let Some(exceptions) = profile["content_settings"]["exceptions"][key].as_object() else {
            continue;
        };
        let mut insert =
            db.0.prepare_cached("INSERT OR IGNORE INTO site_blocks VALUES (?,?)")?;
        for (pair, rule) in exceptions {
            let Some(site) = pair.strip_suffix(",*") else {
                continue;
            };
            if rule["setting"] != 2 || site.contains('*') || site.len() > 512 {
                continue;
            }
            let Some(url) = data::web_url(site) else {
                continue;
            };
            if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
                continue;
            }
            count += insert.execute(params![url.origin().ascii_serialization(), kind.key()])?;
        }
    }
    Ok(count)
}

fn zoom_percent(level: f64) -> Option<i32> {
    let percent = (100. * 1.2f64.powf(level)).round() as i32;
    (30..=500).contains(&percent).then_some(percent)
}

fn site_zoom(db: &Store, prefs: &Value) -> Result<usize> {
    // Chrome's default partition has the key "x". Other partitions belong
    // to separate storage contexts and must not affect regular web pages.
    let Some(sites) = prefs["partition"]["per_host_zoom_levels"]["x"].as_object() else {
        return Ok(0);
    };
    let default = db.get("zoom", "100").parse().unwrap_or(100);
    let mut add =
        db.0.prepare("INSERT OR IGNORE INTO site_zoom VALUES (?,?)")?;
    let mut count = 0;
    for (host, value) in sites {
        if host.is_empty() || host.len() > 255 || !host.is_ascii() {
            continue;
        }
        let host = host.to_ascii_lowercase();
        if !url::Host::parse(&host).is_ok_and(|parsed| parsed.to_string() == host) {
            continue;
        }
        let percent = value
            .as_f64()
            .or_else(|| value["zoom_level"].as_f64())
            .and_then(zoom_percent);
        if let Some(percent) = percent.filter(|p| *p != default) {
            count += add.execute(params![host, percent])?;
        }
    }
    Ok(count)
}

/// The caller must pass an allowlisted object for a Takeout import. Existing
/// preferences always win over imported values.
pub(crate) fn apply_preferences(db: &Store, prefs: &Value) -> Result<usize> {
    let mut count = 0;
    let mut save = |key: &str, val: &str| -> Result<()> {
        count +=
            db.0.execute("INSERT OR IGNORE INTO prefs VALUES (?,?)", [key, val])?;
        Ok(())
    };
    for (field, key) in [
        ("/browser/show_home_button", "show_home"),
        ("/bookmark_bar/show_on_all_tabs", "bookmarks_bar"),
        ("/download/prompt_for_download", "ask_download"),
        ("/browser/enable_spellchecking", "spell"),
    ] {
        if let Some(on) = prefs.pointer(field).and_then(Value::as_bool) {
            save(key, if on { "1" } else { "0" })?;
        }
    }
    for (field, key) in [("javascript", "js"), ("images", "images")] {
        if let Some(state @ (1 | 2)) =
            prefs["profile"]["default_content_setting_values"][field].as_i64()
        {
            save(key, if state == 1 { "1" } else { "0" })?;
        }
    }
    if prefs["homepage_is_newtabpage"] != true {
        if let Some(url) = prefs["homepage"].as_str().and_then(data::reusable_url) {
            save("homepage", url.as_str())?;
        }
    }
    if let Some(engine) = provider(prefs) {
        save("search", engine)?;
    }
    let zoom = &prefs["partition"]["default_zoom_level"];
    if let Some(percent) = zoom
        .as_f64()
        .or_else(|| zoom["x"].as_f64())
        .and_then(zoom_percent)
    {
        save("zoom", &percent.to_string())?;
    }
    if let Some(size @ 9..=48) = prefs["webkit"]["webprefs"]["default_font_size"].as_i64() {
        save("font", &size.to_string())?;
    }
    if let Some(lang) = prefs["intl"]["selected_languages"]
        .as_str()
        .and_then(|value| value.split(',').next())
        .filter(|s| data::valid_language(s))
    {
        save("language", lang)?;
    }
    if let Some(value) = prefs["session"]["restore_on_startup"].as_u64() {
        if matches!(value, 4 | 6) {
            let urls = prefs["session"]["startup_urls"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().and_then(data::reusable_url))
                .take(32);
            for (position, url) in urls.enumerate() {
                db.0.execute(
                    "INSERT OR IGNORE INTO startup VALUES (?,?)",
                    params![position as i64, url.as_str()],
                )?;
                if position == 0 {
                    save("startup", "pages")?;
                }
            }
        } else if value == 1 {
            save("startup", "restore")?;
        }
    }
    Ok(count)
}

fn section(db: &Store, run: impl FnOnce() -> Result<usize>) -> Result<usize> {
    db.0.execute_batch("SAVEPOINT section")?;
    let result = run();
    if result.is_err() {
        db.0.execute_batch("ROLLBACK TO section")?;
    }
    db.0.execute_batch("RELEASE section")?;
    result
}

pub fn migrate(root: &Path, source: &Source, options: Options) -> Result<Report> {
    ensure!(
        options.history || options.bookmarks || options.extensions || options.settings,
        "Choose at least one type of data to import."
    );
    ensure!(
        looks_like_profile(&source.dir),
        "The selected profile is no longer available."
    );
    let (name, db) = destination(root, source)?;
    let mut report = Report {
        profile: name,
        ..Report::default()
    };
    let dir = &source.dir;
    // Serialize writes before inspecting imported_preferences so that two
    // concurrent imports never upgrade a stale read transaction.
    let tx = rusqlite::Transaction::new_unchecked(&db.0, rusqlite::TransactionBehavior::Immediate)?;
    let mut scanned = false;
    if options.bookmarks {
        for (file, label) in [
            ("Bookmarks", "Bookmarks"),
            ("AccountBookmarks", "Account bookmarks"),
        ] {
            if dir.join(file).exists() {
                match section(&db, || bookmarks(&db, &files::text(dir, file, 128 * MIB)?)) {
                    Ok(n) => report.bookmarks += n,
                    Err(e) => report.issues.push(format!("{label} skipped · {e}")),
                }
            }
        }
        if ["EncryptedBookmarks2", "EncryptedAccountBookmarks2"]
            .iter()
            .any(|name| dir.join(name).exists())
        {
            report.issues.push("Protected bookmarks stay in Chrome. Export them as HTML in Chrome’s Bookmark Manager, then choose that file here.".into());
        }
    }
    if options.history && dir.join("History").exists() {
        let pending = source.history_activity() != HistoryActivity::Idle;
        match section(&db, || visits::import(&db, &dir.join("History"))) {
            Ok(n) => {
                report.history = n;
                if pending {
                    report.issues.push(format!(
                        "Imported saved history. Close {} and refresh history in the imported profile to include any remaining visits.",
                        source.browser
                    ));
                }
            }
            Err(e) => report.issues.push(format!(
                "History skipped · {e}. Close {} and import again.",
                source.browser
            )),
        }
    }
    if options.extensions {
        match extensions::scan(dir) {
            Ok(items) => {
                scanned = true;
                for item in items {
                    match item.result {
                        Ok(ext) => {
                            if ext.stage(&db)? {
                                report.extensions += 1;
                            }
                        }
                        Err(e) => report
                            .issues
                            .push(format!("{} {} · {e}", item.name, item.version)),
                    }
                }
            }
            Err(e) => report.issues.push(format!("Extensions skipped · {e}")),
        }
    }
    if options.settings
        && (!db.flag("imported_preferences", false)
            || settings_version(&db) < SETTINGS_VERSION
            || (scanned && !db.flag("imported_extension_pins", false)))
        && dir.join("Preferences").exists()
    {
        match section(&db, || settings(&db, dir, scanned)) {
            Ok(n) => report.settings = n,
            Err(e) => report.issues.push(format!("Settings skipped · {e}")),
        }
    }
    report.display = db.get("display_name", &report.profile);
    tx.commit()?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::List;
    use rusqlite::Connection;
    use serde_json::json;
    use std::os::unix::fs::symlink;

    fn fixture() -> (PathBuf, Source, PathBuf) {
        let temp = files::fixture("chrome");
        let dir = temp.join("Google/Default");
        fs::create_dir_all(&dir).unwrap();
        let prefs = json!({
            "profile":{"name":"Work – 東京", "default_content_setting_values":{"javascript":1, "images":2}},
            "browser":{"show_home_button":true}, "bookmark_bar":{"show_on_all_tabs":true},
            "homepage":"https://example.org/", "homepage_is_newtabpage":false,
            "partition":{"default_zoom_level":{"x":1.0}, "per_host_zoom_levels":{
                "x":{"news.test":{"zoom_level":2.0},"old.test":-1.0,
                     "same.test":1.0,"user@example.test":3.0,"bad.test/path":2.0,"extreme.test":100.0},
                "xAB":{"other.test":1.0}
            }},
            "intl":{"selected_languages":"de-DE,en"},
            "session":{"restore_on_startup":4,"startup_urls":["https://news.test","chrome://apps","https://user:pw@example.org"]},
            "default_search_provider_data":{"template_url_data":{"keyword":"duckduckgo.com"}},
            "unused_private_data":"fixture-must-never-be-stored"
        });
        fs::write(dir.join("Preferences"), prefs.to_string()).unwrap();
        let links = json!({"roots":{
            "bookmark_bar":{"children":[{"name":"Rust","url":"https://rust-lang.org"},
                {"name":"Tech","children":[{"name":"Tools","children":[{"name":"Git","url":"https://git-scm.com/","date_added":"13340568000000000"}]}]}]},
            "other":{"name":"More","children":[{"name":"News","url":"https://news.test"},
                {"name":"No","url":"javascript:alert(1)"},{"url":"https://a:b@example.org"}]}
        }});
        fs::write(dir.join("Bookmarks"), links.to_string()).unwrap();
        let db = Connection::open(dir.join("History")).unwrap();
        db.execute_batch(
            "CREATE TABLE urls(url TEXT,title TEXT,last_visit_time INTEGER);
           INSERT INTO urls VALUES ('https://first.example','A',13340568000000000),
             ('https://second.example','B',13340568000000001), ('chrome://settings/','No',3),
             ('https://redirect.test/?code=fixture-must-never-be-stored','Callback',5),
             ('https://www.google.com/sorry/index?continue=fixture-must-never-be-stored','Verification',6),
             ('https://redirect.test/#/sign-in?ACCESS_TOKEN=fixture-must-never-be-stored','Callback',7),
             ('https://duplicate.test','No',0);",
        )
        .unwrap();
        drop(db);
        // Unrelated files simulate a user profile. None may appear in the target.
        for file in ["Login Data", "Cookies", "Web Data", "Local State"] {
            fs::write(dir.join(file), "fixture-must-never-be-stored").unwrap();
        }
        let dest = temp.join("profiles");
        (
            temp,
            Source {
                dir,
                browser: "Chrome",
            },
            dest,
        )
    }

    #[test]
    fn newly_supported_preferences_preserve_previous_edits_and_never_grant_access() {
        use crate::permission::Permission::*;
        let db = Store::open(None).unwrap();
        let dir = files::fixture("incremental-settings");
        db.set("imported_preferences", "1").unwrap();
        db.set("display_name", "Local").unwrap();
        db.set("show_home", "0").unwrap();
        let value = serde_json::json!({
            "profile": {
                "name":"New", "default_content_setting_values":{"media_stream_camera":2,"media_stream_mic":1},
                "content_settings":{"exceptions":{
                    "notifications":{
                        "https://example.org:443,*":{"setting":2},
                        "https://allowed.example.org:443,*":{"setting":1},
                        "https://[*.]other.org,*":{"setting":2},
                        "https://path.org/path,*":{"setting":2}
                    }
                }}
            },
            "browser":{"show_home_button":true},
            "custom_links":{"list":[{"title":"Local shortcut","url":"https://example.org"}]}
        });
        fs::write(dir.join("Preferences"), value.to_string()).unwrap();
        assert_eq!(settings(&db, &dir, false).unwrap(), 3);
        assert_eq!(db.get("display_name", ""), "Local");
        assert!(!db.flag("show_home", true));
        assert_eq!(db.get(Microphone.key(), ""), "");
        assert!(!Camera.can_ask(&db, "https://other.example"));
        assert_eq!(
            crate::permission::list(&db, "").unwrap(),
            [("https://example.org".into(), Notifications)]
        );
        crate::permission::reset(&db, "https://example.org", Notifications).unwrap();
        assert_eq!(settings(&db, &dir, false).unwrap(), 0);
        assert!(crate::permission::list(&db, "").unwrap().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn one_click_import_preserves_folders_dates_and_user_changes() {
        let (tmp, src, root) = fixture();
        let before = fs::read(src.dir.join("History")).unwrap();
        let local = data::profile_dir(&root, "Chrome-Default").unwrap();
        Store::open(Some(&local))
            .unwrap()
            .set("search", "Brave")
            .unwrap();
        let report = migrate(&root, &src, Options::default()).unwrap();
        assert_eq!(report.profile, "Chrome-Default-2");
        assert_eq!(report.display, "Work – 東京");
        assert_eq!((report.history, report.bookmarks), (2, 3));
        assert!(report.issues.is_empty(), "{report:?}");
        let dir = root.join(&report.profile);
        let db = Store::open(Some(&dir)).unwrap();
        assert_eq!(db.get("search", ""), "DuckDuckGo");
        assert_eq!(db.get("zoom", ""), "120");
        assert_eq!(
            db.zoom_levels("").unwrap(),
            [("news.test".into(), 144), ("old.test".into(), 83)]
        );
        db.set_site_zoom("news.test", Some(150)).unwrap();
        db.set_site_zoom("old.test", None).unwrap();
        assert_eq!(db.get("language", ""), "de-DE");
        assert!(!db.flag("images", true));
        assert!(db.flag("show_home", false) && db.flag("bookmarks_bar", false));
        assert_eq!(db.startup_urls().unwrap(), ["https://news.test/"]);
        let items = db.toolbar().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].2, "Tech › Tools");
        assert_eq!(db.pages(List::History, "", 10).unwrap()[0].1, "B");
        assert_eq!(
            db.0.query_row(
                "SELECT min(stamp) FROM pages WHERE list='History'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1_696_094_400_000_000
        );
        db.set("search", "Bing").unwrap();
        db.set("display_name", "My work").unwrap();
        db.set_startup(&["https://override.test/".into()]).unwrap();
        fs::remove_dir_all(&local).unwrap();
        let repeat = migrate(&root, &src, Options::default()).unwrap();
        assert_eq!(repeat.profile, report.profile);
        assert_eq!(repeat.display, "My work");
        assert_eq!(db.get("search", ""), "Bing");
        assert_eq!(db.site_zoom("news.test"), Some(150));
        assert_eq!(db.site_zoom("old.test"), None);
        assert_eq!(db.startup_urls().unwrap(), ["https://override.test/"]);
        assert_eq!(
            (repeat.history, repeat.bookmarks, repeat.settings),
            (0, 0, 0)
        );
        db.remove(List::Bookmarks, Some("https://git-scm.com/"))
            .unwrap();
        assert_eq!(db.toolbar().unwrap().len(), 1);
        assert_eq!(before, fs::read(src.dir.join("History")).unwrap());
        drop(db);
        let raw = fs::read(dir.join("browser.sqlite")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("fixture-must-never-be-stored"));
        assert!(!dir.join("Cookies").exists());
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn manual_and_automatic_imports_share_one_destination() {
        let (tmp, mut source, root) = fixture();
        source.browser = "Chromium";
        let initial = migrate(&root, &source, Options::default()).unwrap();
        let picked = selected(&source.dir).unwrap().remove(0);
        let repeat = migrate(&root, &picked, Options::default()).unwrap();
        assert_eq!(repeat.profile, initial.profile);
        assert_eq!(
            (repeat.bookmarks, repeat.history, repeat.settings),
            (0, 0, 0)
        );
        assert_eq!(files::subdirs(&root).unwrap().len(), 1);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn concurrent_profile_windows_claim_one_destination() {
        let (tmp, source, root) = fixture();
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        migrate(&root, &source, Options::default()).unwrap()
                    })
                })
                .collect();
            let results = jobs
                .into_iter()
                .map(|job| job.join().unwrap())
                .collect::<Vec<_>>();
            assert!(results.iter().all(|r| r.profile == "Chrome-Default"));
            assert_eq!(results.iter().map(|r| r.bookmarks).sum::<usize>(), 3);
            assert_eq!(results.iter().map(|r| r.history).sum::<usize>(), 2);
        });
        assert_eq!(files::subdirs(&root).unwrap().len(), 1);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn separate_account_bookmarks_merge_without_duplicate_links() {
        let (temp, src, dest) = fixture();
        let account = json!({"roots":{"bookmark_bar":{"children":[
            {"name":"Tech","children":[{"name":"Rust","url":"https://rust-lang.org"}]},
            {"name":"Account","url":"https://account.example/"}
        ]}}});
        fs::write(src.dir.join("AccountBookmarks"), account.to_string()).unwrap();
        let report = migrate(&dest, &src, Options::default()).unwrap();
        assert_eq!(report.bookmarks, 4);
        assert!(report.issues.is_empty());
        assert_eq!(
            migrate(&dest, &src, Options::default()).unwrap().bookmarks,
            0
        );
        let db = Store::open(Some(&dest.join(report.profile))).unwrap();
        assert_eq!(
            db.pages(data::List::Bookmarks, "account.example", 10)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.0.query_row(
                "SELECT COUNT(*) FROM bookmark_paths WHERE url='https://rust-lang.org/'",
                [],
                |row| row.get::<_, usize>(0)
            )
            .unwrap(),
            2
        );
        let only = temp.join("Google/Profile 4");
        fs::create_dir(&only).unwrap();
        fs::write(only.join("AccountBookmarks"), account.to_string()).unwrap();
        let profiles = selected(&temp.join("Google")).unwrap();
        assert_eq!(profiles.len(), 2);
        assert_eq!(
            migrate(&dest, &profiles[1], Options::default())
                .unwrap()
                .bookmarks,
            2
        );
        drop(db);
        fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn multiple_profiles_scoped_settings_and_no_symlinks() {
        let (tmp, src, root) = fixture();
        let parent = src.dir.parent().unwrap();
        for name in [
            "Profile 10",
            "Profile 2",
            "System Profile",
            "Guest Profile",
            "Profile xx",
        ] {
            fs::create_dir(parent.join(name)).unwrap();
            fs::write(parent.join(name).join("Preferences"), "{}").unwrap();
        }
        symlink(&src.dir, parent.join("Profile 3")).unwrap();
        let list = selected(parent).unwrap();
        assert_eq!(
            list.iter().map(Source::folder).collect::<Vec<_>>(),
            ["Default", "Profile 2", "Profile 10"]
        );
        assert_eq!(selected(&src.dir).unwrap().len(), 1);
        let opts = Options {
            history: false,
            settings: false,
            extensions: false,
            bookmarks: true,
        };
        for src in list.iter() {
            let r = migrate(&root, src, opts).unwrap();
            assert_eq!(r.settings + r.history + r.extensions, 0);
        }
        assert_eq!(files::subdirs(&root).unwrap().len(), 3);
        let r = migrate(&root, &src, Options::default()).unwrap();
        assert_eq!((r.history, r.bookmarks), (2, 0));
        assert!(r.settings > 0);
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn open_browser_hint_is_advisory_and_does_not_follow_links() {
        let (tmp, src, root) = fixture();
        let marker = src.dir.parent().unwrap().join("SingletonLock");
        assert_eq!(src.history_activity(), HistoryActivity::Idle);
        symlink("synthetic-browser-123", &marker).unwrap();
        assert_eq!(src.history_activity(), HistoryActivity::BrowserOpen);
        let saved = migrate(&root, &src, Options::default()).unwrap();
        assert_eq!(saved.history, 2);
        assert!(saved
            .issues
            .iter()
            .any(|issue| issue.contains("saved history")));
        assert_eq!(
            fs::read_link(&marker).unwrap(),
            Path::new("synthetic-browser-123")
        );
        let no_visits = migrate(
            &root,
            &src,
            Options {
                history: false,
                ..Options::default()
            },
        )
        .unwrap();
        assert!(!no_visits
            .issues
            .iter()
            .any(|issue| issue.contains("saved history")));
        fs::remove_file(src.dir.join("History")).unwrap();
        assert_eq!(src.history_activity(), HistoryActivity::Idle);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn a_final_write_can_outlive_the_chrome_process_marker() {
        let (tmp, src, _) = fixture();
        let marker = src.dir.parent().unwrap().join("SingletonLock");
        symlink("fixture-456", &marker).unwrap();
        let db = Connection::open(src.dir.join("History")).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=TRUNCATE; BEGIN; UPDATE urls SET title='Last visit';",
        )
        .unwrap();
        assert_eq!(src.history_activity(), HistoryActivity::BrowserOpen);
        fs::remove_file(marker).unwrap();
        assert_eq!(src.history_activity(), HistoryActivity::PendingWrite);
        db.execute_batch("COMMIT").unwrap();
        assert_eq!(src.history_activity(), HistoryActivity::Idle);
        drop(db);
        let journal = src.dir.join("History-journal");
        fs::remove_file(&journal).unwrap();
        symlink(src.dir.join("History"), &journal).unwrap();
        assert_eq!(src.history_activity(), HistoryActivity::Idle);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn locked_history_retains_other_sections_and_allows_retry() {
        let (tmp, src, root) = fixture();
        let guard = Connection::open(src.dir.join("History")).unwrap();
        guard.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let r = migrate(&root, &src, Options::default()).unwrap();
        assert_eq!((r.bookmarks, r.history), (3, 0));
        assert!(r.issues[0].contains("Close Chrome"));
        assert!(!r.issues[0].contains("No Chrome history table"));
        drop(guard);
        let retry = migrate(&root, &src, Options::default()).unwrap();
        assert_eq!((retry.bookmarks, retry.history), (0, 2));
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn malformed_sources_do_not_break_or_leak_data() {
        let (tmp, src, root) = fixture();
        fs::write(src.dir.join("Bookmarks"), "{").unwrap();
        fs::remove_file(src.dir.join("History")).unwrap();
        symlink(src.dir.join("Login Data"), src.dir.join("History")).unwrap();
        let r = migrate(&root, &src, Options::default()).unwrap();
        assert_eq!(r.issues.len(), 2);
        assert!(r.settings > 0);
        assert_eq!(r.history + r.bookmarks, 0);
        fs::remove_dir_all(tmp).unwrap();
    }
}
