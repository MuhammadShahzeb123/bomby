Name:           bomby
Version:        %{bomby_version}
Release:        1
Summary:        Experimental Rust desktop browser using WebKitGTK
License:        LicenseRef-Unspecified
URL:            https://github.com/MuhammadShahzeb123/bomby
BuildArch:      x86_64
Requires:       webkit2gtk4.1 >= 2.40
Requires:       gtk3, libsecret, xdg-utils, adwaita-icon-theme
Recommends:     gnome-keyring

# Cargo already strips this binary. Keep its bytes identical across packages.
%global _build_id_links none
%global __os_install_post %{nil}
%global debug_package %{nil}

%description
Desktop web browser with tabbed windows, private browsing, separate profiles
and support for importing local Chrome bookmarks, history and preferences.

%install
mkdir -p "%{buildroot}"
cp -a "%{_sourcedir}/payload/usr" "%{buildroot}/"

%files
/usr/bin/bomby
/usr/share/applications/io.github.bomby.Browser.desktop
/usr/share/icons/hicolor/128x128/apps/io.github.bomby.Browser.png
/usr/share/icons/hicolor/scalable/apps/io.github.bomby.Browser.svg
/usr/share/doc/bomby/
