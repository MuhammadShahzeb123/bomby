use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};
use url::Url;

pub fn root() -> PathBuf {
    glib::user_data_dir().join("bomby/profiles")
}

fn valid_profile(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

pub fn profile_dir(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        valid_profile(name),
        "Use 1–32 letters, numbers, hyphens or underscores for the profile name."
    );
    let dir = root.join(name);
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    ensure!(
        !dir.is_symlink(),
        "Profile directories cannot be symbolic links."
    );
    Ok(dir)
}

// This choice belongs to the desktop, outside the individual profile stores.
// Resolving it must never create a stale or redirected profile directory.
const PREFERRED: &str = ".startup-profile";

fn existing_profile(root: &Path, name: &str) -> bool {
    valid_profile(name)
        && crate::files::directory(&root.join(name))
        && crate::files::regular(&root.join(name).join("browser.sqlite"))
}

pub fn startup_profile(root: &Path) -> String {
    crate::files::text(root, PREFERRED, 32)
        .ok()
        .filter(|s| existing_profile(root, s))
        .unwrap_or_else(|| "Default".into())
}

pub fn set_startup_profile(root: &Path, name: &str) -> Result<()> {
    ensure!(
        existing_profile(root, name),
        "Open an existing profile first."
    );
    let path = root.join(PREFERRED);
    ensure!(
        !path.is_symlink(),
        "The startup profile file cannot be a symbolic link."
    );
    glib::file_set_contents(path, name.as_bytes())?;
    Ok(())
}

pub fn profiles() -> Vec<(String, String)> {
    let mut profiles = vec![];
    for path in crate::files::subdirs(&root()).unwrap_or_default() {
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !valid_profile(name) || !crate::files::regular(&path.join("browser.sqlite")) {
            continue;
        }
        let label = Store::read_only(&path)
            .map(|store| store.get("display_name", name))
            .unwrap_or_else(|_| name.into());
        profiles.push((name.into(), label));
    }
    profiles
}

pub fn valid_language(lang: &str) -> bool {
    let mut pieces = lang.split('-');
    pieces
        .next()
        .is_some_and(|s| (2..=3).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphabetic()))
        && lang.len() <= 24
        && pieces
            .all(|s| (1..=8).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}

pub fn web_url(input: &str) -> Option<Url> {
    if input
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    let url = Url::parse(input).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}
pub fn zoom_host(uri: &str) -> Option<String> {
    Some(web_url(uri)?.host_str()?.to_owned())
}
pub const ENGINES: &[(&str, &str)] = &[
    ("Google", "https://www.google.com/search"),
    ("DuckDuckGo", "https://duckduckgo.com/"),
    ("Bing", "https://www.bing.com/search"),
    ("Brave", "https://search.brave.com/search"),
];
pub fn search_url(s: &str, engine: &str) -> Result<String> {
    let endpoint = ENGINES
        .iter()
        .find(|e| e.0 == engine)
        .unwrap_or(&ENGINES[0])
        .1;
    Ok(Url::parse_with_params(endpoint, [("q", s)])?.into())
}

pub fn internal(input: &str) -> Option<&str> {
    let key = input.trim_end_matches('/').strip_prefix("bomby://")?;
    let (page, section) = key.split_once('/').unwrap_or((key, ""));
    let ok = match page {
        "settings" => {
            section.len() <= 40
                && section
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        }
        "newtab" | "history" | "bookmarks" | "extensions" | "downloads" => section.is_empty(),
        _ => false,
    };
    ok.then_some(key)
}

fn challenge(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some("www.google.com" | "google.com" | "sorry.google.com")
        )
        && (url.path() == "/sorry" || url.path().starts_with("/sorry/"))
}

pub fn google_challenge(input: &str) -> bool {
    web_url(input).is_some_and(|url| challenge(&url))
}

/// Verification screens and common one-time sign-in callbacks may be visited
/// normally. Keep them out of automatic history, suggestions and restoration.
pub(crate) fn reusable_url(raw: &str) -> Option<Url> {
    fn temporary(params: &str) -> bool {
        url::form_urlencoded::parse(params.as_bytes()).any(|(key, _)| {
            matches!(
                key.to_ascii_lowercase().as_str(),
                "access_token"
                    | "id_token"
                    | "refresh_token"
                    | "samlresponse"
                    | "oauth_token"
                    | "session_token"
                    | "code"
            )
        })
    }
    if raw.len() > 65536 {
        return None;
    }
    let url = web_url(raw)?;
    if challenge(&url)
        || url.query().is_some_and(temporary)
        || url.fragment().is_some_and(|f| {
            temporary(f) || f.split_once('?').is_some_and(|(_, query)| temporary(query))
        })
    {
        return None;
    }
    Some(url)
}

pub fn resolve(input: &str, engine: &str) -> Result<String> {
    let s = input.trim();
    ensure!(!s.is_empty(), "Enter a URL or search.");
    if internal(s).is_some() {
        return Ok(s.to_owned());
    }
    if let Some(url) = web_url(s) {
        return Ok(url.into());
    }
    if let Some(question) = s.strip_prefix('?').filter(|v| !v.trim().is_empty()) {
        return search_url(question.trim(), engine);
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or_default();
    if let Some((scheme, _)) = host.split_once(':') {
        let scheme = scheme.to_ascii_lowercase();
        if matches!(
            scheme.as_str(),
            "site"
                | "filetype"
                | "inurl"
                | "intitle"
                | "intext"
                | "related"
                | "before"
                | "after"
                | "define"
                | "source"
        ) {
            return search_url(s, engine);
        }
        if matches!(
            scheme.as_str(),
            "javascript"
                | "file"
                | "data"
                | "about"
                | "blob"
                | "mailto"
                | "bomby"
                | "ftp"
                | "http"
                | "https"
                | "chrome"
        ) || s.contains("://") && !host.contains(char::is_whitespace)
        {
            bail!("Only HTTP, HTTPS and Bomby pages are supported. Please check the address.");
        }
    }
    if !host.contains(char::is_whitespace) && !host.contains('@') && !s.contains("://") {
        let local = host.split(':').next() == Some("localhost")
            || host.starts_with("[::1]")
            || host.starts_with("127.");
        let scheme = if local { "http" } else { "https" };
        if let Some(url) = web_url(&format!("{scheme}://{s}")) {
            if local || host.contains('.') || host.starts_with('[') || host.contains(':') {
                return Ok(url.into());
            }
        }
    }
    ensure!(
        !s.split_whitespace().next().unwrap_or("").contains("://"),
        "Invalid web address."
    );
    search_url(s, engine)
}

pub struct Store(pub Connection);
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum List {
    Bookmarks,
    History,
}
impl List {
    pub fn title(self) -> &'static str {
        match self {
            Self::Bookmarks => "Bookmarks",
            Self::History => "History",
        }
    }
}

impl Store {
    pub fn open(dir: Option<&Path>) -> Result<Self> {
        let db = match dir {
            Some(dir) => Connection::open(dir.join("browser.sqlite"))?,
            None => Connection::open_in_memory()?,
        };
        // An upgrade must either install every required object or roll back.
        // One transaction also avoids a separate flush for each CREATE.
        db.execute_batch("PRAGMA journal_mode=WAL;
            BEGIN;
            CREATE TABLE IF NOT EXISTS prefs(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS pages(list TEXT, url TEXT, title TEXT NOT NULL, stamp INTEGER NOT NULL, PRIMARY KEY(list,url));
            CREATE INDEX IF NOT EXISTS recent ON pages(list,stamp DESC);
            CREATE TABLE IF NOT EXISTS extensions(name TEXT PRIMARY KEY, contents TEXT NOT NULL, enabled INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS extension_pins(name TEXT PRIMARY KEY);
            CREATE TRIGGER IF NOT EXISTS remove_extension_pin AFTER DELETE ON extensions
                BEGIN DELETE FROM extension_pins WHERE name=old.name; END;
            CREATE TABLE IF NOT EXISTS extension_storage(extension TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(extension,key));
            CREATE TRIGGER IF NOT EXISTS remove_extension_storage AFTER DELETE ON extensions
                BEGIN DELETE FROM extension_storage WHERE extension=old.name; END;
            CREATE TABLE IF NOT EXISTS bookmark_paths(url TEXT NOT NULL,folder TEXT NOT NULL,toolbar INTEGER NOT NULL,PRIMARY KEY(url,folder,toolbar));
            CREATE TRIGGER IF NOT EXISTS remove_bookmark_paths AFTER DELETE ON pages WHEN old.list='Bookmarks'
                BEGIN DELETE FROM bookmark_paths WHERE url=old.url; END;
            CREATE TABLE IF NOT EXISTS transfers(path TEXT PRIMARY KEY, stamp INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS reading_list(
                url TEXT PRIMARY KEY, title TEXT NOT NULL, stamp INTEGER NOT NULL,
                is_read INTEGER NOT NULL DEFAULT 0 CHECK(is_read IN (0,1)));
            CREATE INDEX IF NOT EXISTS reading_order ON reading_list(is_read,stamp DESC);
            CREATE TABLE IF NOT EXISTS startup(position INTEGER PRIMARY KEY, url TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS site_zoom(host TEXT PRIMARY KEY, percent INTEGER NOT NULL CHECK(percent BETWEEN 30 AND 500));
            CREATE TABLE IF NOT EXISTS site_blocks(origin TEXT NOT NULL, permission TEXT NOT NULL, PRIMARY KEY(origin,permission));
            COMMIT;")?;
        Ok(Self(db))
    }
    pub fn read_only(dir: &Path) -> Result<Self> {
        Ok(Self(Connection::open_with_flags(
            dir.join("browser.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?))
    }
    pub fn get(&self, key: &str, default: &str) -> String {
        self.0
            .prepare_cached("SELECT value FROM prefs WHERE key=?")
            .and_then(|mut query| query.query_row([key], |r| r.get(0)))
            .unwrap_or_else(|_| default.into())
    }
    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.get(key, if default { "1" } else { "0" }) == "1"
    }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        self.0
            .execute("INSERT OR REPLACE INTO prefs VALUES (?,?)", [key, value])?;
        Ok(())
    }
    /// Settings affecting stored activity also invalidate any pending
    /// history refresh. Make that change atomic with the user's choice.
    pub fn change_setting(&self, key: &str, value: &str) -> Result<()> {
        let disable_history = key == "history" && value == "0";
        if !(disable_history || key == "startup" && value != "restore") {
            return self.set(key, value);
        }
        let tx = self.0.unchecked_transaction()?;
        self.set(key, value)?;
        if disable_history {
            self.disconnect_history()?;
        } else {
            tx.execute(
                "DELETE FROM prefs WHERE key IN ('session','session_active')",
                [],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn disconnect_history(&self) -> Result<()> {
        self.0.execute(
            "DELETE FROM prefs WHERE key IN ('session','session_active','pinned_tabs',
                'chrome_history_link','chrome_history_startup')",
            [],
        )?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.remove(List::History, None)?;
        self.disconnect_history()?;
        tx.commit()?;
        Ok(())
    }

    pub fn site_zoom(&self, host: &str) -> Option<i32> {
        self.0
            .prepare_cached("SELECT percent FROM site_zoom WHERE host=?")
            .and_then(|mut q| q.query_row([host], |row| row.get(0)))
            .ok()
    }

    pub fn set_site_zoom(&self, host: &str, percent: Option<i32>) -> Result<()> {
        if let Some(value) = percent {
            self.0.execute(
                "INSERT OR REPLACE INTO site_zoom VALUES (?,?)",
                params![host, value],
            )?;
        } else {
            self.0
                .execute("DELETE FROM site_zoom WHERE host=?", [host])?;
        }
        Ok(())
    }

    pub fn zoom_levels(&self, query: &str) -> Result<Vec<(String, i32)>> {
        let mut stmt = self.0.prepare(
            "SELECT host,percent FROM site_zoom WHERE instr(host,?)>0 ORDER BY host LIMIT 51",
        )?;
        let rows = stmt.query_map([query.trim().to_ascii_lowercase()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn contains(&self, list: List, url: &str) -> bool {
        self.0
            .prepare_cached("SELECT 1 FROM pages WHERE list=? AND url=?")
            .and_then(|mut query| query.query_row([list.title(), url], |_| Ok(())))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }
    pub fn remove(&self, list: List, url: Option<&str>) -> Result<()> {
        self.0.execute(
            "DELETE FROM pages WHERE list=?1 AND (?2 IS NULL OR url=?2)",
            params![list.title(), url],
        )?;
        Ok(())
    }
    pub fn save(&self, list: List, url: &str, title: &str) -> Result<()> {
        let url = if list == List::History {
            let Some(url) = reusable_url(url) else {
                return Ok(());
            };
            url
        } else {
            web_url(url).context("Only regular web pages can be saved.")?
        };
        self.0.execute(
            "INSERT OR REPLACE INTO pages VALUES (?,?,?,unixepoch('subsec')*1000000)",
            [list.title(), url.as_str(), title],
        )?;
        Ok(())
    }
    pub fn pages(&self, list: List, query: &str, limit: i64) -> Result<Vec<(String, String)>> {
        let mut stmt = self.0.prepare_cached(
            "SELECT url,title FROM pages WHERE list=?1
             AND (?2='' OR instr(lower(title||' '||url),lower(?2))>0)
             ORDER BY stamp DESC,rowid DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![list.title(), query, limit], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn toolbar(&self) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.0.prepare(
            "SELECT p.url,p.title,coalesce(b.folder,'') FROM pages p
             LEFT JOIN bookmark_paths b ON b.url=p.url
             WHERE p.list='Bookmarks' AND coalesce(b.toolbar,1)=1
             ORDER BY b.rowid IS NULL, b.rowid, p.stamp DESC LIMIT 500",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn startup_urls(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .0
            .prepare("SELECT url FROM startup ORDER BY position LIMIT 32")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let urls = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(urls
            .into_iter()
            .filter(|url| reusable_url(url).is_some())
            .collect())
    }

    pub fn set_startup(&self, urls: &[String]) -> Result<()> {
        ensure!(
            urls.len() <= 32 && urls.iter().all(|url| reusable_url(url).is_some()),
            "Use up to 32 HTTP or HTTPS addresses. Omit temporary sign-in and verification links."
        );
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM startup", [])?;
        for (index, url) in urls.iter().enumerate() {
            tx.execute(
                "INSERT INTO startup VALUES (?,?)",
                params![index as i64, url],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_links_can_open_but_are_not_recorded_or_reopened_at_startup() {
        let db = Store::open(None).unwrap();
        for link in [
            "https://www.google.com/sorry/index?continue=sample",
            "https://sorry.google.com/sorry/",
            "https://login.example/?client=1&%63ode=once",
            "https://login.example/#/callback?ID_TOKEN=once",
            "https://login.example/#SAMLResponse=once",
            "https://login.example/#access_token=once&scope=local",
        ] {
            assert!(web_url(link).is_some());
            assert!(reusable_url(link).is_none());
            db.save(List::History, link, "Verification").unwrap();
            assert!(db.set_startup(&[link.into()]).is_err());
        }
        assert!(db.pages(List::History, "", 10).unwrap().is_empty());
        for link in [
            "https://www.google.com/search?q=access_token",
            "https://accounts.google.com/",
            "https://docs.example/#about-code",
            "https://docs.example/sorry/",
        ] {
            assert!(reusable_url(link).is_some());
            db.save(List::History, link, "Regular page").unwrap();
        }
        assert_eq!(db.pages(List::History, "", 10).unwrap().len(), 4);
    }

    #[test]
    fn addresses_and_queries() {
        assert_eq!(
            resolve("rust-lang.org", "").unwrap(),
            "https://rust-lang.org/"
        );
        assert_eq!(
            resolve("localhost:9000/x", "").unwrap(),
            "http://localhost:9000/x"
        );
        assert_eq!(resolve("[::1]:8000", "").unwrap(), "http://[::1]:8000/");
        assert_eq!(
            resolve("cats & dogs", "DuckDuckGo").unwrap(),
            "https://duckduckgo.com/?q=cats+%26+dogs"
        );
        for bad in [
            "javascript:alert(1)",
            "file:///etc/hosts",
            "https://a:b@example.com",
            "data:text/plain,foo",
        ] {
            assert!(resolve(bad, "").is_err())
        }
    }
    #[test]
    fn search_and_local_pages_are_explicit() {
        for q in [
            "site:rust-lang.org smart pointers",
            "what time is 14:30",
            "read https://example.org",
        ] {
            assert_eq!(
                resolve(q, "Google").unwrap(),
                search_url(q, "Google").unwrap()
            );
        }
        assert_eq!(
            resolve("bomby://settings/appearance", "").unwrap(),
            "bomby://settings/appearance"
        );
        assert!(resolve("bomby://unknown", "").is_err());
        assert!(resolve("https://a:b@bad.test", "").is_err());
        assert!(google_challenge(
            "https://www.google.com/sorry/index?continue=123"
        ));
        assert!(!google_challenge(
            "https://google.com.other.org/sorry/index"
        ));
        assert!(!google_challenge("https://www.google.com/search?q=/sorry"));
    }
    #[test]
    fn profile_paths() {
        for name in [".", "../Test", "", "a/b", "a b", "a\\b"] {
            assert!(profile_dir(Path::new("/"), name).is_err());
        }
    }
    #[test]
    fn preferred_profile_must_exist_and_cannot_redirect() {
        let root = crate::files::fixture("preferred");
        assert_eq!(startup_profile(&root), "Default");
        assert!(set_startup_profile(&root, "../Other").is_err());
        assert!(set_startup_profile(&root, "Unknown").is_err());
        let dir = profile_dir(&root, "Chrome-Profile-2").unwrap();
        assert!(set_startup_profile(&root, "Chrome-Profile-2").is_err());
        drop(Store::open(Some(&dir)).unwrap());
        set_startup_profile(&root, "Chrome-Profile-2").unwrap();
        assert_eq!(startup_profile(&root), "Chrome-Profile-2");
        fs::rename(&dir, root.join("Moved")).unwrap();
        assert_eq!(startup_profile(&root), "Default");
        assert!(!dir.exists());
        std::os::unix::fs::symlink(root.join("Moved"), &dir).unwrap();
        assert_eq!(startup_profile(&root), "Default");
        assert!(set_startup_profile(&root, "Chrome-Profile-2").is_err());
        fs::write(root.join(PREFERRED), "../Moved").unwrap();
        assert_eq!(startup_profile(&root), "Default");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn bookmarks() {
        let db = Store::open(None).unwrap();
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF="https://example.org">A &amp; B</A><DT><A HREF="javascript:void()">Bad</A></DL>"#;
        assert_eq!(db.import(html).unwrap(), (List::Bookmarks, 1));
        assert_eq!(db.import(html).unwrap().1, 0);
        assert_eq!(
            db.pages(List::Bookmarks, "example", 10).unwrap()[0].1,
            "A & B"
        );
        assert_eq!(
            db.import(
                r#"{"roots":{"bar":{"children":[{"name":"Rust","url":"https://rust-lang.org"}]}}}"#
            )
            .unwrap()
            .1,
            1
        );
    }
    #[test]
    fn takeout_and_rollback() {
        let db = Store::open(None).unwrap();
        assert!(db
            .import(r#"{"Browser History":[{"url":"https://rollback.test"},"Encrypted"]}"#)
            .is_err());
        assert_eq!(db.import(r#"{"Browser History":[{"url":"https://a.test","time_usec":1},{"url":"https://b.test","time_usec":2}]}"#).unwrap().1,2);
        let rows = db.pages(List::History, "", 10).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "https://b.test/");
        db.remove(List::History, None).unwrap();
        assert!(db.pages(List::History, "", 10).unwrap().is_empty());
    }
}

#[test]
fn bulk_history_import() {
    use std::fmt::Write;
    let db = Store::open(None).unwrap();
    let mut json = String::from(r#"{"Browser History":["#);
    for n in 0..10_000 {
        if n > 0 {
            json.push(',');
        }
        write!(
            &mut json,
            r#"{{"title":"Page {n}","url":"https://example.test/{n}","time_usec":{n}}}"#
        )
        .unwrap();
    }
    json.push_str("]}");
    let start = std::time::Instant::now();
    assert_eq!(db.import(&json).unwrap(), (List::History, 10_000));
    eprintln!(
        "10,000 synthetic history URLs into in-memory SQLite in {:?}",
        start.elapsed()
    );
    assert_eq!(db.pages(List::History, "", 1).unwrap()[0].1, "Page 9999");
    assert_eq!(db.import(&json).unwrap().1, 0);
}
