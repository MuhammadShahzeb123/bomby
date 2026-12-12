//! WebKit owns ordinary site navigation. Each time a tab crosses into a
//! native page, keep its place without retaining the live page or its process.
//! These entries stay in the tab's memory and are never exported or persisted.
use super::*;
use std::collections::VecDeque;
use webkit2gtk::{
    BackForwardListExt, BackForwardListItem, BackForwardListItemExt, WebViewSessionState,
};

const MAX_VISITS: usize = 40;

// A deferred URL has never navigated. An unloaded tab also keeps its
// back/forward list using WebKit's in-memory session API.
pub(super) struct Pending {
    pub url: String,
    state: Option<WebViewSessionState>,
    muted: bool,
}

impl Pending {
    pub fn first(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            state: None,
            muted: false,
        }
    }

    pub fn unload(url: String, web: &WebView) -> Self {
        Self {
            url,
            state: web.session_state(),
            muted: web.is_muted(),
        }
    }

    pub fn open(self, b: &Rc<Browser>, tab: &Rc<Tab>) {
        let Some(web) = b.attach(tab, &self.url) else {
            return;
        };
        web.set_is_muted(self.muted);
        let restored = self.state.and_then(|state| {
            web.restore_session_state(&state);
            web.back_forward_list()?.current_item()
        });
        if let Some(item) = restored {
            web.go_to_back_forward_list_item(&item);
        } else {
            web.load_uri(&self.url);
        }
    }
}

struct Visit {
    url: String,
    title: String,
    state: Option<WebViewSessionState>,
}

#[derive(Default)]
pub(super) struct Trail {
    back: RefCell<VecDeque<Visit>>,
    forward: RefCell<VecDeque<Visit>>,
}

impl Trail {
    fn side(&self, forward: bool) -> &RefCell<VecDeque<Visit>> {
        if forward {
            &self.forward
        } else {
            &self.back
        }
    }

    fn keep(&self, forward: bool, visit: Visit) {
        let mut entries = self.side(forward).borrow_mut();
        if entries.len() == MAX_VISITS {
            entries.pop_front();
        }
        entries.push_back(visit);
    }

    pub fn available(&self, forward: bool) -> bool {
        !self.side(forward).borrow().is_empty()
    }

    fn remember(&self, tab: &Tab, forward: bool, new_branch: bool) {
        let url = tab.url();
        if data::internal(&url).is_none() && data::web_url(&url).is_none() {
            return;
        }
        let state = tab.web().and_then(|web| {
            // Home or an internal URL typed halfway through website history
            // creates a new branch. Do not revive the abandoned forward pages.
            if new_branch && web.can_go_forward() {
                let list = web.back_forward_list()?;
                for n in (1..MAX_VISITS as i32).rev() {
                    let Some(page) = list.nth_item(-n) else {
                        continue;
                    };
                    if let Some(url) = page.uri().filter(|s| data::web_url(s).is_some()) {
                        self.keep(
                            forward,
                            Visit {
                                title: page.title().unwrap_or_else(|| url.clone()).into(),
                                url: url.into(),
                                state: None,
                            },
                        );
                    }
                }
                None
            } else {
                web.session_state()
            }
        });
        self.keep(
            forward,
            Visit {
                url,
                title: tab.label.text().into(),
                state,
            },
        );
    }

    pub fn navigate(&self, tab: &Tab, target: &str) {
        if tab.url() == target {
            return;
        }
        self.forward.borrow_mut().clear();
        if !tab.local.borrow().is_empty() || tab.failed.get() || data::internal(target).is_some() {
            self.remember(tab, false, true);
        }
    }

    pub fn before_failure(&self, web: &WebView, failed: &str) {
        let Some(list) = web.back_forward_list() else {
            return;
        };
        // Provisional loads usually leave the previous page current. A failed
        // reload or a crashed renderer can leave the failed address current.
        for n in (0..MAX_VISITS as i32).rev() {
            let Some(page) = list.nth_item(-n) else {
                continue;
            };
            let Some(url) = page.uri().filter(|s| data::web_url(s).is_some()) else {
                continue;
            };
            if n == 0 && url == failed {
                continue;
            }
            self.keep(
                false,
                Visit {
                    title: page.title().unwrap_or_else(|| url.clone()).into(),
                    url: url.into(),
                    state: None,
                },
            );
        }
    }

    pub fn watch(tab: &Rc<Tab>, web: &WebView) {
        let Some(history) = web.back_forward_list() else {
            return;
        };
        // gtk-rs cannot generate an accessor for the raw 'items removed'
        // parameter. Only inspect the typed 'item added' argument.
        history.connect_local(
            "changed",
            false,
            clone!(@weak tab, @weak web => @default-return None, move |values| {
                if tab.web().as_ref() == Some(&web)
                    && values[1].get::<BackForwardListItem>().is_ok()
                    && web.can_go_back()
                {
                    tab.trail.forward.borrow_mut().clear();
                }
                None
            }),
        );
    }
}

impl Browser {
    pub(super) fn travel(self: &Rc<Self>, forward: bool) {
        let Some(tab) = self.active() else { return };
        if let Some(web) = tab.web() {
            if forward && web.can_go_forward() {
                web.go_forward();
                return;
            }
            if !forward && web.can_go_back() {
                web.go_back();
                return;
            }
        }
        self.visit_checkpoint(&tab, forward, 0);
    }

    fn visit_checkpoint(self: &Rc<Self>, tab: &Rc<Tab>, forward: bool, skip: usize) {
        if !self.is_active(tab) || tab.trail.side(forward).borrow().len() <= skip {
            return;
        }
        tab.trail.remember(tab, !forward, false);
        let mut from = tab.trail.side(forward).borrow_mut();
        for _ in 0..skip {
            tab.trail.keep(!forward, from.pop_back().unwrap());
        }
        let visit = from.pop_back().unwrap();
        drop(from);
        if let Some(route) = data::internal(&visit.url) {
            self.render_local(tab, route);
        } else {
            Pending {
                url: visit.url,
                state: visit.state,
                muted: false,
            }
            .open(self, tab);
        }
        self.activate(tab);
    }

    pub(super) fn history_menu(self: &Rc<Self>, forward: bool, event: &gtk::gdk::EventButton) {
        let Some(tab) = self.active() else { return };
        let menu = gtk::Menu::new();
        self.style_popup(&menu);
        if let Some(web) = tab.web() {
            if let Some(history) = web.back_forward_list() {
                let direction = if forward { 1 } else { -1 };
                for index in 1..=15 {
                    let Some(page) = history.nth_item(index * direction) else {
                        break;
                    };
                    let name = page.title().or_else(|| page.uri()).unwrap_or_default();
                    let item = gtk::MenuItem::with_label(&crate::files::clean(&name, 75));
                    item.connect_activate(
                        clone!(@weak web => move |_| web.go_to_back_forward_list_item(&page)),
                    );
                    menu.append(&item);
                }
            }
        }
        let count = menu.children().len();
        for (index, visit) in tab
            .trail
            .side(forward)
            .borrow()
            .iter()
            .rev()
            .take(15 - count)
            .enumerate()
        {
            let item = gtk::MenuItem::with_label(&crate::files::clean(&visit.title, 75));
            item.set_tooltip_text(Some(&visit.url));
            item.connect_activate(clone!(@weak self as b, @weak tab => move |_| {
                b.visit_checkpoint(&tab, forward, index);
            }));
            menu.append(&item);
        }
        if !menu.children().is_empty() {
            menu.show_all();
            menu.popup_easy(event.button(), event.time());
        }
    }
}

#[test]
fn memory_history_is_bounded_and_directional() {
    let trail = Trail::default();
    for index in 0..=MAX_VISITS {
        trail.keep(
            false,
            Visit {
                url: format!("https://example.org/{index}"),
                title: String::new(),
                state: None,
            },
        );
    }
    assert!(trail.available(false));
    assert!(!trail.available(true));
    assert_eq!(trail.back.borrow().len(), MAX_VISITS);
    assert_eq!(
        trail.back.borrow().front().unwrap().url,
        "https://example.org/1"
    );
}
