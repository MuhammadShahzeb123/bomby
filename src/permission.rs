//! Permission defaults and user-requested blocks. Only negative site decisions
//! are saved. WebKit owns the lifetime of access granted to a page.
use crate::data::Store;
use anyhow::{ensure, Result};
use rusqlite::params;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Permission {
    Embedded,
    Location,
    Notifications,
    Camera,
    Microphone,
}
use Permission::*;

pub const ALL: [Permission; 5] = [Embedded, Location, Notifications, Camera, Microphone];

impl Permission {
    pub fn key(self) -> &'static str {
        match self {
            Embedded => "ask_storage",
            Location => "ask_location",
            Notifications => "ask_notifications",
            Camera => "ask_camera",
            Microphone => "ask_microphone",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Embedded => "Embedded sign-ins and site data",
            Location => "Location",
            Notifications => "Notifications",
            Camera => "Camera",
            Microphone => "Microphone",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Embedded => "Let embedded sites ask to use their own cookies. WebKit decides when a request is eligible.",
            Location => "Let pages ask for your location.",
            Notifications => "Let pages ask to show brief messages inside Bomby.",
            Camera => "Let pages ask to use your camera.",
            Microphone => "Let pages ask to use your microphone.",
        }
    }

    pub fn can_ask(self, db: &Store, origin: &str) -> bool {
        db.flag(self.key(), true)
            && matches!(
                db.0.query_row(
                    "SELECT NOT EXISTS(SELECT 1 FROM site_blocks WHERE origin=? AND permission=?)",
                    [origin, self.key()],
                    |row| row.get::<_, bool>(0)
                ),
                Ok(true)
            )
    }
}

pub fn block(db: &Store, origin: &str, kinds: &[Permission]) -> Result<()> {
    ensure!(
        crate::data::web_url(origin)
            .is_some_and(|url| url.origin().ascii_serialization() == origin),
        "Invalid site origin"
    );
    let tx = db.0.unchecked_transaction()?;
    for kind in kinds {
        tx.execute(
            "INSERT OR IGNORE INTO site_blocks VALUES (?,?)",
            [origin, kind.key()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn list(db: &Store, filter: &str) -> Result<Vec<(String, Permission)>> {
    let mut stmt = db.0.prepare(
        "SELECT origin,permission FROM site_blocks WHERE instr(lower(origin),lower(?))>0
         ORDER BY origin,permission LIMIT 51",
    )?;
    let rows = stmt.query_map([filter], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
    let mut blocks = Vec::new();
    for row in rows {
        let (origin, key) = row?;
        if let Some(kind) = ALL.into_iter().find(|k| k.key() == key) {
            blocks.push((origin, kind));
        }
    }
    Ok(blocks)
}

pub fn reset(db: &Store, origin: &str, kind: Permission) -> Result<()> {
    db.0.execute(
        "DELETE FROM site_blocks WHERE origin=? AND permission=?",
        params![origin, kind.key()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_are_scoped_to_the_origin_profile_and_permission() {
        let profile = Store::open(None).unwrap();
        let other = Store::open(None).unwrap();
        let site = "https://a.example:8080";
        block(&profile, site, &[Camera, Microphone]).unwrap();
        block(&profile, site, &[Camera]).unwrap();
        assert_eq!(list(&profile, "A.EXAMPLE").unwrap().len(), 2);
        assert!(list(&profile, "%").unwrap().is_empty());
        assert!(!Camera.can_ask(&profile, site));
        assert!(Location.can_ask(&profile, site));
        assert!(Camera.can_ask(&profile, "https://a.example"));
        assert!(Camera.can_ask(&other, site));
        assert!(block(
            &profile,
            "https://a.example/path?secret=ignored",
            &[Embedded]
        )
        .is_err());
        reset(&profile, site, Camera).unwrap();
        assert!(Camera.can_ask(&profile, site));
        assert!(!Microphone.can_ask(&profile, site));
        profile.set(Camera.key(), "0").unwrap();
        assert!(!Camera.can_ask(&profile, "https://b.example"));
    }
}
