//! One-way local history updates. The checkpoint identifies a file and
//! the last Chrome visit seen, without retaining its path or its contents.
use super::{stamp, Source, CHROME_EPOCH};
use crate::{
    data::{self, Store},
    files,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{fs, os::unix::fs::MetadataExt, path::Path, time::Duration};

pub const AUTO: &str = "chrome_history_startup";
pub const LINK: &str = "chrome_history_link";

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    device: u64,
    inode: u64,
    visit: i64,
    row: i64,
}

impl Checkpoint {
    fn new(file: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(file).context("Chrome history is unavailable")?;
        ensure!(meta.is_file(), "Choose a regular Chrome profile");
        Ok(Self {
            device: meta.dev(),
            inode: meta.ino(),
            visit: 0,
            row: 0,
        })
    }

    fn same_file(&self, other: &Self) -> bool {
        (self.device, self.inode) == (other.device, other.inode)
    }
}

fn open(file: &Path) -> Result<Connection> {
    ensure!(files::regular(file), "Not a regular History database");
    for name in ["History-wal", "History-shm", "History-journal"] {
        let sidecar = file.with_file_name(name);
        ensure!(
            !sidecar.is_symlink(),
            "Unexpected link in the History database"
        );
    }
    let src = Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    src.busy_timeout(Duration::from_millis(600))?;
    src.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;BEGIN")?;
    // Keep a lock or I/O error distinct from an unsupported database.
    let has_urls: bool = src.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='urls' AND type='table')",
        [],
        |r| r.get(0),
    )?;
    ensure!(has_urls, "No Chrome history table found");
    Ok(src)
}

// Stream full imports. For a refresh, order by timestamp and row so a
// bounded read can resume without missing visits with identical times.
fn read(
    file: &Path,
    cursor: &mut Checkpoint,
    refresh: bool,
    mut receive: impl FnMut(&str, &str, i64) -> Result<()>,
) -> Result<bool> {
    let source = open(file)?;
    ensure!(
        cursor.same_file(&Checkpoint::new(file)?),
        "The Chrome history file changed. Import the profile again to reconnect."
    );
    let mut sql = String::from(
        "SELECT url,substr(coalesce(title,''),1,512),last_visit_time,rowid FROM urls
         WHERE typeof(last_visit_time)='integer' AND last_visit_time>0
         AND (last_visit_time,rowid)>(?1,?2) AND last_visit_time<=?3
         AND typeof(url)='text' AND length(url)<=65536",
    );
    if refresh {
        sql.push_str(" ORDER BY last_visit_time,rowid LIMIT 5001");
    }
    let mut query = source.prepare(&sql)?;
    let mut rows = query.query(params![
        cursor.visit,
        cursor.row,
        glib::real_time() + CHROME_EPOCH
    ])?;
    let mut bytes = 0;
    let mut scanned = 0;
    while let Some(row) = rows.next()? {
        if refresh && (scanned == 5000 || bytes >= 16 * 1024 * 1024) {
            return Ok(true);
        }
        scanned += 1;
        let (visit, id) = (row.get::<_, i64>(2)?, row.get::<_, i64>(3)?);
        if (visit, id) > (cursor.visit, cursor.row) {
            cursor.visit = visit;
            cursor.row = id;
        }
        let Some(url) = row.get_ref(0)?.as_str().ok().and_then(data::reusable_url) else {
            continue;
        };
        let title = files::clean(row.get_ref(1)?.as_str().unwrap_or(""), 512);
        bytes += url.as_str().len() + title.len();
        receive(url.as_str(), &title, stamp(visit))?;
    }
    Ok(false)
}

// Keep a newer local visit when Chrome last saw the same page earlier.
const MERGE: &str = "INSERT INTO pages VALUES ('History',?,?,?)
    ON CONFLICT(list,url) DO UPDATE SET stamp=excluded.stamp,title=excluded.title
    WHERE excluded.stamp>pages.stamp";

pub(super) fn import(db: &Store, file: &Path) -> Result<usize> {
    let mut cursor = Checkpoint::new(file)?;
    let mut insert = db.0.prepare_cached(MERGE)?;
    let mut count = 0;
    read(file, &mut cursor, false, |url, title, time| {
        count += insert.execute(params![url, title, time])?;
        Ok(())
    })?;
    if db.flag("history", true) {
        let previous = serde_json::from_str::<Checkpoint>(&db.get(LINK, "")).ok();
        if previous.is_none_or(|old| !old.same_file(&cursor)) {
            db.set(AUTO, "0")?;
        }
        db.set(LINK, &serde_json::to_string(&cursor)?)?;
    }
    Ok(count)
}

pub fn matching<'a>(sources: &'a [Source], key: &str) -> Option<&'a Source> {
    sources.iter().find(|source| source.fingerprint() == key)
}

pub struct ResultCount {
    pub changed: usize,
    pub more: bool,
    pub may_have_pending_visits: bool,
}

pub fn refresh(dir: &Path, automatic: bool) -> Result<ResultCount> {
    let db = Store(Connection::open_with_flags(
        dir.join("browser.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?);
    check(&db, automatic)?;
    Batch::read_from(&db, automatic, &super::discover())?.apply(&db)
}

fn check(db: &Store, automatic: bool) -> Result<()> {
    ensure!(
        db.flag("history", true)
            && (!automatic || db.flag(AUTO, false))
            && !db.get(LINK, "").is_empty(),
        "History refresh is off for this profile."
    );
    Ok(())
}

struct Batch {
    automatic: bool,
    key: String,
    file: std::path::PathBuf,
    previous: String,
    cursor: Checkpoint,
    visits: Vec<(String, String, i64)>,
    more: bool,
    may_have_pending_visits: bool,
}

impl Batch {
    fn read_from(db: &Store, automatic: bool, sources: &[Source]) -> Result<Self> {
        check(db, automatic)?;
        let key = db.get("import_source", "");
        let source = matching(sources, &key).context(
            "The original profile was not found. Choose its folder in Import browser data.",
        )?;
        let file = source.dir.join("History");
        let may_have_pending_visits = source.history_activity() != super::HistoryActivity::Idle;
        let previous = db.get(LINK, "");
        let mut cursor: Checkpoint = serde_json::from_str(&previous)?;
        let mut visits = Vec::new();
        let more = read(&file, &mut cursor, true, |url, title, time| {
            visits.push((url.to_owned(), title.to_owned(), time));
            Ok(())
        })
        .map_err(|error| {
            if matches!(
                error
                    .downcast_ref::<rusqlite::Error>()
                    .and_then(|e| e.sqlite_error_code()),
                Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
            ) {
                error.context(format!("Close {} and choose Refresh now.", source.browser))
            } else {
                error
            }
        })?;

        Ok(Self {
            automatic,
            key,
            file,
            previous,
            cursor,
            visits,
            more,
            may_have_pending_visits,
        })
    }

    fn apply(self, db: &Store) -> Result<ResultCount> {
        let Self {
            automatic,
            key,
            file,
            previous,
            cursor,
            visits,
            more,
            may_have_pending_visits,
        } = self;
        // Take the destination write lock only after reading the source. If
        // someone cleared history, changed the link or opted out, discard the read.
        let tx = rusqlite::Transaction::new_unchecked(&db.0, TransactionBehavior::Immediate)?;
        check(db, automatic)?;
        ensure!(
            db.get("import_source", "") == key
                && db.get(LINK, "") == previous
                && cursor.same_file(&Checkpoint::new(&file)?),
            "The history source changed during refresh."
        );
        let mut insert = db.0.prepare_cached(MERGE)?;
        let mut changed = 0;
        for (url, title, time) in visits {
            changed += insert.execute(params![url, title, time])?;
        }
        db.set(LINK, &serde_json::to_string(&cursor)?)?;
        tx.commit()?;
        Ok(ResultCount {
            changed,
            more,
            may_have_pending_visits,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::List::{Bookmarks, History};

    fn fixture() -> (Source, Connection, Store) {
        let dir = files::fixture("visit-refresh");
        fs::create_dir_all(&dir).unwrap();
        let source = Source {
            dir,
            browser: "Chrome",
        };
        let file = source.dir.join("History");
        let chrome = Connection::open(&file).unwrap();
        chrome
            .execute_batch(
                "CREATE TABLE urls(url TEXT,title TEXT,last_visit_time INTEGER);
            INSERT INTO urls VALUES ('https://first.example/','First',13340568000000001),
               ('https://other.example/','Other',13340568000000002);",
            )
            .unwrap();
        let db = Store::open(None).unwrap();
        db.set("import_source", &source.fingerprint()).unwrap();
        assert_eq!(import(&db, &file).unwrap(), 2);
        (source, chrome, db)
    }

    fn fetch(db: &Store, source: &Source, auto: bool) -> Result<Batch> {
        Batch::read_from(db, auto, std::slice::from_ref(source))
    }

    #[test]
    fn only_new_visits_merge_and_newer_local_titles_win() {
        let (source, chrome, db) = fixture();
        assert!(!db.flag(AUTO, true));
        assert!(fetch(&db, &source, true).is_err());
        assert!(!db.get(LINK, "").contains("example"));
        assert!(!db.get(LINK, "").contains(&*source.dir.to_string_lossy()));
        db.save(History, "https://other.example/", "Newer in Bomby")
            .unwrap();
        chrome
            .execute_batch(
                "UPDATE urls SET title='New visit',last_visit_time=13340568000000003;
            INSERT INTO urls VALUES
            ('https://third.example/','Third',13340568000000004),
            ('https://www.google.com/sorry/index','Challenge',13340568000000005),
            ('https://redirect.example/?code=omit','Callback',13340568000000006),
            ('https://future.example/','Future',9223372036854775807);",
            )
            .unwrap();
        let before = fs::read(source.dir.join("History")).unwrap();
        let read = fetch(&db, &source, false).unwrap();
        assert_eq!(read.visits.len(), 3);
        assert_eq!(read.apply(&db).unwrap().changed, 2);
        let items = db.pages(History, "", 10).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].1, "Newer in Bomby");
        assert_eq!(items[1].1, "Third");
        assert_eq!(items[2].1, "New visit");
        db.remove(History, Some("https://third.example/")).unwrap();
        assert!(fetch(&db, &source, false).unwrap().visits.is_empty());
        assert_eq!(fs::read(source.dir.join("History")).unwrap(), before);
        fs::remove_dir_all(source.dir).unwrap();
    }

    #[test]
    fn a_locked_source_keeps_the_checkpoint_and_explains_how_to_retry() {
        let (source, chrome, db) = fixture();
        let previous = db.get(LINK, "");
        chrome
            .execute_batch(
                "BEGIN EXCLUSIVE;
            INSERT INTO urls VALUES ('https://pending.example/', 'New', 13340568000000009);",
            )
            .unwrap();
        let error = fetch(&db, &source, false).err().unwrap();
        assert!(error
            .to_string()
            .contains("Close Chrome and choose Refresh now"));
        assert_eq!(db.get(LINK, ""), previous);
        chrome.execute_batch("COMMIT").unwrap();
        let update = fetch(&db, &source, false).unwrap().apply(&db).unwrap();
        assert_eq!(update.changed, 1);
        assert_ne!(db.get(LINK, ""), previous);
        fs::remove_dir_all(source.dir).unwrap();
    }

    #[test]
    fn clearing_and_opt_out_discard_pending_work() {
        let (source, chrome, db) = fixture();
        db.set(AUTO, "1").unwrap();
        db.save(Bookmarks, "https://kept.example/", "Keep me")
            .unwrap();
        chrome
            .execute(
                "INSERT INTO urls VALUES ('https://extra.example/','Extra',13340568000000009)",
                [],
            )
            .unwrap();
        let pending = fetch(&db, &source, true).unwrap();
        db.set(AUTO, "0").unwrap();
        assert!(pending.apply(&db).is_err());
        assert_eq!(db.pages(History, "", 10).unwrap().len(), 2);
        db.set(AUTO, "1").unwrap();
        let pending = fetch(&db, &source, true).unwrap();
        db.change_setting("history", "0").unwrap();
        db.change_setting("history", "1").unwrap();
        assert!(pending.apply(&db).is_err());
        assert_eq!(db.pages(History, "", 10).unwrap().len(), 2);
        assert!(!db.flag(AUTO, false));
        assert!(fetch(&db, &source, false).is_err());
        import(&db, &source.dir.join("History")).unwrap();
        chrome
            .execute(
                "INSERT INTO urls VALUES ('https://later.example/','Later',13340568000000011)",
                [],
            )
            .unwrap();
        let pending = fetch(&db, &source, false).unwrap();
        db.clear_history().unwrap();
        assert!(pending.apply(&db).is_err());
        assert!(db.pages(History, "", 10).unwrap().is_empty());
        assert_eq!(db.pages(Bookmarks, "", 10).unwrap().len(), 1);
        assert!(db.get(LINK, "").is_empty());
        fs::remove_dir_all(source.dir).unwrap();
    }

    #[test]
    fn never_follow_a_replaced_or_different_profile() {
        let (source, _chrome, db) = fixture();
        let (other, _second, _) = fixture();
        db.set(AUTO, "1").unwrap();
        assert!(fetch(&db, &other, true).is_err());
        let batch = fetch(&db, &source, true).unwrap();
        let file = source.dir.join("History");
        fs::rename(&file, source.dir.join("older")).unwrap();
        fs::copy(other.dir.join("History"), &file).unwrap();
        assert!(batch.apply(&db).is_err());
        assert!(fetch(&db, &source, true).is_err());
        import(&db, &file).unwrap();
        assert!(!db.flag(AUTO, true));
        fs::remove_dir_all(source.dir).unwrap();
        fs::remove_dir_all(other.dir).unwrap();
    }

    #[test]
    fn refresh_can_resume_a_bounded_batch_at_the_same_timestamp() {
        let (source, chrome, db) = fixture();
        chrome.execute_batch("WITH RECURSIVE items(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM items WHERE n<5002)
            INSERT INTO urls SELECT 'https://batch.example/'||n,'Batch',13340568000000002 FROM items;").unwrap();
        let a = fetch(&db, &source, false).unwrap();
        let raced = fetch(&db, &source, false).unwrap();
        let first = a.apply(&db).unwrap();
        assert_eq!(first.changed, 5000);
        assert!(first.more);
        assert!(raced.apply(&db).is_err());
        let second = fetch(&db, &source, false).unwrap().apply(&db).unwrap();
        assert_eq!(second.changed, 2);
        assert!(!second.more);
        assert!(fetch(&db, &source, false).unwrap().visits.is_empty());
        fs::remove_dir_all(source.dir).unwrap();
    }
}
