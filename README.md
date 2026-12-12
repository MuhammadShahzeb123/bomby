# Bomby

Bomby is an experimental desktop browser for Linux. Its Rust and GTK 3 interface puts the tabs, new-tab button and window controls on one row. **WebKitGTK** handles the web platform and networking, and JavaScriptCore runs page scripts. Bomby has no Chromium dependency. The rendering engine is an existing native library.

![Bomby with the native Silk new tab](assets/new-tab.png)

## Download 0.3.0

| Platform | Installer | Requirements |
| --- | --- | --- |
| Ubuntu | [Download DEB](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.3.0/bomby_0.3.0_amd64.deb) | Ubuntu 24.04 amd64 desktop |
| Fedora | [Download RPM](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.3.0/bomby-0.3.0-1.x86_64.rpm) | Recent Fedora x86_64 with GTK 3 and WebKitGTK 4.1 |
| Windows 11 | [Download WSLg setup](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.3.0/Bomby-0.3.0-Windows-WSLg-x64.exe) | x64, WSL 2, WSLg and a configured Ubuntu-24.04 distribution |

These preview packages are unsigned. Check the [SHA-256 hashes](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.3.0/SHA256SUMS) before installing. Bomby has not had a security audit. Keep your distribution’s WebKitGTK packages up to date. The Linux app was tested on Ubuntu. The RPM and Windows installer payloads were verified on Linux. Fedora installation and the Windows wizard still need testing on those systems.

### Linux

Close all Bomby windows before upgrading. In the directory containing the download, run the command for your system.

```sh
# Ubuntu
sudo apt install ./bomby_0.3.0_amd64.deb

# Fedora
sudo dnf install ./bomby-0.3.0-1.x86_64.rpm
```

Open Bomby from your app menu as a regular user. **Settings → Default browser** registers HTTP and HTTPS links on your Linux desktop if you choose **Make default**. Removing the package leaves your profile data in place.

### Windows with WSLg

The setup wizard installs the Linux app through [Microsoft’s WSLg integration](https://learn.microsoft.com/en-us/windows/wsl/tutorials/gui-apps). There is no native Windows build.

1. If needed, run `wsl --install -d Ubuntu-24.04` in an administrator terminal. Follow [Microsoft’s installation guide](https://learn.microsoft.com/en-us/windows/wsl/install) and finish creating your Linux user.
2. Run the setup wizard. It checks WSLg, verifies the embedded DEB and uses APT as root inside Ubuntu-24.04. A network connection is required to fetch dependencies.
3. Launch Bomby from the Start menu or run `wsl -d Ubuntu-24.04 --exec /usr/bin/bomby`.

Profiles, downloads, the optional keyring and browser defaults live in Ubuntu. To remove the app, run `sudo apt remove bomby` there.

## Move from Chrome

Open **Settings → Your profiles → Import all profiles**. Bomby creates a separate local profile for each detected Chrome or Chromium profile. Select **Open profile** in the results. Use the profile button beside the main menu to switch later.

For more control, choose **Import Chrome** on a new tab or open `bomby://settings/import`. Pick one profile or all profiles, then select which data to bring across. If nothing is detected, **Choose folder** accepts a Chrome user data directory, a `Default` folder or a `Profile 1` folder. This also works for a folder you can access from WSL.

![Settings open to the Chrome profile importer](assets/import.png)

| Data | What moves |
| --- | --- |
| Bookmarks | HTTP and HTTPS links from local and account bookmark files, with folder paths and toolbar placement. For protected bookmarks, export HTML from Chrome’s Bookmark Manager. |
| History | A record per supported URL with page title and last visit. Some sign-in and authorization links are skipped. If the file is locked, close Chrome and retry. |
| Settings | Supported profile name, home and startup pages, search provider, language, spelling, font size, zoom, toolbar, download prompt, JavaScript and image preferences. |
| Extensions | Compatible local extensions are copied and left disabled for review. The report explains skipped extensions. |

The importer reads the selected sources on a worker thread. It remembers which local profile came from which folder, skips duplicate links and preserves existing settings on repeat imports. This is a one-time transfer each time you click Import.

**Sign in to sites again in Bomby.** Chrome cookies, signed-in sessions, passwords, passkeys, payment data and extension storage stay in the source browser. Opening Google Accounts signs you into Google’s website if Google accepts the browser. It does not enable Chrome Sync. Google [restricts access to private Chrome APIs](https://blog.chromium.org/2021/01/limiting-private-api-availability-in.html).

### Google Takeout and exported files

To add data to the current profile, open **Import browser data → Choose file**. Select a Chrome bookmarks HTML or JSON file, history JSON or a [Google Takeout](https://takeout.google.com/) ZIP containing Chrome data. Bomby reads supported bookmark, history and settings entries directly from the ZIP. Existing preferences take priority. Limits are 2 GiB for the archive, 128 MiB per supported file and 256 MiB combined for selected entries.

### Google Search and verification

Type a query in the address bar and press Enter. Suggestions come from your local history and bookmarks. Use **Settings → Search engine** to choose Google, DuckDuckGo, Bing or Brave.

If Google shows an unusual-traffic check, complete the verification on Google’s page. Check **Privacy and security → Allow JavaScript** if the challenge fails to load. A shared network can trigger [Google’s unusual-traffic warning](https://support.google.com/websearch/answer/86640?hl=en). Google can also [restrict sign-in in embedded browsers](https://support.google.com/accounts/answer/7675428?hl=en). Bomby leaves the verification page open and never automatically retries a challenged search.

## Customize your browser

Choose **Settings → Appearance → New tab background**. Silk and Plain use native GTK controls. **Liquid Glass** uses the upstream [GlassInput and GlassButton components](https://github.com/bilalgursen/liquid-glass/tree/7780238992b64e7938f45a8273a42c84c7e68f1c) over the bundled [Moonrise wallpaper](assets/moonrise.md). It starts in a separate, temporary WebKit context when the tab becomes visible. The glass effect falls back to CSS without accelerated WebGL. Use Preview to check your changes.

![Dark toolbar and Liquid Glass new tab with the CSS fallback](assets/liquid-glass.png)

- **Tabs** — Click **+** or press Ctrl+T. Drag to reorder, middle-click to close or right-click for pin, duplicate, mute and unload. Double-click empty space on the tab strip to maximize or restore the window.
- **Performance** — Background sites can wait until selected. Memory saver reduces caching in memory while retaining HTTP caching. **Review tabs** lets you unload inactive pages after a warning about unsaved edits. Selecting one reloads it and restores navigation history when available. Preloading initializes WebKit after the first window draws.
- **Privacy** — The site button beside the address shows connection information. **Privacy and security → Manage sites** lets you search and delete stored data for individual sites. A private window has temporary storage and skips history. Downloaded files remain on disk.
- **Autofill** — On a verified HTTPS page, Password manager can save, fill or delete one login per origin and profile. Contact autofill supports one contact card per profile. They require an unlocked Linux Secret Service keyring. Fill only on sites you trust. Sites can read filled values. Bomby leaves submission to you. Private windows disable these tools.

| Shortcut | Action |
| --- | --- |
| Ctrl+L / Alt+Enter | Focus the address bar / open the typed address in a new tab |
| Ctrl+T / Ctrl+W / Ctrl+Shift+T | New tab / close tab / reopen a closed URL |
| Ctrl+Shift+A / Ctrl+Tab | Search open tabs / switch to the next tab |
| Ctrl+1 through Ctrl+8 / Ctrl+9 | Select a numbered tab / last tab |
| Ctrl+N / Ctrl+Shift+N | New window / private window |
| Ctrl+Shift+M / Ctrl+, | Profiles / settings |
| Ctrl+D / Ctrl+Shift+O / Ctrl+Shift+B | Bookmark / browse bookmarks / toggle bookmarks bar |
| Ctrl+H / Ctrl+J | History / downloads |
| Ctrl+F / Ctrl+P | Find or search settings / print |
| Ctrl+scroll / Ctrl+0 | Adjust site zoom / restore default zoom |
| F11 / F12 | Full screen / Web Inspector |

## Extensions

Open **Extensions** from the main menu. Select a Chrome profile to review installed extensions, or use **Load unpacked → Choose folder**. Review site access before enabling each extension. Reload affected sites after changes. Only install code you trust. Content scripts can read and modify matching pages.

- [Room to read](examples/reading) adds a reading stylesheet to [example.org](https://example.org/).
- [Scratchpad](examples/scratchpad) adds a local note to the puzzle-piece menu. It needs storage permission and no website access.

Bomby supports a subset of Manifest V2 and V3. It handles static CSS, isolated content scripts, supported HTTP and HTTPS match patterns and exclusions, and local toolbar popups with classic scripts. Selected APIs include `runtime.id`, `runtime.getManifest()`, basic localization and `storage.local` with a 10 MiB quota. Extension storage is local to the profile and removed on uninstall. Extensions are off in private windows.

Chrome Web Store installation, background pages and service workers, privileged tab and network APIs, messaging and synchronized storage are unavailable. Passing the manifest check cannot guarantee an extension’s scripts will run correctly.

## Build and test

On Ubuntu 24.04 with Rust 1.91.1 or later and Cargo installed, run the following from the repository root.

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libsecret-tools xdg-utils fonts-ubuntu adwaita-icon-theme
cargo build --release --locked
target/release/bomby
target/release/bomby --profile Work https://example.org/
target/release/bomby --private
target/release/bomby --timing
```

The generated Liquid Glass bundle and [third-party notices](assets/glass-notices.txt) are checked in. To rebuild the bundle after editing `glass/`, run `npm ci` and `npm run build` inside that directory. The script checks the hashes of the pinned upstream sources.

Local profile data is stored under `$XDG_DATA_HOME/bomby/profiles` or `~/.local/share/bomby/profiles`. The cache is under `$XDG_CACHE_HOME/bomby` or `~/.cache/bomby`. Local databases and extension data contain plaintext personal information. Removing profile files leaves keyring entries in place.

```sh
sudo apt install xvfb xauth xdotool xfwm4 at-spi2-core dbus-daemon python3 python3-gi gir1.2-atspi-2.0 gnome-keyring openssl
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
tests/keyring.sh
tests/smoke.sh
tests/desktop.sh
tests/appearance.sh
tests/cache.sh
tests/startup.sh
```

The desktop tests use temporary profiles, local fixtures and Xvfb. The keyring test uses a separate D-Bus session and a synthetic login. The cache test checks repeat loads within a window and across restarts. The startup script runs five new processes on one temporary profile. It times Rust main to the first GTK draw callback and samples the main process’s resident memory 300 ms later. This excludes launch overhead before main, page loading and child process memory.

To build and verify all installers on Ubuntu amd64, run the following.

```sh
sudo apt install rpm rpm2cpio cpio nsis icoutils librsvg2-bin 7zip desktop-file-utils
packaging/release.sh
tests/packages.sh
```

The package test checks hashes, extracts all three installers, compares the Linux payloads, validates the desktop file and runs the packaged Linux binary under Xvfb.
