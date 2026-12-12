use super::*;
use crate::permission::{self, ALL};

fn refresh(b: &Rc<Browser>, list: &gtk::Box, filter: &gtk::SearchEntry) {
    ui::clear(list);
    match permission::list(&b.profile.db, &filter.text()) {
        Err(e) => list.add(&message(&e.to_string())),
        Ok(items) if items.is_empty() => {
            list.add(&message(if filter.text().is_empty() {
                "Sites you choose to block will appear here."
            } else {
                "No matching sites."
            }));
        }
        Ok(items) => {
            let more = items.len() > 50;
            for (origin, kind) in items.into_iter().take(50) {
                let clear = button(list, &origin, kind.label(), "Reset");
                ui::accessible_name(&clear, &format!("Reset {} for {origin}", kind.label()));
                clear.connect_clicked(clone!(@weak b, @weak list, @weak filter => move |_| {
                    if let Err(e) = permission::reset(&b.profile.db, &origin, kind) {
                        return b.notify(&e.to_string());
                    }
                    refresh(&b, &list, &filter);
                }));
            }
            if more {
                list.add(&message(
                    "Showing the first 50 results. Filter by site to see more.",
                ));
            }
        }
    }
    list.show_all();
}

pub(super) fn render(b: &Rc<Browser>, pane: &gtk::Box) {
    if b.profile.private() {
        group(pane).add(&message("Private windows block permission requests. Open a regular window to change these settings."));
        return;
    }
    pane.add(&ui::wrap("Choose which requests can appear. A site still needs your approval. Turn off a switch to block future requests. Close the site to end an active session.", "muted"));
    let area = group(pane);
    for kind in ALL {
        toggle(b, &area, kind.key(), kind.label(), kind.description(), true);
    }
    heading(pane, "Blocked on specific sites");
    let filter = gtk::SearchEntry::new();
    filter.set_placeholder_text(Some("Filter blocked sites"));
    ui::accessible_name(&filter, "Filter blocked sites");
    pane.add(&filter);
    let list = group(pane);
    refresh(b, &list, &filter);
    filter.connect_search_changed(clone!(@weak list, @weak b => move |filter| {
        refresh(&b, &list, filter);
    }));
}
