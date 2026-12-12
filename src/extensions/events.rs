//! Change events are delivered via pending, isolated WebKit replies. A page
//! never receives a handler in its main world, and we never evaluate scripts
//! or send extension data to an unrelated tab to find listeners.
use anyhow::{ensure, Result};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

type Delivery = Box<dyn FnOnce(&str)>;
type Client = (String, String);
const MAX_CLIENTS: usize = 256;
const MAX_PENDING: usize = 48;
const MAX_BYTES: usize = 22 * 1024 * 1024;
const IDLE: &str = r#"{"ok":true,"value":null}"#;
const STOPPED: &str = r#"{"ok":false}"#;

struct Subscription {
    extension: String,
    updated: Instant,
    reply: Option<Delivery>,
    // Share serialized changes across listeners, including child frames.
    pending: VecDeque<Rc<str>>,
    bytes: usize,
}

#[derive(Default)]
pub struct Events {
    clients: RefCell<HashMap<Client, Subscription>>,
    sweeping: Cell<bool>,
}

impl Events {
    pub(super) fn interested(&self, extension: &str) -> bool {
        self.clients
            .borrow()
            .values()
            .any(|s| s.extension == extension)
    }

    pub(super) fn watch(
        self: &Rc<Self>,
        channel: &str,
        id: &str,
        extension: &str,
        deliver: impl FnOnce(&str) + 'static,
    ) -> Result<()> {
        ensure!(
            id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid client"
        );
        let mut clients = self.clients.borrow_mut();
        let key = (channel.into(), id.into());
        ensure!(
            clients.len() < MAX_CLIENTS || clients.contains_key(&key),
            "Too many listeners"
        );
        let s = clients.entry(key).or_insert_with(|| Subscription {
            extension: extension.to_owned(),
            updated: Instant::now(),
            reply: None,
            pending: VecDeque::new(),
            bytes: 0,
        });
        ensure!(
            s.extension == extension && s.reply.is_none(),
            "Duplicate listener"
        );
        s.updated = Instant::now();
        if let Some(message) = s.pending.pop_front() {
            s.bytes -= message.len();
            drop(clients);
            deliver(&message);
        } else {
            s.reply = Some(Box::new(deliver));
        }

        if !self.sweeping.replace(true) {
            let weak = Rc::downgrade(self);
            glib::timeout_add_seconds_local(60, move || {
                let Some(events) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                events.expire();
                if events.clients.borrow().is_empty() {
                    events.sweeping.set(false);
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        }
        Ok(())
    }

    pub(super) fn send(&self, extension: &str, message: Rc<str>) {
        let mut receivers = Vec::new();
        for s in self
            .clients
            .borrow_mut()
            .values_mut()
            .filter(|s| s.extension == extension)
        {
            if let Some(deliver) = s.reply.take() {
                s.updated = Instant::now();
                receivers.push(deliver);
            } else if s.pending.len() >= MAX_PENDING || s.bytes + message.len() > MAX_BYTES {
                // A suspended document must never cause unbounded buffering.
                s.pending.clear();
                s.pending.push_back(Rc::from(STOPPED));
                s.bytes = STOPPED.len();
            } else if s.pending.front().is_none_or(|s| s.as_ref() != STOPPED) {
                s.bytes += message.len();
                s.pending.push_back(message.clone());
            }
        }
        for deliver in receivers {
            deliver(&message);
        }
    }

    // pagehide normally unsubscribes. A renderer can also exit without
    // running JS. Resolve long-idle watches and prune clients that never
    // renew. This timer runs only in profiles with live subscriptions.
    fn expire(&self) {
        let mut replies = Vec::new();
        self.clients.borrow_mut().retain(|_, s| {
            if s.updated.elapsed() < Duration::from_secs(60) {
                return true;
            }
            if let Some(deliver) = s.reply.take() {
                s.updated = Instant::now();
                replies.push(deliver);
                true
            } else {
                false
            }
        });
        for deliver in replies {
            deliver(IDLE);
        }
    }

    pub(super) fn remove(&self, channel: &str, id: Option<&str>) {
        let mut replies = Vec::new();
        self.clients.borrow_mut().retain(|(owner, token), s| {
            if owner != channel || id.is_some_and(|id| id != token) {
                return true;
            }
            replies.extend(s.reply.take());
            false
        });
        for deliver in replies {
            deliver(STOPPED);
        }
    }

    pub fn reset(&self) {
        let clients = self.clients.take();
        for (_, s) in clients {
            if let Some(deliver) = s.reply {
                deliver(STOPPED);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn events_are_scoped_ordered_and_revocable() {
        let events = Rc::new(Events::default());
        let replies = Rc::new(RefCell::new(Vec::new()));
        let subscribe = |owner, name| {
            let replies = replies.clone();
            events.watch(
                owner,
                "0123456789abcdef0123456789abcdef",
                name,
                move |text| {
                    replies.borrow_mut().push(text.to_owned());
                },
            )
        };
        assert!(!events.interested("A"));
        subscribe("world-1", "A").unwrap();
        subscribe("world-2", "B").unwrap();
        assert!(subscribe("world-1", "A").is_err());
        assert!(events.interested("A"));
        events.send("A", "one".into());
        events.send("A", "two".into());
        events.send("A", "three".into());
        assert_eq!(*replies.borrow(), ["one"]);
        subscribe("world-1", "A").unwrap();
        subscribe("world-1", "A").unwrap();
        assert_eq!(*replies.borrow(), ["one", "two", "three"]);
        events.remove("world-1", None);
        assert!(!events.interested("A"));
        assert!(events.interested("B"));
        events.reset();
        assert_eq!(replies.borrow().last().unwrap(), STOPPED);
        assert!(events.clients.borrow().is_empty());
    }
}
