# Bomby

Bomby is an experimental desktop browser for Linux. Its Rust and GTK 3 interface puts the tabs, new-tab button and window controls on one row. **WebKitGTK** handles the web platform and networking, and JavaScriptCore runs page scripts. Bomby has no Chromium dependency. The rendering engine is an existing native library.

![Bomby with the native Silk new tab](assets/new-tab.png)

## Download 0.4.0

| Platform | Installer | Requirements |
| --- | --- | --- |
| Ubuntu | [Download DEB](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.4.0/bomby_0.4.0_amd64.deb) | Ubuntu 24.04 amd64 desktop |
| Fedora | [Download RPM](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.4.0/bomby-0.4.0-1.x86_64.rpm) | Recent Fedora x86_64 with GTK 3 and WebKitGTK 4.1 |
| Windows 11 | [Download WSLg setup](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.4.0/Bomby-0.4.0-Windows-WSLg-x64.exe) | x64, WSL 2, WSLg and a configured Ubuntu-24.04 distribution |

These preview packages are unsigned. Check the [SHA-256 hashes](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.4.0/SHA256SUMS) before installing. Bomby has not had a security audit. Keep your distribution’s WebKitGTK packages up to date. The DEB and RPM were installed in isolated Ubuntu 24.04 and Fedora 44 virtual machines. Both ran WebKit as an ordinary user on a virtual X11 display. The Windows installer payload was checked on Linux. The wizard still needs testing on Windows.

### Linux

Close all Bomby windows before upgrading. In the directory containing the download, run the command for your system.

```sh
# Ubuntu
sudo apt install ./bomby_0.4.0_amd64.deb

# Fedora
sudo dnf install ./bomby-0.4.0-1.x86_64.rpm
```

Open Bomby from your app menu as a regular user. **Settings → Default browser** registers HTTP and HTTPS links on your Linux desktop if you choose **Make default**. Removing the package leaves your profile data in place.

On Ubuntu, use the installed `/usr/bin/bomby` executable. The DEB includes an application-specific AppArmor profile so WebKitGTK can start its sandbox under [Ubuntu’s user namespace restrictions](https://documentation.ubuntu.com/release-notes/24.04/#unprivileged-user-namespace-restrictions). Extracting or copying the executable alone skips that step. If a loose binary reports **Sandbox unavailable**, install the DEB and restart the app. Keep the system restrictions and the WebKit sandbox enabled.

### Windows with WSLg

The setup wizard installs the Linux app through [Microsoft’s WSLg integration](https://learn.microsoft.com/en-us/windows/wsl/tutorials/gui-apps). There is no native Windows build.

1. If needed, run `wsl --install -d Ubuntu-24.04` in an administrator terminal. Follow [Microsoft’s installation guide](https://learn.microsoft.com/en-us/windows/wsl/install) and finish creating your Linux user.
2. Run the setup wizard. It checks WSLg, verifies the embedded DEB and uses APT as root inside Ubuntu-24.04. A network connection is required to fetch dependencies.
3. Launch Bomby from the Start menu or run `wsl -d Ubuntu-24.04 --exec /usr/bin/bomby`.

Profiles, downloads, the optional keyring and browser defaults live in Ubuntu. To remove the app, run `sudo apt remove bomby` there.

## Move from Chrome

Open **Settings → Your profiles → Import all profiles**. Bomby creates a separate local profile for each detected Chrome or Chromium profile. Select **Open profile** in the results. Use the profile button beside the main menu to switch later.

Chrome can take time to save its newest visits. If **Waiting for history** appears, close Chrome normally. Bomby continues automatically. Choose **Use saved data** to proceed immediately, or **Cancel** to stop before the import starts. After one minute Bomby tries the saved data even if the other browser still appears open. If a database is locked, check **Show details**, close Chrome and import again. Uncheck **History** in **Import browser data** to skip the wait entirely.

To keep opening your imported profile, click its profile button and select **Use this profile at startup**. This choice applies when launching Bomby and when opening links from other apps. You can also change it in **Settings → Your profiles → Startup profile**. An explicit `--profile NAME` overrides the selection for that launch. Private windows have their own temporary storage.

For more control, choose **Import Chrome** on a new tab or open `bomby://settings/import`. Pick one profile or all profiles, then select which data to bring across. If nothing is detected, **Choose folder** accepts a Chrome user data directory, a `Default` folder or a `Profile 1` folder. This also works for a folder you can access from WSL.

![Settings open to the Chrome profile importer](assets/import.png)

| Data | What moves |
| --- | --- |
| Bookmarks | HTTP and HTTPS links from local and account bookmark files, with folder paths and toolbar placement. For protected bookmarks, export HTML from Chrome’s Bookmark Manager. |
| History | A record per supported URL with page title and last visit. Google verification links and common sign-in callbacks are skipped. If the file is locked, close Chrome and retry. |
| Settings | Profile name, supported home and startup pages, search provider, language, spelling, font size, default and per-site zoom, toolbar, download prompt, JavaScript and image preferences. |
| Pinned websites | Up to 50 HTTP and HTTPS addresses from Chrome’s pinned tab preferences. The selected site opens first. Background tabs can wait until you select them. |
| New tab shortcuts | Up to ten custom websites saved in Chrome. Automatically suggested sites are skipped. |
| Blocked permissions | Supported global and exact site blocks for location, camera, microphone and notifications. Sites must request access again. |
| Extensions | Compatible local extensions are copied and left disabled for review. Import both Settings and Extensions to bring over compatible toolbar pins. The report explains skipped extensions. |

The importer works in the background. It remembers which profile came from which folder, skips duplicate links, preserves local settings and uses the newer visit when the same URL appears in both histories. To update a profile from 0.3.0, import it again with **History**, **Settings** and **Extensions** selected.

### Pick up new Chrome visits

In an imported profile, choose **Settings → Your profiles → Local history refresh → Refresh now**. To check automatically after that profile’s first regular window opens, turn on **Check when this profile opens**. This option starts off. Private windows skip the check. Refresh uses the same one-minute wait when Chrome may still be saving history. Turning off automatic checks during the wait cancels a pending startup refresh.

Refresh reads new visits from the matching local Chrome or Chromium history file. It leaves Chrome unchanged. Clearing history or turning off **Save browsing history** disconnects refresh. If the file has been replaced, import the profile again to reconnect. For a folder outside the detected locations, use **Choose folder** again. Each refresh checks up to 5,000 new entries or about 16 MiB of links and titles. Bomby tells you if more remain.

**Sign in to sites again in Bomby.** Chrome cookies, signed-in sessions, passwords, passkeys, payment data and extension storage stay in the source browser. Opening Google Accounts signs you into Google’s website if Google accepts the browser. It does not enable Chrome Sync. Google [restricts access to private Chrome APIs](https://blog.chromium.org/2021/01/limiting-private-api-availability-in.html).

### Google Takeout and exported files

To add data to the current profile, open **Import browser data → Choose file**. Select Chrome bookmarks HTML or JSON, history JSON, reading list HTML or a [Google Takeout](https://takeout.google.com/) ZIP containing Chrome data. Bomby reads supported [Chrome exports](https://developers.google.com/data-portability/schema-reference/chrome) directly from the ZIP. Existing preferences take priority. Limits are 2 GiB for the archive, 128 MiB per supported file and 256 MiB combined for selected entries.

For a standalone reading list, keep the filename `Reading List.html`, `ReadingList.html` or `Reading_List.html`. Newly imported links start unread. A repeat import preserves your read status.

### Google Search and verification

Type a query in the address bar and press Enter. Suggestions come from your local history and bookmarks. Use **Settings → Search engine** to choose Google, DuckDuckGo, Bing or Brave.

If Google shows an unusual-traffic check, complete the verification on Google’s page. Check **Privacy and security → Allow JavaScript** if the challenge fails to load. A shared network can trigger [Google’s unusual-traffic warning](https://support.google.com/websearch/answer/86640?hl=en). Google can also [restrict sign-in in embedded browsers](https://support.google.com/accounts/answer/7675428?hl=en). Bomby leaves the verification page open and never automatically retries a challenged search.

## Customize your browser

Choose **Settings → Appearance → New tab background**. Silk and Plain use native GTK controls. **Liquid Glass** uses the upstream [GlassInput and GlassButton components](https://github.com/bilalgursen/liquid-glass/tree/7780238992b64e7938f45a8273a42c84c7e68f1c) over the bundled [Moonrise wallpaper](assets/moonrise.md). It starts in a separate, temporary WebKit context when the tab becomes visible. The glass effect falls back to CSS without accelerated WebGL. Use Preview to check your changes.

![Dark toolbar and Liquid Glass new tab with the CSS fallback](assets/liquid-glass.png)

- **Tabs** — Click **+** or press Ctrl+T. Drag to reorder, middle-click to close or right-click for pin, duplicate, mute and unload. Double-click empty space on the tab strip to maximize or restore the window.
- **Startup** — With browsing history on, pinned websites reopen from the last closed regular window. **On startup → Continue where you left off** also restores the selected website and other web tabs, up to 50 tabs in total. Turning off history clears saved tabs and pins.
- **Shortcuts** — Choose **Appearance → Shortcut type → My shortcuts**. In **Manage shortcuts**, add, edit or rearrange the links shown on any new tab background.
- **Bookmarks** — Click the star or press Ctrl+D to save a page. Repeat to edit its name, address, folders or placement on the bookmarks bar. Press Ctrl+Shift+O and choose **Export** for a bookmarks HTML file.
- **Reading list** — Right-click a tab and choose **Add tab to reading list**. Open **Menu → Reading list** to search and open saved pages or mark them read or unread. Pin the panel button to the toolbar for quick access. Drag the divider to resize the panel on a wide screen.
- **Performance** — Background sites can wait until selected. Memory saver reduces caching in memory while retaining HTTP caching. **Review tabs** lets you unload inactive pages after a warning about unsaved edits. Selecting one reloads it and restores navigation history when available. Preloading initializes WebKit after the first window draws.
- **Automatic tab unloading** — Off by default. Choose a delay in **Settings → Performance** to release untouched background pages. Pinned tabs, pages receiving clicks or keyboard input and pages loading, playing audio or capturing media remain open. Pin important pages because automatic reloading can lose site state.
- **Page timing** — Click the site button left of the address and choose **Page timing**. Compare the first response, document download, DOM readiness and load event, all measured from the start of navigation. WebKit supplies a shorter summary while loading or when JavaScript is off. A feed may keep updating after the load event. These timings stay out of history.
- **Troubleshooting** — **Settings → System → View details** shows the installed WebKitGTK and GTK versions, rendering policy and relevant settings. You can copy the displayed report. It excludes website addresses, file paths, profile names and extension names.
- **Privacy** — The site button beside the address shows connection information. **Privacy and security → Manage sites** lets you search and delete stored data for individual sites. A private window has temporary storage and skips history. Downloaded files remain on disk.
- **Permissions** — Use **Privacy and security → Manage permissions** to control prompts for embedded sign-ins, location, notifications, camera and microphone, or reset a site block. Availability depends on WebKit and the system. Notifications appear inside Bomby. Private windows block these requests. Screen sharing is disabled.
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

Bomby supports a subset of Manifest V2 and V3. It handles static CSS, isolated content scripts, supported HTTP and HTTPS match patterns and exclusions, and local toolbar popups and options pages with classic scripts. For extensions that provide a supported settings page, choose **Options** in the extension manager. Options pages and popups run offline.

Click the puzzle piece, then the pin beside an enabled popup to put it on the toolbar. Up to eight pinned actions fit, depending on window width. The menu keeps access to any that do not fit. Buttons use a local PNG icon when available and a letter otherwise.

Selected APIs include `runtime.id`, `runtime.getManifest()`, basic localization, `storage.local` with a 10 MiB quota, and change events through `storage.onChanged` and `storage.local.onChanged`. Extension storage is local to the profile and removed on uninstall. Extensions are off in private windows.

Chrome Web Store installation, background pages and service workers, privileged tab and network APIs, messaging and synchronized storage are unavailable. Passing the manifest check cannot guarantee an extension’s scripts will run correctly.

## Build and test

On Ubuntu 24.04 with Rust 1.91.1 or later and Cargo installed, run the following from the repository root.

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libsecret-tools xdg-utils fonts-ubuntu adwaita-icon-theme librsvg2-bin python3
cargo build --release --locked
packaging/deb.sh
sudo apt install --reinstall ./target/bomby_0.4.0_amd64.deb
/usr/bin/bomby --profile Work https://example.org/
/usr/bin/bomby --private
/usr/bin/bomby --timing
```

The generated Liquid Glass bundle and [third-party notices](assets/glass-notices.txt) are checked in. To rebuild the bundle after editing `glass/`, run `npm ci` and `npm run build` inside that directory. The script checks the hashes of the pinned upstream sources.

Local profile data is stored under `$XDG_DATA_HOME/bomby/profiles` or `~/.local/share/bomby/profiles`. The cache is under `$XDG_CACHE_HOME/bomby` or `~/.cache/bomby`. Local databases and extension data contain plaintext personal information. Removing profile files leaves keyring entries in place.

```sh
sudo apt install xvfb xauth xdotool xfwm4 at-spi2-core dbus-daemon python3 python3-gi gir1.2-atspi-2.0 gir1.2-gtk-3.0 gnome-keyring openssl
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
tests/keyring.sh
tests/smoke.sh /usr/bin/bomby
tests/desktop.sh /usr/bin/bomby
tests/desktop.sh /usr/bin/bomby --pending-history
tests/desktop.sh /usr/bin/bomby --large-import
tests/appearance.sh /usr/bin/bomby
tests/cache.sh /usr/bin/bomby
tests/startup.sh /usr/bin/bomby
tests/idle.sh /usr/bin/bomby
```

The desktop tests use temporary profiles, local fixtures and Xvfb. The keyring test uses a separate D-Bus session and a synthetic login. The cache test checks repeat loads within a window and across restarts. The startup script runs five new processes on one temporary profile. It times Rust main to the first GTK draw callback and samples the main process’s resident memory 300 ms later. This excludes launch overhead before main, page loading and child process memory.

The pending-history test simulates Chrome finishing a write, cancellation, opting out and a stale process marker. It waits through a real one-minute timeout. The large import test times 250,000 synthetic history entries across two profiles and opens a new tab during migration.

To check Wayland separately, install `weston` and `x11-utils` alongside the desktop test packages and run `tests/wayland.sh /usr/bin/bomby`. This opens a nested Wayland desktop on Xvfb with XWayland disabled.

The idle test takes about six minutes. It waits through a real five-minute timer and verifies that the active tab, a pin and a draft survive while an untouched page reloads on selection.

On desktops that allow WebKit’s sandbox to start directly, omit the executable arguments to test `target/release/bomby` without installation. On a restricted Ubuntu desktop, run `tests/sandbox.sh` separately as an ordinary user to verify that an uninstalled copy keeps the native interface usable when access is denied.

To build and verify all installers on Ubuntu amd64, run the following.

```sh
sudo apt install rpm rpm2cpio cpio nsis icoutils librsvg2-bin 7zip desktop-file-utils
packaging/release.sh
tests/packages.sh
```

The package test checks hashes, extracts all three installers, compares the Linux payloads, validates the desktop file and runs the packaged Linux binary under Xvfb.
