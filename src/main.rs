mod bookmarks;
mod browser;
mod chrome;
mod data;
mod dialogs;
mod downloads;
mod extensions;
mod files;
mod glass;
mod home;
mod permission;
mod profile;
mod reading;
mod sandbox;
mod settings;
mod shortcuts;
mod takeout;
mod ui;
mod vault;

use gtk::prelude::*;
use std::time::Instant;

fn trace(start: Option<Instant>, stage: &str) {
    if let Some(start) = start {
        eprintln!(
            "Bomby {stage}: {:.1} ms",
            start.elapsed().as_secs_f64() * 1000.
        );
    }
}

fn main() -> glib::ExitCode {
    let start = Instant::now();
    if std::env::args().skip(1).any(|s| s == "--help" || s == "-h") {
        println!("bomby [--profile NAME] [--private] [--timing] [URL ...]");
        return glib::ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("Bomby {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    let initial = std::env::args()
        .skip(1)
        .any(|s| s == "--timing")
        .then_some(start);
    let app = gtk::Application::new(
        Some("io.github.bomby.Browser"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    app.connect_startup(move |_| {
        trace(initial, "GTK ready");
        glib::set_application_name("Bomby");
        ui::install_css();
        trace(initial, "style ready");
    });
    app.connect_command_line(move |app, cmd| {
        let start = if cmd.is_remote() {
            Instant::now()
        } else {
            start
        };
        let mut args = cmd
            .arguments()
            .into_iter()
            .skip(1)
            .map(|s| s.to_string_lossy().to_string());
        let mut name = None;
        let mut private = false;
        let mut timing = false;
        let mut inputs = vec![];
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--private" => private = true,
                "--timing" => timing = true,
                "--profile" => name = Some(args.next().unwrap_or_default()),
                _ if arg.starts_with('-') => {
                    eprintln!("Unknown option: {arg}");
                    return 2;
                }
                _ => inputs.push(arg),
            }
        }
        trace(timing.then_some(start), "command received");
        let name = name.unwrap_or_else(|| {
            if private {
                "Private".to_owned()
            } else {
                data::startup_profile(&data::root())
            }
        });
        let profile = match profile::Profile::open(&name, private) {
            Ok(profile) => profile,
            Err(e) => {
                eprintln!("Cannot open profile: {e}");
                return 1;
            }
        };
        let mut urls = vec![];
        for input in inputs {
            match data::resolve(&input, &profile.db.get("search", "Google")) {
                Ok(url) => urls.push(url),
                Err(e) => {
                    eprintln!("{e}");
                    return 2;
                }
            }
        }
        if urls.is_empty() && !profile.private() && !browser::Browser::has_windows(&profile) {
            urls = profile.startup();
        }
        trace(timing.then_some(start), "profile ready");
        browser::Browser::open(app, profile, urls, timing.then_some(start));
        0
    });
    app.run()
}
