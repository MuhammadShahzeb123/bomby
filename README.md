# Bomby

Bomby is an experimental Linux desktop browser. Rust handles the tabs, address bar, profile lifecycle, settings, imports and extension loader. GTK 3 draws the interface. WebKitGTK and JavaScriptCore provide rendering, networking and JavaScript. There is no Chromium dependency. The rendering engine is an existing native library, so this is a partial Rust implementation.

![Bomby new tab](assets/new-tab.png)

## Download 0.2.0

| Platform | Package | Requirements |
| --- | --- | --- |
| Linux | [Ubuntu installer](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.2.0/bomby_0.2.0_amd64.deb) | Ubuntu 24.04 amd64 with a graphical desktop |
| Windows | [WSLg setup wizard](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.2.0/Bomby-0.2.0-Windows-WSLg-x64.exe) | Windows 11 x64, WSL 2, WSLg and a configured Ubuntu-24.04 distribution |

Both packages are unsigned previews. Compare downloads against the [SHA-256 checksums](https://github.com/MuhammadShahzeb123/bomby/releases/download/v0.2.0/SHA256SUMS). Bomby has not had a security audit. Keep WebKitGTK updated and evaluate the browser with a test profile.

### Linux

In the download directory, run `sudo apt install ./bomby_0.2.0_amd64.deb`. Launch Bomby from your app menu as a regular desktop user. To uninstall, run `sudo apt remove bomby`. Your local profile remains available.

### Windows with WSLg

The installer runs the Linux app through [Microsoft's WSLg desktop integration](https://learn.microsoft.com/en-us/windows/wsl/tutorials/gui-apps). This release has no native Windows browser engine. The installer payload was verified on Linux. Installation on Windows still needs testing.

1. If needed, use an administrator terminal to run `wsl --install -d Ubuntu-24.04`. Restart if prompted, then launch Ubuntu-24.04 and finish creating your Linux user. See [Microsoft's WSL setup guide](https://learn.microsoft.com/en-us/windows/wsl/install).
2. Open the downloaded setup wizard. It checks for WSLg and the Ubuntu-24.04 distribution, verifies the embedded package checksum and runs APT as root inside that distribution. Installation requires internet access for dependencies.
3. Launch Bomby from the Start menu or run `wsl -d Ubuntu-24.04 --exec /usr/bin/bomby` in Windows Terminal.

Downloads, profile data and the optional keyring live in Ubuntu. A working Linux Secret Service is required for password and contact storage. Desktop defaults only affect the Linux environment. To uninstall, run `sudo apt remove bomby` inside Ubuntu-24.04.

## Build from source on Ubuntu 24.04

With Rust 1.91.1 or later and Cargo installed, run the following from the repository root.

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libsecret-tools xdg-utils fonts-ubuntu adwaita-icon-theme librsvg2-common
cargo build --release --locked
target/release/bomby
target/release/bomby --profile Work https://example.org/
target/release/bomby --private
```

To build and install a desktop entry, icon and binary on Ubuntu 24.04 amd64, run the following.

```sh
packaging/deb.sh
sudo apt install ./target/bomby_0.2.0_amd64.deb
```

**Settings → Make default** asks the desktop to register Bomby for HTTP and HTTPS. Installation alone leaves your default browser unchanged.

## Browsing

The new tab pairs [Moonrise](assets/moonrise.md) with a native glass search field. Use the sliders in the lower right to dim the wallpaper, change the clock format or hide shortcuts. The Rust renderer samples the local wallpaper and caches the refraction effect per control. It takes visual inspiration from [Liquid Glass UI](https://liquidglass.onemorethink.dev/). No remote scripts or artwork load when you open a new tab.

- Type a URL or query in either search box. Bare domains use HTTPS. Localhost and loopback addresses can use HTTP. Choose Google, DuckDuckGo, Bing or Brave in Settings.
- Click the profile initial to open or create a separate profile. Regular windows for one profile share website storage. Each new private session uses an ephemeral WebKit context and an in-memory database. It discards bookmarks when the session closes and skips history. Files you download remain on disk.
- Reorder tabs by dragging them. The menu includes print, find, developer tools, zoom, mute, a Google Accounts shortcut and site data controls. Downloads prompt for a destination.
- Settings include WebGL, hardware acceleration, smooth scrolling, tracking prevention, third-party cookies, media playback, JavaScript, images, spell checking and history. Compact mode limits page caching. Optional startup preloading initializes the WebKit context without requesting a website.

| Shortcut | Action |
| --- | --- |
| Ctrl+L | Focus the address bar |
| Ctrl+T / Ctrl+W | Open or close a tab |
| Ctrl+Shift+T | Reopen a closed URL in this window |
| Ctrl+Tab / Ctrl+Shift+Tab | Next or previous tab |
| Ctrl+N / Ctrl+Shift+N | Open a window or a private window |
| Ctrl+D / Ctrl+Shift+O | Toggle a bookmark or browse bookmarks |
| Ctrl+H / Ctrl+F | History or find in page |
| Ctrl+, | Settings |
| F11 / F12 | Full screen or Web Inspector |

## Move bookmarks and history

Choose **Import** on a new tab in the destination profile. Select a Chrome bookmarks HTML export, a Chrome Bookmarks JSON file or a [Google Takeout](https://takeout.google.com/) history JSON export. Extract archives first. See [Google’s Chrome export schema](https://developers.google.com/data-portability/schema-reference/chrome) for the formats.

The importer reads one file up to 128 MiB on a worker thread. It flattens bookmark folders, keeps one record per URL per list, ignores duplicate URLs and skips schemes other than HTTP and HTTPS. It uses a single SQLite transaction. The library displays the first 200 results for a search.

The Google shortcut opens the sign-in website. Signing in does not connect the profile to Chrome Sync. Google [restricts private Chrome APIs](https://blog.chromium.org/2021/01/limiting-private-api-availability-in.html). Bomby has no account-level synchronization, automatic password or passkey migration, session transfer or Chrome cookie import. Sign in to sites in Bomby.

## Autofill

On a loaded HTTPS page, use **Password manager** to save, fill or delete one login for that exact origin and profile. **Contact autofill** maintains one shared contact card per profile. Both use the Linux Secret Service through libsecret-tools and require an unlocked desktop keyring. Use **Fill saved** only on a site you trust. Once filled, the site can read the values. The browser does not submit forms.

The fill helper targets visible fields in same-origin forms in the top frame. Contact fields need supported autocomplete attributes. Multi-step sign-ins, payment cards, passkeys and automatic password capture are unsupported. Private windows disable both tools. Removing a profile directory does not remove keyring entries.

## Extensions

Open **Extensions → Load unpacked** and select [examples/reading](examples/reading). Visit https://example.org/ to see the stylesheet. Enable, disable or remove an extension through the same dialog, then reload affected pages.

Only install code you trust. Extension sources are copied into the profile. The loader accepts a subset of Manifest V3 with a single content script entry, explicit HTTP or HTTPS host patterns ending in /*, top-frame CSS and JavaScript in an isolated world. Scripts run at document start or end. It lacks Chrome Web Store integration, background workers, chrome.* APIs, toolbar actions and the full WebExtensions permission model.

## Data and tests

Regular profile data lives in `$XDG_DATA_HOME/bomby/profiles` or `~/.local/share/bomby/profiles`. Cache files use `$XDG_CACHE_HOME/bomby` or `~/.cache/bomby`. Local profile databases contain personal information in plaintext. Avoid sharing them.

```sh
sudo apt install xvfb xauth xdotool dbus-daemon python3 gnome-keyring
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
tests/keyring.sh
tests/smoke.sh
tests/startup.sh
```

To produce both installers and verify the embedded payload on Ubuntu amd64, run the following after building from source.

```sh
sudo apt install nsis icoutils librsvg2-bin 7zip desktop-file-utils
packaging/release.sh
tests/packages.sh
```

The package check extracts both installers, compares their contents, validates the desktop file and runs the Linux binary under Xvfb. It does not execute Windows code.

The keyring test uses a disposable D-Bus session and a synthetic login. The GUI smoke test uses Xvfb, temporary profiles and a loopback web server. It exercises navigation, JavaScript, bookmarks, tabs, profile separation, ephemeral storage, form logic and content script injection.

The startup script opens five fresh processes on one temporary profile. It reports elapsed time from the start of Rust main to the first GTK draw callback and samples the main process’s resident memory 300 ms later. This measures a native new tab. Page loading, child process memory, process launch before main and GPU performance are outside that measurement. No comparative performance or Chrome parity claim is intended.
