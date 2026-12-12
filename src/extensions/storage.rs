//! A small local-only StorageArea implementation. There is no shared bridge
//! in the page world, and no operation accepts a DB path or extension identity.
use crate::{data::Store, profile::Profile};
use anyhow::{bail, ensure, Context, Result};
use glib::{prelude::*, translate::ToGlibPtr};
use javascriptcore::{Value as JsValue, ValueExt};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{collections::BTreeSet, rc::Rc};
use webkit2gtk::{ffi, UserContentManager, UserContentManagerExt};

const QUOTA: usize = 10 * 1024 * 1024;
const MAX_KEYS: usize = 8192;

#[derive(Deserialize)]
struct Operation {
    method: String,
    #[serde(default)]
    argument: Value,
}

fn keys(arg: &Value) -> Result<BTreeSet<&str>> {
    let list: BTreeSet<_> = match arg {
        Value::Array(values) => values
            .iter()
            .map(|value| value.as_str().context("Expected a key"))
            .collect::<Result<_>>()?,
        Value::String(key) => [key.as_str()].into_iter().collect(),
        Value::Object(map) => map.keys().map(String::as_str).collect(),
        _ => bail!("Expected a key or a list of keys"),
    };
    ensure!(list.len() <= MAX_KEYS, "Too many keys");
    Ok(list)
}

fn read(db: &Store, name: &str, op: Operation) -> Result<Value> {
    let arg = &op.argument;
    let selected = (!arg.is_null()).then(|| keys(arg)).transpose()?;
    let mut values = arg.as_object().cloned().unwrap_or_default();
    let mut names = Vec::new();
    let mut bytes = 0;
    let mut query =
        db.0.prepare_cached("SELECT key,value FROM extension_storage WHERE extension=?")?;
    let mut rows = query.query([name])?;
    while let Some(row) = rows.next()? {
        let key = row.get_ref(0)?.as_str()?;
        if selected.as_ref().is_some_and(|s| !s.contains(key)) {
            continue;
        }
        let text = row.get_ref(1)?.as_str()?;
        match op.method.as_str() {
            "get" => {
                values.insert(key.to_owned(), serde_json::from_str(text)?);
            }
            "getKeys" => names.push(key.to_owned()),
            _ => bytes += key.len() + text.len(),
        }
    }
    Ok(match op.method.as_str() {
        "get" => Value::Object(values),
        "getKeys" => json!(names),
        _ => json!(bytes),
    })
}

fn write(db: &Store, name: &str, items: &Map<String, Value>) -> Result<()> {
    ensure!(items.len() <= MAX_KEYS, "Too many keys");
    let mut insert = db.0.prepare_cached(
        "INSERT INTO extension_storage VALUES (?1,?2,?3)
         ON CONFLICT(extension,key) DO UPDATE SET value=excluded.value",
    )?;
    for (key, value) in items {
        insert.execute(params![name, key, serde_json::to_string(value)?])?;
    }
    let (keys, bytes): (usize, usize) = db.0.query_row(
        "SELECT count(*), coalesce(sum(length(CAST(key AS BLOB))+length(CAST(value AS BLOB))),0)
         FROM extension_storage WHERE extension=?",
        [name],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    ensure!(keys <= MAX_KEYS && bytes <= QUOTA, "Storage quota exceeded");
    Ok(())
}

fn execute(db: &Store, name: &str, message: &str) -> Result<Value> {
    ensure!(message.len() <= QUOTA + 4096, "Storage request too large");
    let op: Operation = serde_json::from_str(message)?;
    let tx = db.0.unchecked_transaction()?;
    let enabled = db.0.query_row(
        "SELECT enabled FROM extensions WHERE name=?",
        [name],
        |row| row.get::<_, bool>(0),
    )?;
    ensure!(enabled, "Extension is disabled");
    match op.method.as_str() {
        "get" | "getBytesInUse" | "getKeys" => {
            let value = read(db, name, op)?;
            tx.commit()?;
            return Ok(json!({"ok":true,"value":value}));
        }
        "set" => write(
            db,
            name,
            op.argument.as_object().context("Expected an object")?,
        )?,
        "remove" => {
            ensure!(!op.argument.is_object(), "Expected keys");
            let mut del =
                db.0.prepare_cached("DELETE FROM extension_storage WHERE extension=? AND key=?")?;
            for key in keys(&op.argument)? {
                del.execute([name, key])?;
            }
        }
        "clear" => {
            db.0.execute("DELETE FROM extension_storage WHERE extension=?", [name])?;
        }
        _ => bail!("Unknown operation"),
    }
    tx.commit()?;
    Ok(json!({"ok":true}))
}

// webkit2gtk 2.0 exposes the WebKit 2.40 reply API through its sys bindings
// but omits the boxed reply wrapper from its high-level signal definitions.
glib::wrapper! {
    struct Reply(Shared<ffi::WebKitScriptMessageReply>);
    match fn {
        ref => |ptr| ffi::webkit_script_message_reply_ref(ptr),
        unref => |ptr| ffi::webkit_script_message_reply_unref(ptr),
        type_ => || ffi::webkit_script_message_reply_get_type(),
    }
}

impl Reply {
    fn send(&self, value: &JsValue) {
        // SAFETY: Both objects are borrowed, live GLib wrappers. WebKit
        // synchronously accepts one reply on the signal's GTK main thread.
        unsafe {
            ffi::webkit_script_message_reply_return_value(
                self.to_glib_none().0,
                value.to_glib_none().0,
            );
        }
    }
}

pub struct Channel {
    manager: UserContentManager,
    channel: String,
    world: Option<String>,
    signal: Option<glib::SignalHandlerId>,
}

impl Channel {
    pub fn register(
        profile: &Rc<Profile>,
        manager: &UserContentManager,
        world: Option<&str>,
        name: &str,
    ) -> Result<Self> {
        ensure!(
            !profile.private(),
            "Extension storage is disabled in private sessions"
        );
        let channel = format!(
            "bombyStorage{}",
            glib::uuid_string_random().replace('-', "")
        );
        let user = Rc::downgrade(profile);
        let revision = profile.extension_revision.get();
        let extension = name.to_owned();
        let signal = manager.connect_local(
            &format!("script-message-with-reply-received::{channel}"),
            false,
            move |values| {
                let Ok(reply) = values[2].get::<Reply>() else {
                    return Some(false.to_value());
                };
                let Ok(input) = values[1].get::<JsValue>() else {
                    return Some(false.to_value());
                };
                let Some(context) = input.context() else {
                    return Some(false.to_value());
                };
                let output = user
                    .upgrade()
                    .filter(|profile| {
                        input.is_string() && revision == profile.extension_revision.get()
                    })
                    .and_then(|profile| execute(&profile.db, &extension, &input.to_str()).ok())
                    .unwrap_or_else(|| json!({"ok":false}));
                reply.send(&JsValue::new_string(&context, Some(&output.to_string())));
                Some(true.to_value())
            },
        );
        let registered = match world {
            Some(name) => manager.register_script_message_handler_with_reply(&channel, name),
            // The high-level binding misses the nullable argument. Only
            // standalone extension popups use the default script world.
            // SAFETY: WebKit accepts a null default world, and the manager
            // and NUL-terminated channel are borrowed for this call only.
            None => unsafe {
                ffi::webkit_user_content_manager_register_script_message_handler_with_reply(
                    manager.to_glib_none().0,
                    channel.to_glib_none().0,
                    std::ptr::null(),
                ) != glib::ffi::GFALSE
            },
        };
        if !registered {
            manager.disconnect(signal);
            bail!("Could not start isolated extension storage.");
        }
        Ok(Self {
            manager: manager.clone(),
            channel,
            world: world.map(str::to_owned),
            signal: Some(signal),
        })
    }

    pub fn script(&self) -> String {
        include_str!("local.js").replace("__BOMBY_CHANNEL__", &self.channel)
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        if let Some(world) = &self.world {
            self.manager
                .unregister_script_message_handler_in_world(&self.channel, world);
        } else {
            self.manager
                .unregister_script_message_handler(&self.channel);
        }
        if let Some(signal) = self.signal.take() {
            self.manager.disconnect(signal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_storage_is_scoped_revocable_and_removed_on_uninstall() {
        let db = Store::open(None).unwrap();
        db.0.execute_batch("INSERT INTO extensions VALUES ('One','{}',1),('Two','{}',1);")
            .unwrap();
        let run = |name, method, argument| {
            execute(
                &db,
                name,
                &json!({"method":method, "argument":argument}).to_string(),
            )
        };
        run("One", "set", json!({"x":3, "y":[true]})).unwrap();
        assert_eq!(run("Two", "get", Value::Null).unwrap()["value"], json!({}));
        assert_eq!(
            run("One", "get", json!({"x":100,"z":"absent"})).unwrap()["value"],
            json!({"x":3,"z":"absent"})
        );
        assert_eq!(
            run("One", "getBytesInUse", json!(["x"])).unwrap()["value"],
            2
        );
        run("One", "remove", json!("y")).unwrap();
        assert_eq!(
            run("One", "getKeys", Value::Null).unwrap()["value"],
            json!(["x"])
        );
        assert!(run("One", "set", json!(["bad"])).is_err());
        db.0.execute("UPDATE extensions SET enabled=0 WHERE name='One'", [])
            .unwrap();
        assert!(run("One", "get", Value::Null).is_err());
        db.0.execute("DELETE FROM extensions WHERE name='One'", [])
            .unwrap();
        assert_eq!(
            db.0.query_row("SELECT COUNT(*) FROM extension_storage", [], |row| row
                .get::<_, usize>(0))
                .unwrap(),
            0
        );
    }
}
