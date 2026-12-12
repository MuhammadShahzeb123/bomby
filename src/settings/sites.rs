//! WebKit groups storage by website. Keep its opaque handles in memory and
//! pass back just the one selected by the user. We never need cookie values.
use super::*;
use std::cell::RefCell;
use webkit2gtk::{
    WebContextExt, WebsiteData, WebsiteDataManager, WebsiteDataManagerExt,
    WebsiteDataManagerExtManual, WebsiteDataTypes as Kinds,
};

fn categories() -> [(Kinds, &'static str); 5] {
    [
        (Kinds::COOKIES, "Cookies"),
        (
            Kinds::LOCAL_STORAGE | Kinds::SESSION_STORAGE,
            "Site storage",
        ),
        (
            Kinds::INDEXEDDB_DATABASES | Kinds::WEBSQL_DATABASES,
            "Databases",
        ),
        (Kinds::SERVICE_WORKER_REGISTRATIONS, "Service workers"),
        (
            Kinds::MEMORY_CACHE
                | Kinds::DISK_CACHE
                | Kinds::DOM_CACHE
                | Kinds::OFFLINE_APPLICATION_CACHE,
            "Cache",
        ),
    ]
}

fn groups() -> Kinds {
    categories()
        .into_iter()
        .fold(Kinds::empty(), |all, (kind, _)| all | kind)
}

fn describe(record: &WebsiteData) -> String {
    let mut parts: Vec<_> = categories()
        .into_iter()
        .filter(|(kind, _)| record.types().intersects(*kind))
        .map(|(_, label)| label.to_string())
        .collect();
    let size = record.size(groups());
    if size != 0 {
        parts.push(format!("{} reported", glib::format_size(size)));
    }
    parts.join("  ·  ")
}

struct Sites {
    manager: WebsiteDataManager,
    records: RefCell<Vec<WebsiteData>>,
    filter: gtk::SearchEntry,
    list: gtk::Box,
    more: Button,
    status: Label,
    shown: std::cell::Cell<usize>,
    busy: std::cell::Cell<bool>,
}

const PAGE: usize = 40;

impl Sites {
    fn load(self: &Rc<Self>, b: &Rc<Browser>) {
        self.busy.set(true);
        self.more.hide();
        self.status.set_text("Reading site data…");
        self.list.set_sensitive(false);
        glib::MainContext::default().spawn_local(
            clone!(@weak self as sites, @weak b => async move {
                let result = sites.manager.fetch_future(groups()).await;
                sites.busy.set(false);
                sites.list.set_sensitive(true);
                match result {
                    Ok(mut records) => {
                        records.retain(|d| d.name().is_some_and(|s| !s.is_empty()));
                        records.sort_by_cached_key(|d| d.name().unwrap().to_lowercase());
                        sites.records.replace(records);
                        sites.refresh(&b);
                    }
                    Err(_) => sites
                        .status
                        .set_text("Unable to read site data. Reload the page to try again."),
                }
            }),
        );
    }

    fn refresh(self: &Rc<Self>, b: &Rc<Browser>) {
        if self.busy.get() {
            return;
        }
        ui::clear(&self.list);
        let query = self.filter.text().trim().to_lowercase();
        let data = self.records.borrow();
        let mut count = 0;
        for record in data.iter() {
            let Some(name) = record.name() else { continue };
            if !name.to_lowercase().contains(&query) {
                continue;
            }
            count += 1;
            if count > self.shown.get() {
                continue;
            }
            let erase = ui::icon("trash", 18, &format!("Remove data for {name}"), "");
            row(&self.list, &name, &describe(record), &erase);
            let site = record.clone();
            erase.connect_clicked(clone!(@weak self as sites, @weak b => move |_| {
                if !sites.busy.get() && dialogs::confirm(&b,"Delete site data","Delete data", &format!(
                    "Remove cookies, cache and storage for {name} and its subdomains? This may sign you out of this site."
                )) {
                    sites.remove(&b, site.clone());
                }
            }));
        }
        let status = match count {
            0 if data.is_empty() => "No stored site data".into(),
            0 => "No matching sites".into(),
            1 => "1 site".into(),
            n if n > self.shown.get() => format!("Showing {} of {n} sites", self.shown.get()),
            n => format!("{n} sites"),
        };
        self.status.set_text(&status);
        self.list.show_all();
        self.list.set_visible(count > 0);
        self.more.set_visible(count > self.shown.get());
    }

    fn remove(self: &Rc<Self>, b: &Rc<Browser>, site: WebsiteData) {
        self.busy.set(true);
        self.list.set_sensitive(false);
        self.status.set_text("Removing site data…");
        let done = gio::GioFuture::new(&self.manager, move |manager, cancel, reply| {
            manager.remove(groups(), &[&site], Some(cancel), move |result| {
                reply.resolve(result)
            });
        });
        glib::MainContext::default().spawn_local(
            clone!(@weak self as sites, @weak b => async move {
                match done.await {
                    Ok(()) => b.notify("Site data removed."),
                    Err(_) => b.notify("WebKit could not remove site data."),
                }
                sites.load(&b);
            }),
        );
    }
}

pub(super) fn render(b: &Rc<Browser>, pane: &gtk::Box) {
    let Some(engine) = b.profile.engine() else {
        pane.add(&message(crate::sandbox::HELP));
        return;
    };
    let Some(manager) = engine.context.website_data_manager() else {
        pane.add(&message("Site data unavailable."));
        return;
    };
    pane.add(&ui::wrap("Remove data for a single site and keep your other sign-ins. Open pages can store new data. Sizes include only the data WebKit can measure.", "muted"));
    let filter = gtk::SearchEntry::new();
    filter.set_placeholder_text(Some("Filter sites"));
    ui::accessible_name(&filter, "Filter sites");
    let status = ui::label("", "group-title");
    let more = Button::with_label("Show more sites");
    more.style_context().add_class("action");
    more.set_no_show_all(true);
    more.set_halign(gtk::Align::Center);
    pane.add(&filter);
    pane.add(&status);
    let list = group(pane);
    pane.add(&more);
    let sites = Rc::new(Sites {
        manager,
        filter,
        status,
        list,
        more,
        busy: Default::default(),
        records: Default::default(),
        shown: std::cell::Cell::new(PAGE),
    });
    sites
        .filter
        .connect_search_changed(clone!(@weak sites, @weak b => move |_| {
            sites.shown.set(PAGE);
            sites.refresh(&b);
        }));
    sites
        .more
        .connect_clicked(clone!(@weak sites, @weak b => move |_| {
            sites.shown.set(sites.shown.get() + PAGE);
            sites.refresh(&b);
        }));
    sites.load(b);
    // Keep state alive only while this particular page is attached.
    pane.connect_destroy(move |_| drop(sites.records.take()));
}
