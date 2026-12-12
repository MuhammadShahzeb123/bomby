//! A profile's reading list is independent of history and bookmarks.
use crate::{
    data::{self, Store},
    files,
};
use anyhow::{Context, Result};
use rusqlite::params;

pub struct Saved {
    pub url: String,
    pub title: String,
    pub is_read: bool,
}

impl Store {
    pub fn save_reading(&self, input: &str, title: &str, stamp: Option<i64>) -> Result<bool> {
        let url = data::reusable_url(input).context("Choose a regular web page to save.")?;
        let title = files::clean(title, 512);
        let mut stmt = self.0.prepare_cached(
            "INSERT OR IGNORE INTO reading_list(url,title,stamp) VALUES(?,?,coalesce(?,unixepoch()))",
        )?;
        Ok(stmt.execute(params![url.as_str(), title, stamp])? != 0)
    }

    pub fn in_reading(&self, url: &str) -> bool {
        self.0
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM reading_list WHERE url=?)",
                [url],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    pub fn reading_items(&self, filter: &str, limit: u32) -> Result<Vec<Saved>> {
        let mut stmt = self.0.prepare_cached(
            "SELECT url,title,is_read FROM reading_list WHERE ?1='' OR instr(lower(title||' '||url),lower(?1))>0
             ORDER BY is_read,stamp DESC,rowid DESC LIMIT ?2",
        )?;
        let items = stmt.query_map(params![filter, limit], |row| {
            Ok(Saved {
                url: row.get(0)?,
                title: row.get(1)?,
                is_read: row.get(2)?,
            })
        })?;
        Ok(items.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_reading(&self, url: &str, read: bool) -> Result<()> {
        self.0.execute(
            "UPDATE reading_list SET is_read=? WHERE url=?",
            params![read, url],
        )?;
        Ok(())
    }

    pub fn remove_reading(&self, url: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM reading_list WHERE url=?", [url])?;
        Ok(())
    }
}

#[test]
fn reading_is_independent_and_repeat_imports_preserve_read_state() {
    use crate::data::List;
    let db = Store::open(None).unwrap();
    let url = "https://example.org/";
    assert!(db
        .save_reading("https://example.org", "A & B", Some(500))
        .unwrap());
    assert!(db.in_reading(url));
    db.save(List::Bookmarks, url, "A bookmark").unwrap();
    db.mark_reading(url, true).unwrap();
    assert!(!db.save_reading(url, "Changed", None).unwrap());
    assert!(db
        .save_reading("https://example.net", "Next", Some(100))
        .unwrap());
    let items = db.reading_items("", 20).unwrap();
    assert_eq!(items.len(), 2);
    assert!(!items[0].is_read);
    assert!(items[1].is_read);
    assert_eq!(items[1].title, "A & B");
    assert_eq!(db.reading_items("A & b", 1).unwrap()[0].url, url);
    assert!(db.reading_items("%", 1).unwrap().is_empty());
    db.mark_reading(url, false).unwrap();
    assert_eq!(db.reading_items("", 1).unwrap()[0].url, url);
    db.remove_reading(url).unwrap();
    assert!(db.contains(List::Bookmarks, url));
    assert!(!db.in_reading(url));
    assert!(db.save_reading("file:///etc/hosts", "", None).is_err());
    assert!(db
        .save_reading("https://example.org/?code=one", "", None)
        .is_err());
    assert!(Store::open(None)
        .unwrap()
        .reading_items("", 1)
        .unwrap()
        .is_empty());
}
