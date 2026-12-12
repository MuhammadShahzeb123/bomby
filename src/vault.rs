//! One explicitly saved login per HTTPS origin and profile. The desktop Secret
//! Service owns storage. No credentials enter SQLite, argv, or console output.
use crate::{browser::Browser, data, dialogs};
use anyhow::{ensure, Context, Result};
use gtk::{prelude::*, ResponseType};
use javascriptcore::ValueExt;
use std::{
    io::Write,
    process::{Command, Stdio},
    rc::Rc,
};
use webkit2gtk::{WebView, WebViewExt};

fn origin(web: &WebView) -> Option<String> {
    let url = data::web_url(&web.uri()?)?;
    if url.scheme() != "https" || web.is_loading() || !web.tls_info()?.1.is_empty() {
        return None;
    }
    Some(url.origin().ascii_serialization())
}
enum Action {
    Store(Vec<String>),
    Fill,
    Delete,
}

fn keyring(profile: &str, site: &str, action: Action) -> Result<Option<Vec<String>>> {
    let mut cmd = Command::new("secret-tool");
    let mut input = None;
    let fill = matches!(action, Action::Fill);
    match action {
        Action::Store(fields) => {
            input = Some(serde_json::to_vec(&fields)?);
            cmd.args(["store", "--label", &format!("Bomby ({profile}) — {site}")]);
        }
        Action::Fill => {
            cmd.arg("lookup");
        }
        Action::Delete => {
            cmd.arg("clear");
        }
    }
    let mut child = cmd
        .args([
            "application",
            "io.github.bomby.Browser",
            "profile",
            profile,
            "origin",
            site,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Install libsecret-tools and enable a desktop keyring.")?;
    if let Some(data) = input {
        child.stdin.take().unwrap().write_all(&data)?;
    }
    let out = child.wait_with_output()?;
    ensure!(
        out.status.success(),
        "No saved details found or the desktop keyring is unavailable."
    );
    if fill {
        return Ok(Some(serde_json::from_slice(&out.stdout)?));
    }
    Ok(None)
}
pub fn open(b: &Rc<Browser>, contact: bool) {
    if b.profile.private() {
        return b.notify("Autofill is off in private windows.");
    }
    let Some(web) = b.current() else {
        return b.notify("Open an HTTPS page first.");
    };
    let Some(site) = origin(&web) else {
        return b.notify("Autofill requires a loaded page with valid HTTPS.");
    };
    let d = dialogs::dialog(
        b,
        if contact {
            "Contact autofill"
        } else {
            "Password manager"
        },
        &[
            ("Cancel", ResponseType::Cancel),
            ("Delete", ResponseType::Reject),
            ("Fill saved", ResponseType::Apply),
            ("Save / replace", ResponseType::Accept),
        ],
    );
    let area = d.content_area();
    let description = if contact {
        "One contact card for this profile. Fill shares matching fields with this site."
    } else {
        "One login per site in the desktop keyring."
    };
    let label = gtk::Label::new(Some(&format!("{site}\n{description}")));
    label.set_line_wrap(true);
    label.set_max_width_chars(55);
    area.add(&label);
    let prompts: &[&str] = if contact {
        &[
            "Name",
            "Email",
            "Phone",
            "Street address",
            "City",
            "Postal code",
        ]
    } else {
        &["Username or email", "Password"]
    };
    let mut fields = Vec::new();
    for prompt in prompts {
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some(prompt));
        if *prompt == "Password" {
            entry.set_visibility(false);
            entry.set_input_purpose(gtk::InputPurpose::Password);
        }
        area.add(&entry);
        fields.push(entry);
    }
    d.show_all();
    let response = d.run();
    d.close();
    let delete = if contact {
        "Delete this profile’s contact card?".to_owned()
    } else {
        format!("Delete the saved login for {site}?")
    };
    let action = match response {
        ResponseType::Accept => {
            let values: Vec<_> = fields.iter().map(|e| e.text().to_string()).collect();
            if contact && values.iter().all(String::is_empty) {
                return b.notify("Enter contact details to save.");
            }
            if !contact && values[1].is_empty() {
                return b.notify("Enter a password to save.");
            }
            Action::Store(values)
        }
        ResponseType::Reject if dialogs::confirm(b, "Delete saved details", "Delete", &delete) => {
            Action::Delete
        }
        ResponseType::Apply => Action::Fill,
        _ => return,
    };
    let profile = b.profile.name.clone();
    let target = if contact {
        "profile-contact".to_owned()
    } else {
        site.clone()
    };
    glib::MainContext::default().spawn_local(glib::clone!(@weak b, @weak web => async move {
        let result = gio::spawn_blocking(move || keyring(&profile, &target, action)).await;
        match result {
            Ok(Ok(Some(fields))) => {
                if b.current().as_ref() != Some(&web)
                    || origin(&web).as_ref() != Some(&site)
                    || !b.window.is_active()
                {
                    return b.notify("Site or window changed. Try again.");
                }
                let args = serde_json::json!([site, contact, fields]);
                let script = format!("({})(...{})", include_str!("fill.js"), args);
                web.evaluate_javascript(
                    &script,
                    Some("bomby.form-fill"),
                    None,
                    gio::Cancellable::NONE,
                    glib::clone!(@weak b => move |result| {
                        b.notify(if result.is_ok_and(|value| value.to_boolean()) {
                            "Form filled."
                        } else {
                            "No compatible form found."
                        })
                    }),
                );
            }
            Ok(Ok(None)) => b.notify("Desktop keyring updated."),
            Ok(Err(e)) => b.notify(&e.to_string()),
            Err(_) => b.notify("Could not access the desktop keyring."),
        }
    }));
}

#[test]
#[ignore = "requires a temporary unlocked Secret Service session"]
fn isolated_keyring_roundtrip() {
    assert_eq!(
        std::env::var("BOMBY_TEST_KEYRING").as_deref(),
        Ok("temporary")
    );
    let site = "https://synthetic.invalid";
    let profile = "integration";
    keyring(
        profile,
        site,
        Action::Store(vec!["user".into(), "demo".into()]),
    )
    .unwrap();
    assert_eq!(
        keyring(profile, site, Action::Fill).unwrap(),
        Some(vec!["user".into(), "demo".into()])
    );
    assert!(keyring("different", site, Action::Fill).is_err());
    keyring(profile, site, Action::Delete).unwrap();
    assert!(keyring(profile, site, Action::Fill).is_err());
}
