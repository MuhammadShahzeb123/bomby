//! A failed bubblewrap launch can abort the entire GTK application before
//! WebKit signals a load failure. Check the Ubuntu restriction once, only
//! when a web context is about to be used. Never turn off the sandbox.
use std::{fs, process::Command, sync::OnceLock};

pub const HELP: &str = "The system blocked WebKit’s sandbox. On Ubuntu, install the Bomby DEB, close all Bomby windows and open the installed app from your application menu.";

pub fn available() -> bool {
    static RESULT: OnceLock<bool> = OnceLock::new();
    *RESULT.get_or_init(|| {
        let restricted =
            fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
                .is_ok_and(|value| value.trim() == "1");
        if !restricted
            || !fs::read_to_string("/proc/self/attr/current")
                .is_ok_and(|label| label.trim() == "unconfined")
        {
            return true;
        }
        // A named profile on the packaged executable already grants userns.
        // For a loose binary, verify the restriction with an inert command.
        // Do not infer denial from the sysctl alone or read the user's home.
        let result = Command::new("/usr/bin/bwrap")
            .env_clear()
            .current_dir("/")
            .args([
                "--unshare-user",
                "--ro-bind",
                "/usr",
                "/usr",
                "--ro-bind-try",
                "/lib",
                "/lib",
                "--ro-bind-try",
                "/lib64",
                "/lib64",
                "--",
                "/usr/bin/true",
            ])
            .output();
        if let Ok(result) = result {
            let reason = String::from_utf8_lossy(&result.stderr);
            if !result.status.success() && denied(&reason) {
                eprintln!("Bomby: {HELP} ({})", reason.trim());
                return false;
            }
        }
        true
    })
}

fn denied(reason: &str) -> bool {
    [
        "Permission denied",
        "Operation not permitted",
        "No permissions to create new namespace",
    ]
    .iter()
    .any(|message| reason.contains(message))
}

#[test]
fn only_report_permission_errors_as_a_restricted_sandbox() {
    assert!(denied("bwrap: setting up uid map: Permission denied"));
    assert!(denied(
        "bwrap: Creating new namespace failed: Operation not permitted"
    ));
    assert!(!denied(
        "bwrap: execvp /usr/bin/true: No such file or directory"
    ));
}
