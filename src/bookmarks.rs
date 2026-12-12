//! Bookmarks use one record per URL. Keep all folder placements attached when
//! editing an imported link, even when the same URL occurs in several folders.
use crate::{
    data::{self, Store},
    files,
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use std::{
    fs,
    io::{BufWriter, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

#[derive(Debug, PartialEq, Clone)]
pub struct Bookmark {
    pub url: String,
    pub name: String,
    pub folders: Vec<(String, bool)>,
}

impl Bookmark {
    pub fn load(db: &Store, url: &str) -> Result<Self> {
        let name =
            db.0.query_row(
                "SELECT title FROM pages WHERE list='Bookmarks' AND url=?",
                [url],
                |r| r.get(0),
            )
            .context("This bookmark no longer exists.")?;
        let mut query =
            db.0.prepare("SELECT folder,toolbar FROM bookmark_paths WHERE url=? ORDER BY rowid")?;
        let mut folders = query
            .query_map([url], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if folders.is_empty() {
            folders.push((String::new(), true));
        }
        Ok(Self {
            url: url.to_owned(),
            name,
            folders,
        })
    }

    pub fn save(&self, db: &Store, previous: Option<&Self>) -> Result<()> {
        let url = data::web_url(self.url.trim()).context("Enter a full HTTP or HTTPS address.")?;
        let url = url.as_str();
        let name = files::clean(&self.name, 512);
        ensure!(
            !self.folders.is_empty(),
            "Choose a folder for the bookmark."
        );
        let tx = db.0.unchecked_transaction()?;
        if let Some(old) = previous {
            ensure!(
                Self::load(db, &old.url)? == *old,
                "This bookmark changed in another window. Reopen it to edit."
            );
        }
        ensure!(
            previous.is_some_and(|p| p.url == url) || !db.contains(data::List::Bookmarks, url),
            "That address is already bookmarked."
        );
        if let Some(old) = previous {
            tx.execute(
                "UPDATE pages SET title=?,url=? WHERE list='Bookmarks' AND url=?",
                [&name, url, &old.url],
            )?;
            tx.execute("DELETE FROM bookmark_paths WHERE url=?", [&old.url])?;
        } else {
            db.save(data::List::Bookmarks, url, &name)?;
        }
        for (folder, bar) in &self.folders {
            let folder = folder.trim();
            ensure!(
                folder.split(" › ").count() <= 48
                    && folder.chars().count() <= 5000
                    && files::clean(folder, 5000) == folder,
                "Use a shorter folder path."
            );
            tx.execute(
                "INSERT OR IGNORE INTO bookmark_paths VALUES (?,?,?)",
                params![url, folder, bar],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn escape(text: &str) -> String {
    glib::markup_escape_text(text).to_string()
}

fn write_html(db: &Store, mut out: impl Write) -> Result<usize> {
    writeln!(out, "<!DOCTYPE NETSCAPE-Bookmark-file-1>")?;
    writeln!(
        out,
        r#"<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">"#
    )?;
    writeln!(out, "<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>")?;
    let mut query = db.0.prepare(
        "SELECT p.url,p.title,p.stamp,coalesce(b.folder,''),coalesce(b.toolbar,1)
         FROM pages AS p LEFT JOIN bookmark_paths AS b ON p.url=b.url
         WHERE p.list='Bookmarks' ORDER BY 5 DESC,4, b.rowid, p.stamp DESC",
    )?;
    let mut rows = query.query([])?;
    let mut stack: Vec<(String, bool)> = vec![];
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let url = row.get_ref(0)?.as_str()?;
        if data::web_url(url).is_none() {
            continue;
        }
        let title = row.get_ref(1)?.as_str()?;
        let stamp = row.get::<_, f64>(2)? as i64 / 1_000_000;
        let mut folders = Vec::new();
        if row.get::<_, bool>(4)? {
            folders.push(("Bookmarks bar".to_owned(), true));
        }
        folders.extend(
            row.get_ref(3)?
                .as_str()?
                .split(" › ")
                .filter(|s| !s.is_empty())
                .map(|s| (s.to_owned(), false)),
        );
        let depth = stack
            .iter()
            .zip(&folders)
            .take_while(|(a, b)| a == b)
            .count();
        for _ in depth..stack.len() {
            writeln!(out, "</DL><p>")?;
        }
        for (label, bar) in &folders[depth..] {
            let attr = if *bar {
                r#" PERSONAL_TOOLBAR_FOLDER="true""#
            } else {
                ""
            };
            writeln!(out, "<DT><H3{attr}>{}</H3>\n<DL><p>", escape(label))?;
        }
        stack = folders;
        writeln!(
            out,
            r#"<DT><A HREF="{}" ADD_DATE="{stamp}">{}</A>"#,
            escape(url),
            escape(title)
        )?;
        count += 1;
    }
    for _ in 0..=stack.len() {
        writeln!(out, "</DL><p>")?;
    }
    out.flush()?;
    Ok(count)
}

pub fn export(dir: &Path, file: &Path) -> Result<usize> {
    let db = Store::read_only(dir)?;
    let tmp = file.with_file_name(format!(".bomby-{}.tmp", glib::uuid_string_random()));
    let output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        let count = write_html(&db, BufWriter::new(&output))?;
        output.sync_all()?;
        fs::rename(&tmp, file)?;
        Ok(count)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn editing_preserves_folders_and_detects_conflicts() {
        let db = Store::open(None).unwrap();
        let first = Bookmark {
            url: "https://first.example/".into(),
            name: "First".into(),
            folders: vec![("Books".into(), true), ("Another".into(), false)],
        };
        let second = Bookmark {
            url: "https://second.example/".into(),
            ..first.clone()
        };
        first.save(&db, None).unwrap();
        second.save(&db, None).unwrap();
        assert!(second.save(&db, Some(&first)).is_err());
        assert_eq!(Bookmark::load(&db, &first.url).unwrap(), first);
        let renamed = Bookmark {
            name: "New title".into(),
            ..first.clone()
        };
        renamed.save(&db, Some(&first)).unwrap();
        assert!(first.save(&db, Some(&first)).is_err());
        let moved = Bookmark {
            url: "https://third.example/".into(),
            ..renamed.clone()
        };
        moved.save(&db, Some(&renamed)).unwrap();
        assert!(Bookmark::load(&db, &first.url).is_err());
        assert_eq!(Bookmark::load(&db, &moved.url).unwrap(), moved);
        assert_eq!(db.toolbar().unwrap().len(), 2);
    }

    #[test]
    fn exported_html_is_escaped_private_and_roundtrips_with_folders() {
        let root = files::fixture("bookmark-export");
        let db = Store::open(Some(&root)).unwrap();
        let link = Bookmark {
            url: "https://example.org/a?x=1&b=2".into(),
            name: "\"<script> & 'Title'".into(),
            folders: vec![("A & B › <C>".into(), true), ("Personal".into(), false)],
        };
        link.save(&db, None).unwrap();
        db.save(
            data::List::History,
            "https://history-only.example/",
            "private browsing record",
        )
        .unwrap();
        let output = root.join("bookmarks.html");
        assert_eq!(export(&root, &output).unwrap(), 2);
        let html = fs::read_to_string(&output).unwrap();
        assert!(!html.contains("<script>") && !html.contains("history-only"));
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let other = Store::open(None).unwrap();
        other.import_file(&output).unwrap();
        assert_eq!(Bookmark::load(&other, &link.url).unwrap(), link);
        fs::remove_dir_all(&root).unwrap();
    }
}
