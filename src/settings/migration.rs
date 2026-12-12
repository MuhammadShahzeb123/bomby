use super::*;
use crate::{
    chrome::{self, visits, Options, Report, Source},
    files,
};
use std::cell::{Cell, RefCell};

mod wait;

#[derive(Default)]
struct Job {
    running: Cell<bool>,
    refreshing: Cell<bool>,
    import_wait: Rc<wait::Pending>,
    refresh_wait: Rc<wait::Pending>,
    status: RefCell<String>,
    results: RefCell<Vec<Result<Report, String>>>,
    inputs: RefCell<Vec<glib::WeakRef<gtk::Box>>>,
    listeners: RefCell<Vec<glib::WeakRef<gtk::Box>>>,
}

thread_local! {
    static JOBS: RefCell<std::collections::HashMap<String,Rc<Job>>>=RefCell::new(std::collections::HashMap::new());
    static STARTUP: RefCell<Vec<(String, glib::WeakRef<Button>)>> = const { RefCell::new(Vec::new()) };
}

fn reflect_startup(chosen: &str) {
    STARTUP.with(|controls| {
        controls.borrow_mut().retain(|(profile, button)| {
            let Some(button) = button.upgrade() else {
                return false;
            };
            let active = profile == chosen;
            button.set_sensitive(!active);
            button.set_label(if active { "In use" } else { "Use this profile" });
            true
        })
    });
}

pub(crate) fn prefer_profile(b: &Browser) {
    if b.profile.private() {
        return;
    }
    match data::set_startup_profile(&data::root(), &b.profile.name) {
        Ok(()) => {
            reflect_startup(&b.profile.name);
            b.notify(&format!("Bomby will open in {}.", b.profile.display()));
        }
        Err(e) => b.notify(&e.to_string()),
    }
}

fn job(b: &Browser) -> Rc<Job> {
    JOBS.with(|jobs| {
        jobs.borrow_mut()
            .entry(b.profile.name.clone())
            .or_default()
            .clone()
    })
}

fn import_controls(b: &Rc<Browser>, pane: &gtk::Box) -> gtk::Box {
    let task = job(b);
    task.import_wait.bind(pane);
    let controls = group(pane);
    task.inputs.borrow_mut().push(controls.downgrade());
    controls
}

fn reports(b: &Rc<Browser>, pane: &gtk::Box) {
    let target = gtk::Box::new(Vertical, 10);
    pane.add(&target);
    let task = job(b);
    task.listeners.borrow_mut().push(target.downgrade());
    display(b, &task);
}

fn display(b: &Rc<Browser>, task: &Job) {
    task.inputs.borrow_mut().retain(|weak| {
        let Some(controls) = weak.upgrade() else {
            return false;
        };
        controls.set_sensitive(!task.running.get());
        true
    });
    task.listeners.borrow_mut().retain(|weak| {
        let Some(target) = weak.upgrade() else {
            return false;
        };
        ui::clear(&target);
        if !task.status.borrow().is_empty() {
            let status = gtk::Box::new(Horizontal, 10);
            if task.running.get() {
                let spinner = gtk::Spinner::new();
                spinner.start();
                status.add(&spinner);
            }
            status.add(&ui::wrap(&task.status.borrow(), "group-title"));
            target.add(&status);
        }
        for item in task.results.borrow().iter() {
            let group = group(&target);
            match item {
                Ok(report) => {
                    let counts = format!(
                        "New bookmarks {}  ·  History {}  ·  Settings {}  ·  Extensions {}",
                        report.bookmarks, report.history, report.settings, report.extensions
                    );
                    let open = button(&group, &report.display, &counts, "Open profile");
                    let profile = report.profile.clone();
                    open.connect_clicked(clone!(@weak b => move |_| b.open_profile(&profile)));
                    if report.extensions > 0 {
                        group.add(&message(
                            "Extensions are off until you review their access in the new profile.",
                        ));
                    }
                    if !report.issues.is_empty() {
                        let more = gtk::Expander::new(Some(&format!(
                            "{} skipped · Show details",
                            report.issues.len()
                        )));
                        more.set_margin(14);
                        more.add(&ui::wrap(&report.issues.join("\n"), "muted"));
                        group.add(&more);
                    }
                }
                Err(error) => group.add(&message(error)),
            }
        }
        target.show_all();
        true
    });
}

fn start(b: &Rc<Browser>, sources: Vec<Source>, options: Options) {
    if b.profile.private() {
        return b.notify("Open a regular profile to import data.");
    }
    if sources.is_empty() {
        return b.notify("No local profiles found. Choose a Chrome folder.");
    }
    if !options.bookmarks && !options.history && !options.settings && !options.extensions {
        return b.notify("Choose at least one type of data.");
    }
    let task = job(b);
    if task.running.replace(true) {
        return b.notify("An import is already running.");
    }
    task.results.borrow_mut().clear();
    let root = data::root();
    let total = sources.len();
    let held = b.window.application().unwrap().hold();
    glib::MainContext::default().spawn_local(clone!(@strong b => async move {
        let _hold = held;
        task.status.borrow_mut().clear();
        display(&b, &task);
        if options.history && !task.import_wait.ready(&b, sources.clone(), || true).await {
            task.running.set(false);
            task.status.replace("Import cancelled".to_owned());
            display(&b, &task);
            return;
        }
        let mut imported = 0;
        for (index, source) in sources.into_iter().enumerate() {
            let name = source.label();
            task.status
                .replace(format!("Importing {} of {total}  ·  {name}", index + 1));
            display(&b, &task);
            let dir = root.clone();
            let result =
                gio::spawn_blocking(move || chrome::migrate(&dir, &source, options)).await;
            let item = match result {
                Ok(Ok(report)) => {
                    imported += 1;
                    Ok(report)
                }
                Ok(Err(e)) => Err(format!("{name} · {e}")),
                Err(_) => Err(format!("{name} · Import worker stopped.")),
            };
            task.results.borrow_mut().push(item);
        }
        task.running.set(false);
        let text = if total == 1 && imported == 1 {
            "1 profile imported".to_owned()
        } else {
            format!("{imported} of {total} profiles imported")
        };
        task.status.replace(text.clone());
        display(&b, &task);
        if b.window.is_visible() {
            b.notify(&text);
        }
    }));
}

pub(crate) fn check_for_visits(b: &Rc<Browser>) {
    if !b.profile.private()
        && b.profile.db.flag(visits::AUTO, false)
        && b.profile.db.flag("history", true)
        && !b.profile.db.get(visits::LINK, "").is_empty()
    {
        refresh_visits(b, None);
    }
}

fn history_controls(b: &Rc<Browser>, pane: &gtk::Box, sources: &[Source]) {
    let db = &b.profile.db;
    if b.profile.private() || !db.flag("history", true) || db.get(visits::LINK, "").is_empty() {
        return;
    }
    heading(pane, "Local history refresh");
    job(b).refresh_wait.bind(pane);
    let area = group(pane);
    if let Some(source) = visits::matching(sources, &db.get("import_source", "")) {
        let control = button(&area, &format!("New visits from {}", source.label()),
            "Add new visits from this computer. Newer visits in Bomby take priority. Nothing is sent back to Chrome.",
            "Refresh now");
        control.connect_clicked(clone!(@weak b => move |btn| refresh_visits(&b,Some(btn))));
    } else {
        area.add(&message("The original profile was not detected. To add more visits, choose its folder in Import browser data."));
        if !db.flag(visits::AUTO, false) {
            return;
        }
    }
    toggle(b, &area, visits::AUTO, "Check when this profile opens",
        "Read new history from the same local folder after the first regular window opens. Clearing or turning off history disconnects it.", false);
}

fn refresh_visits(b: &Rc<Browser>, button: Option<&Button>) {
    let Some(dir) = b.profile.dir.clone() else {
        return;
    };
    let task = job(b);
    if task.refreshing.replace(true) {
        return b.notify("Checking for new visits…");
    }
    let automatic = button.is_none();
    if let Some(control) = button {
        control.set_sensitive(false);
        control.set_label("Checking…");
    }
    let control = button.map(|button| button.downgrade());
    let owner = Rc::downgrade(b);
    let source_key = b.profile.db.get("import_source", "");
    let link = b.profile.db.get(visits::LINK, "");
    glib::MainContext::default().spawn_local(async move {
        let key = source_key.clone();
        let source =
            gio::spawn_blocking(move || visits::matching(&chrome::discover(), &key).cloned()).await;
        let ready = match (owner.upgrade(), source) {
            (Some(b), Ok(Some(source))) => {
                let db = &b.profile.db;
                task.refresh_wait
                    .ready(&b, vec![source], || {
                        db.get("import_source", "") == source_key
                            && db.get(visits::LINK, "") == link
                            && db.flag("history", true)
                            && (!automatic || db.flag(visits::AUTO, false))
                    })
                    .await
            }
            (Some(_), Ok(None)) => true,
            _ => false,
        };
        let result = if ready {
            Some(gio::spawn_blocking(move || visits::refresh(&dir, automatic)).await)
        } else {
            None
        };
        task.refreshing.set(false);
        if let Some(control) = control.and_then(|button| button.upgrade()) {
            control.set_label("Refresh now");
            control.set_sensitive(true);
        }
        let Some(b) = owner.upgrade().filter(|b| b.window.is_visible()) else {
            return;
        };
        let Some(result) = result else {
            return b.notify("History refresh cancelled.");
        };
        match result {
            Ok(Ok(update)) => {
                if update.more {
                    b.notify("History updated. Choose Refresh now again for more visits.");
                } else if update.changed == 0 {
                    if update.may_have_pending_visits && !automatic {
                        b.notify("No new saved visits. Close the other browser and refresh again.");
                    } else if !automatic {
                        b.notify("History is up to date.");
                    }
                } else if update.changed == 1 {
                    b.notify("Updated 1 page in history.");
                } else {
                    b.notify(&format!("Updated {} pages in history.", update.changed));
                }
            }
            Ok(Err(error)) => b.notify(&format!("History refresh skipped · {error}")),
            Err(_) => b.notify("Could not check for new visits."),
        }
    });
}

fn edit_name(b: &Rc<Browser>) {
    let dlg = dialogs::dialog(
        b,
        "Edit profile name",
        &[
            ("Cancel", gtk::ResponseType::Cancel),
            ("Save", gtk::ResponseType::Accept),
        ],
    );
    let entry = Entry::new();
    entry.set_text(&b.profile.display());
    entry.set_max_length(64);
    entry.set_activates_default(true);
    dlg.set_default_response(gtk::ResponseType::Accept);
    dlg.content_area().add(&entry);
    dlg.show_all();
    let response = dlg.run();
    dlg.close();
    if response == gtk::ResponseType::Accept {
        let value = files::clean(&entry.text(), 64);
        if value.is_empty() {
            return b.notify("Enter a profile name.");
        }
        b.set("display_name", &value);
        b.act("reload");
    }
}
fn private_message(pane: &gtk::Box) {
    group(pane).add(&message("Private windows use temporary storage. Open a regular profile to manage or import browser data."));
}

pub(super) fn profiles(b: &Rc<Browser>, pane: &gtk::Box) {
    if b.profile.private() {
        return private_message(pane);
    }
    let area = group(pane);
    let edit = button(
        &area,
        &b.profile.display(),
        "Current profile on this device",
        "Edit name",
    );
    edit.connect_clicked(clone!(@weak b => move |_| edit_name(&b)));
    let startup = button(
        &area,
        "Startup profile",
        "Use this profile when launching Bomby or opening links from other apps.",
        "Use this profile",
    );
    startup.connect_clicked(clone!(@weak b=>move |_| prefer_profile(&b)));
    STARTUP.with(|controls| {
        controls
            .borrow_mut()
            .push((b.profile.name.clone(), startup.downgrade()));
    });
    reflect_startup(&data::startup_profile(&data::root()));
    let add = button(
        &area,
        "Other profiles",
        "Each profile keeps its own history, settings and website data.",
        "Add or open",
    );
    add.connect_clicked(clone!(@weak b => move |_| dialogs::profiles(&b)));
    let profiles = chrome::discover();
    history_controls(b, pane, &profiles);
    heading(pane, "Move from Chrome");
    let source = import_controls(b, pane);
    if !profiles.is_empty() {
        let text = match profiles.len() {
            1 => "1 local profile found".to_owned(),
            n => format!("{n} local profiles found"),
        };
        let direct=button(&source,&text,"Add separate profiles with bookmarks, history, supported settings and disabled extensions. Sign in to sites again.","Import all profiles");
        direct.style_context().add_class("primary");
        direct.connect_clicked(
            clone!(@weak b => move |_| start(&b, profiles.clone(), Options::default())),
        );
    }
    let details = button(
        &source,
        "Import browser data",
        "Choose profiles, a Chrome folder or an exported file.",
        "Choose data",
    );
    details.connect_clicked(clone!(@weak b => move |_| b.act("import")));
    reports(b, pane);
    heading(pane, "Google services");
    let google = group(pane);
    let sign = button(
        &google,
        "Google Account",
        "Open Google’s website in this profile. Signing in does not connect Chrome Sync.",
        "Open sign-in",
    );
    sign.connect_clicked(clone!(@weak b => move |_| b.act("google")));
    let takeout = button(
        &google,
        "Google Takeout",
        "Export Chrome bookmarks, history, reading list and settings.",
        "Open Takeout",
    );
    takeout.connect_clicked(
        clone!(@weak b => move |_| b.new_tab(Some("https://takeout.google.com/"))),
    );
    let others: Vec<_> = data::profiles()
        .into_iter()
        .filter(|(name, _)| name != &b.profile.name)
        .collect();
    if !others.is_empty() {
        heading(pane, "Other profiles on this device");
        let list = group(pane);
        for (name, display) in others {
            let open = button(&list, &display, &name, "Open");
            open.connect_clicked(clone!(@weak b => move |_| b.open_profile(&name)));
        }
    }
}

fn choices(buttons: &[gtk::CheckButton]) -> Options {
    Options {
        bookmarks: buttons[0].is_active(),
        history: buttons[1].is_active(),
        settings: buttons[2].is_active(),
        extensions: buttons[3].is_active(),
    }
}
pub(super) fn import_page(b: &Rc<Browser>, pane: &gtk::Box) {
    if b.profile.private() {
        return private_message(pane);
    }
    let detected = chrome::discover();
    let area = import_controls(b, pane);
    let source = gtk::ComboBoxText::new();
    if !detected.is_empty() {
        source.append_text(&format!("All local profiles ({})", detected.len()));
        for s in &detected {
            source.append_text(&s.label());
        }
        source.set_active(Some(0));
        row(&area, "Import from", "Chrome and Chromium", &source);
    }
    let options = gtk::Box::new(Horizontal, 14);
    options.set_margin(16);
    let checks: Vec<_> = ["Bookmarks", "History", "Settings", "Extensions"]
        .into_iter()
        .map(|name| {
            let check = gtk::CheckButton::with_label(name);
            check.set_active(true);
            options.add(&check);
            check
        })
        .collect();
    area.add(&options);
    if !detected.is_empty() {
        let direct = button(
            &area,
            "Import into separate profiles",
            "Existing profiles and local edits are preserved. Imported extensions start disabled.",
            "Import all profiles",
        );
        direct.style_context().add_class("primary");
        source.connect_changed(clone!(@weak direct => move |c| {
            direct.set_label(if c.active() == Some(0) {
                "Import all profiles"
            } else {
                "Import profile"
            })
        }));
        direct.connect_clicked(
            clone!(@weak b, @weak source, @strong checks, @strong detected => move |_| {
                let profiles = match source.active().unwrap_or_default() {
                    0 => detected.clone(),
                    n => vec![detected[(n - 1) as usize].clone()],
                };
                start(&b, profiles, choices(&checks));
            }),
        );
    }
    let folder = button(
        &area,
        if detected.is_empty() {
            "No local profiles detected"
        } else {
            "Another Chrome installation"
        },
        "Choose the User Data folder or an individual Default or Profile folder.",
        "Choose folder…",
    );
    if detected.is_empty() {
        folder.style_context().add_class("primary");
    }
    folder.connect_clicked(clone!(@weak b => move |_| {
        if let Some(path) =
            dialogs::choose(&b, "Choose a Chrome profile or User Data folder", true)
        {
            match chrome::selected(&path) {
                Ok(items) => start(&b, items, choices(&checks)),
                Err(e) => b.notify(&e.to_string()),
            }
        }
    }));
    pane.add(&ui::wrap("Sign in to sites again after importing. Cookies, passwords, passkeys and active sessions stay in your original browser. Google website sign-in does not connect Chrome Sync.","muted"));
    reports(b, pane);
    heading(pane, "Import an export file");
    let area = group(pane);
    let file=button(&area,"Add to this profile","Choose a Google Takeout ZIP, HTML or JSON to import bookmarks, history, reading list and supported preferences.","Choose file…");
    file.connect_clicked(clone!(@weak b => move |_| dialogs::import(&b)));
    let export = button(
        &area,
        "Get your Google data",
        "Create a Chrome export in Google Takeout.",
        "Open Takeout",
    );
    export.connect_clicked(
        clone!(@weak b => move |_| b.new_tab(Some("https://takeout.google.com/"))),
    );
}
