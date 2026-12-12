mod browser;
mod chrome;
mod data;
mod dialogs;
mod downloads;
mod extensions;
mod files;
mod glass;
mod home;
mod profile;
mod settings;
mod takeout;
mod ui;
mod vault;

use gtk::prelude::*;
use std::time::Instant;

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
    let app = gtk::Application::new(
        Some("io.github.bomby.Browser"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    app.connect_startup(|_| {
        glib::set_application_name("Bomby");
        ui::install_css();
    });
    app.connect_command_line(move |app, cmd| {
        let mut args = cmd
            .arguments()
            .into_iter()
            .skip(1)
            .map(|s| s.to_string_lossy().to_string());
        let mut name = "Default".to_owned();
        let mut private = false;
        let mut timing = false;
        let mut inputs = vec![];
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--private" => private = true,
                "--timing" => timing = true,
                "--profile" => name = args.next().unwrap_or_default(),
                _ if arg.starts_with('-') => {
                    eprintln!("Unknown option: {arg}");
                    return 2;
                }
                _ => inputs.push(arg),
            }
        }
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
        browser::Browser::open(app, profile, urls, timing.then_some(start));
        0
    });
    app.run()
}
