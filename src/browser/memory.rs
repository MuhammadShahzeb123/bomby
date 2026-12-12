//! Optional background tab unloading. Only store timestamps and a single
//! activity flag. Never inspect a page's form fields or record input events.
use super::*;
use gtk::gdk::{keys::constants as keys, Event, EventKey, EventType, ModifierType};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Activity {
    protected: Cell<bool>,
    background_since: Cell<Option<Instant>>,
}

impl Activity {
    pub fn observe(&self, browser: &Browser, event: &Event) {
        if self.protected.get() {
            return;
        }
        let possible_edit = match event.event_type() {
            EventType::ButtonPress | EventType::TouchBegin | EventType::DropStart => true,
            EventType::KeyPress => event
                .downcast_ref::<EventKey>()
                .is_some_and(|key| page_key(browser, key)),
            _ => false,
        };
        if possible_edit {
            self.protect();
        }
    }

    pub fn reset(&self) {
        self.protected.set(false);
        self.restart();
    }

    pub fn protect(&self) {
        self.protected.set(true);
        self.restart();
    }

    pub fn restart(&self) {
        self.background_since.set(None);
    }

    fn elapsed(&self, now: Instant, delay: Duration, eligible: bool) -> bool {
        if self.protected.get() || !eligible {
            self.restart();
            return false;
        }
        let Some(since) = self.background_since.get() else {
            self.background_since.set(Some(now));
            return false;
        };
        now.saturating_duration_since(since) >= delay
    }
}

// GTK can deliver a shortcut to the view before activating the window
// action. Switching tabs with Ctrl+1 must not mark a page as edited.
fn page_key(browser: &Browser, event: &EventKey) -> bool {
    let key = event.keyval();
    if event.is_modifier()
        || matches!(
            key,
            keys::Control_L
                | keys::Control_R
                | keys::Shift_L
                | keys::Shift_R
                | keys::Alt_L
                | keys::Alt_R
                | keys::Super_L
                | keys::Super_R
                | keys::Meta_L
                | keys::Meta_R
        )
    {
        return false;
    }
    let mods = event.state() & gtk::accelerator_get_default_mod_mask();
    if !mods.intersects(ModifierType::CONTROL_MASK | ModifierType::MOD1_MASK) {
        return true;
    }
    let key = if key == keys::ISO_Left_Tab {
        keys::Tab
    } else {
        key.to_lower()
    };
    // Keep unbound combinations such as paste, cut and undo protected.
    !gtk::accelerator_name(*key, mods).is_some_and(|accel| {
        browser.window.application().is_some_and(|app| {
            app.actions_for_accel(&accel)
                .iter()
                .any(|a| a.starts_with("win."))
        })
    })
}

fn delay(value: &str) -> Option<Duration> {
    match value {
        "5" => Some(Duration::from_secs(300)),
        "15" => Some(Duration::from_secs(900)),
        "30" => Some(Duration::from_secs(1800)),
        "60" => Some(Duration::from_secs(3600)),
        _ => None,
    }
}

impl Browser {
    pub(super) fn configure_unloading(self: &Rc<Self>) {
        if let Some(timer) = self.unload_timer.take() {
            timer.remove();
        }
        for tab in self.tabs.borrow().iter() {
            tab.activity.restart();
        }
        if self.profile.private() {
            return;
        }
        let Some(timeout) = delay(&self.profile.db.get("unload_after", "off")) else {
            return;
        };
        self.unload_timer
            .replace(Some(glib::timeout_add_seconds_local(
                15,
                clone!(@weak self as b => @default-return glib::ControlFlow::Break, move || {
                    let now = Instant::now();
                    let tabs = b.tabs.borrow().clone();
                    for tab in tabs {
                        if tab.activity.elapsed(now, timeout, b.can_unload(&tab))
                            && crate::session::address(&tab.url()).is_some() {
                            b.release_web_view(&tab);
                        }
                    }
                    glib::ControlFlow::Continue
                }),
            )));
    }
}

#[test]
fn timer_needs_explicit_enable_and_an_uninterrupted_idle_period() {
    assert!(delay("off").is_none());
    assert!(delay("0").is_none());
    assert!(delay("-1").is_none());
    let limit = delay("5").unwrap();
    let now = Instant::now();
    let activity = Activity::default();
    assert!(!activity.elapsed(now, limit, true));
    assert!(!activity.elapsed(now + Duration::from_secs(299), limit, true));
    assert!(!activity.elapsed(now + limit, limit, false));
    assert!(!activity.elapsed(now + limit, limit, true));
    assert!(activity.elapsed(now + limit * 2, limit, true));
    activity.protect();
    assert!(!activity.elapsed(now + limit * 3, limit, true));
    assert!(!activity.elapsed(now + limit * 5, limit, true));
    activity.reset();
    assert!(!activity.elapsed(now + limit * 6, limit, true));
    assert!(activity.elapsed(now + limit * 7, limit, true));
}
