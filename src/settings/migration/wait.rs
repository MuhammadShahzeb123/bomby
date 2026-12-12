//! A running Chrome instance may not have committed its newest visits.
//! Wait outside any database transaction. A stale marker must never be
//! required to disappear before a user can import available data.
use super::*;
use crate::chrome::HistoryActivity;
use std::time::{Duration, Instant};

#[derive(Default, Eq, PartialEq, Copy, Clone)]
enum Choice {
    #[default]
    Wait,
    Proceed,
    Cancel,
}

#[derive(Default)]
pub(super) struct Pending {
    choice: Cell<Choice>,
    hint: RefCell<Option<String>>,
    panels: RefCell<Vec<glib::WeakRef<gtk::Box>>>,
}

impl Pending {
    pub fn bind(self: &Rc<Self>, pane: &gtk::Box) {
        let panel = gtk::Box::new(Vertical, 0);
        panel.set_no_show_all(true);
        pane.pack_start(&panel, false, false, 0);
        self.render(&panel);
        let mut panels = self.panels.borrow_mut();
        panels.retain(|p| p.upgrade().is_some());
        panels.push(panel.downgrade());
    }

    fn render(self: &Rc<Self>, panel: &gtk::Box) {
        ui::clear(panel);
        let Some(hint) = self.hint.borrow().clone() else {
            panel.hide();
            return;
        };
        let actions = gtk::Box::new(Horizontal, 6);
        for (text, choice) in [
            ("Cancel", Choice::Cancel),
            ("Use saved data", Choice::Proceed),
        ] {
            let control = Button::with_label(text);
            control.style_context().add_class("action");
            if choice == Choice::Proceed {
                control.style_context().add_class("primary");
            }
            let weak = Rc::downgrade(self);
            control.connect_clicked(move |_| {
                if let Some(wait) = weak.upgrade() {
                    wait.choice.set(choice);
                }
            });
            actions.add(&control);
        }
        let area = group(panel);
        row(&area, "Waiting for history", &hint, &actions);
        area.show_all();
        panel.show();
    }

    fn update(self: &Rc<Self>, hint: Option<String>) {
        self.hint.replace(hint);
        self.panels.borrow_mut().retain(|weak| {
            let Some(panel) = weak.upgrade() else {
                return false;
            };
            self.render(&panel);
            true
        });
    }

    pub async fn ready(
        self: &Rc<Self>,
        b: &Browser,
        mut sources: Vec<Source>,
        allowed: impl Fn() -> bool,
    ) -> bool {
        self.choice.set(Choice::Wait);
        let start = Instant::now();
        let mut closing = None;
        let proceed = loop {
            if !b.window.is_visible() || !allowed() || self.choice.get() == Choice::Cancel {
                break false;
            }
            if self.choice.get() == Choice::Proceed || start.elapsed() >= Duration::from_secs(60) {
                break true;
            }
            // Only check the selected profile roots. Keep file operations
            // off the GTK thread, including on user-selected network mounts.
            let Ok((checked, mut names, writing)) = gio::spawn_blocking(move || {
                let mut names = Vec::new();
                let mut writing = false;
                for source in &sources {
                    match source.history_activity() {
                        HistoryActivity::BrowserOpen => names.push(source.browser),
                        HistoryActivity::PendingWrite => writing = true,
                        HistoryActivity::Idle => (),
                    }
                }
                (sources, names, writing)
            })
            .await
            else {
                break false;
            };
            sources = checked;
            if names.is_empty() {
                // Check once more after observing a browser exit. A nonempty
                // journal is only a hint, since some SQLite modes retain a
                // journal after committing. Never wait indefinitely for it.
                if !writing && (closing.is_some() || self.hint.borrow().is_none()) {
                    break true;
                }
                if closing.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(3) {
                    break true;
                }
                glib::timeout_future(Duration::from_millis(200)).await;
                continue;
            }
            closing = None;
            names.sort_unstable();
            names.dedup();
            let name = names.join(" and ");
            let message = format!(
                "Close {name} to include recent visits. After a minute, Bomby uses saved data."
            );
            if self.hint.borrow().as_ref() != Some(&message) {
                self.update(Some(message));
                if !self
                    .panels
                    .borrow()
                    .iter()
                    .any(|weak| weak.upgrade().is_some_and(|panel| panel.is_mapped()))
                {
                    b.notify(&format!("Close {name} to include the latest visits."));
                }
            }
            glib::timeout_future(Duration::from_millis(650)).await;
        };
        self.update(None);
        proceed && b.window.is_visible() && allowed() && self.choice.get() != Choice::Cancel
    }
}
