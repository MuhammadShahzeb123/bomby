use crate::{
    data::{profile_dir, root, Store},
    extensions::{Channel, Events, Extension},
};
use anyhow::Result;
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::{Rc, Weak},
};
use webkit2gtk::{
    CacheModel, CookieAcceptPolicy, CookieManagerExt, CookiePersistentStorage,
    HardwareAccelerationPolicy, Settings, SettingsExt, UserContentManager, WebContext,
    WebContextExt, WebsiteDataManager, WebsiteDataManagerExt,
};

thread_local! {
    static OPEN:RefCell<HashMap<String,Weak<Profile>>>=RefCell::new(HashMap::new());
}

pub struct Profile {
    pub name: String,
    pub dir: Option<PathBuf>,
    pub db: Store,
    engine: OnceCell<Engine>,
    glass: glib::WeakRef<WebContext>,
    pub extension_revision: std::cell::Cell<u64>,
    pub extension_events: Rc<Events>,
}
pub struct Engine {
    pub context: WebContext,
    pub settings: Settings,
    pub content: UserContentManager,
    channels: RefCell<Vec<Channel>>,
}
impl Profile {
    pub fn open(name: &str, private: bool) -> Result<Rc<Self>> {
        let dir = if private {
            None
        } else {
            if let Some(profile) = OPEN.with(|o| o.borrow().get(name).and_then(Weak::upgrade)) {
                return Ok(profile);
            }
            Some(profile_dir(&root(), name)?)
        };
        let db = Store::open(dir.as_deref())?;
        let profile = Rc::new(Self {
            name: name.into(),
            db,
            dir,
            engine: OnceCell::new(),
            glass: glib::WeakRef::new(),
            extension_revision: Default::default(),
            extension_events: Default::default(),
        });
        if !private {
            OPEN.with(|o| o.borrow_mut().insert(name.into(), Rc::downgrade(&profile)));
        }
        Ok(profile)
    }
    pub fn private(&self) -> bool {
        self.dir.is_none()
    }
    /// Liquid Glass views can share an ephemeral pool within this profile.
    /// Website pages always use a different context, even in private windows.
    pub fn glass_context(&self) -> WebContext {
        self.glass.upgrade().unwrap_or_else(|| {
            let context = WebContext::new_ephemeral();
            context.set_sandbox_enabled(true);
            self.glass.set(Some(&context));
            context
        })
    }
    pub fn engine(self: &Rc<Self>) -> Option<&Engine> {
        if !crate::sandbox::available() {
            return None;
        }
        Some(self.engine.get_or_init(|| {
            let context = if let Some(dir) = &self.dir {
                let data = WebsiteDataManager::builder()
                    .base_data_directory(dir.join("web").to_string_lossy().as_ref())
                    .base_cache_directory(
                        glib::user_cache_dir()
                            .join("bomby")
                            .join(&self.name)
                            .to_string_lossy()
                            .as_ref(),
                    )
                    .build();
                WebContext::with_website_data_manager(&data)
            } else {
                WebContext::new_ephemeral()
            };
            context.set_sandbox_enabled(true);
            if let Some(dir) = &self.dir {
                context.set_favicon_database_directory(Some(&dir.join("icons").to_string_lossy()));
                context.cookie_manager().unwrap().set_persistent_storage(
                    &dir.join("cookies.sqlite").to_string_lossy(),
                    CookiePersistentStorage::Sqlite,
                );
            }
            context.connect_download_started(
                glib::clone!(@weak self as profile => move |_, d| crate::downloads::started(&profile, d)),
            );
            let engine = Engine {
                context,
                settings: Settings::new(),
                content: UserContentManager::new(),
                channels: RefCell::default(),
            };
            self.configure(&engine);
            if let Err(e) = self.install_extensions(&engine) {
                eprintln!("Extensions: {e}")
            }
            engine
        }))
    }
    pub fn refresh(&self) {
        if let Some(engine) = self.engine.get() {
            self.configure(engine)
        }
    }
    fn configure(&self, e: &Engine) {
        let s = &e.settings;
        let db = &self.db;
        // DocumentViewer completely disables remote resource caching. Even the
        // lower-memory option must reuse cacheable HTTP resources.
        let compact = db.flag("compact", false);
        s.set_enable_javascript(db.flag("js", true));
        s.set_enable_fullscreen(db.flag("allow_fullscreen", true));
        s.set_auto_load_images(db.flag("images", true));
        s.set_enable_webgl(db.flag("webgl", true));
        s.set_enable_developer_extras(true);
        s.set_default_font_size(db.get("font", "16").parse().unwrap_or(16).clamp(9, 48));
        s.set_minimum_font_size(db.get("minimum_font", "0").parse().unwrap_or(0).min(32));
        s.set_zoom_text_only(db.flag("text_only", false));
        let language = db.get("language", "");
        if crate::data::valid_language(&language) {
            e.context.set_preferred_languages(&[&language]);
        } else {
            let languages = glib::language_names();
            let codes: Vec<_> = languages
                .iter()
                .map(|s| s.as_str().replace('_', "-"))
                .filter(|s| crate::data::valid_language(s))
                .collect();
            let refs: Vec<_> = codes.iter().map(String::as_str).collect();
            if !refs.is_empty() {
                e.context.set_preferred_languages(&refs);
            }
        }
        s.set_enable_page_cache(!compact);
        s.set_enable_smooth_scrolling(db.flag("smooth", true));
        s.set_media_playback_requires_user_gesture(db.flag("gesture", true));
        s.set_hardware_acceleration_policy(if db.flag("gpu", graphics_available()) {
            HardwareAccelerationPolicy::OnDemand
        } else {
            HardwareAccelerationPolicy::Never
        });
        e.context.set_cache_model(if compact {
            CacheModel::DocumentBrowser
        } else {
            CacheModel::WebBrowser
        });
        e.context.set_spell_checking_enabled(db.flag("spell", true));
        e.context
            .cookie_manager()
            .unwrap()
            .set_accept_policy(if db.flag("third", true) {
                CookieAcceptPolicy::NoThirdParty
            } else {
                CookieAcceptPolicy::Always
            });
        if let Some(data) = e.context.website_data_manager() {
            data.set_itp_enabled(db.flag("itp", true));
        }
    }
}

impl Profile {
    pub fn display(&self) -> String {
        if self.private() {
            "Private".to_string()
        } else {
            self.db.get("display_name", &self.name)
        }
    }
    pub fn zoom(&self) -> f64 {
        self.db
            .get("zoom", "100")
            .parse::<u32>()
            .unwrap_or(100)
            .clamp(30, 500) as f64
            / 100.
    }
    pub fn zoom_for(&self, uri: Option<&str>) -> f64 {
        uri.and_then(crate::data::zoom_host)
            .and_then(|host| self.db.site_zoom(&host))
            .map(|value| f64::from(value) / 100.)
            .unwrap_or_else(|| self.zoom())
    }
    fn install_extensions(self: &Rc<Self>, engine: &Engine) -> Result<()> {
        engine.channels.borrow_mut().clear();
        engine
            .channels
            .replace(Extension::apply(self, &engine.content)?);
        Ok(())
    }
    pub fn refresh_extensions(self: &Rc<Self>) -> Result<()> {
        self.extension_events.reset();
        self.extension_revision
            .set(self.extension_revision.get().wrapping_add(1));
        if let Some(engine) = self.engine.get() {
            self.install_extensions(engine)?;
        }
        Ok(())
    }
}

/// Prefer software rendering on virtual desktops without an accessible GPU.
/// An explicit choice in System always overrides detection.
pub fn graphics_available() -> bool {
    use std::{
        ffi::CString,
        fs,
        os::unix::{ffi::OsStrExt, fs::FileTypeExt},
        path::Path,
        sync::OnceLock,
    };
    fn usable(path: &Path) -> bool {
        if !fs::metadata(path).is_ok_and(|m| m.file_type().is_char_device()) {
            return false;
        }
        let Ok(device) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // This is a rendering hint. Let the driver check actual permissions
        // when WebKit opens the device, without initializing it on startup.
        unsafe { libc::access(device.as_ptr(), libc::R_OK | libc::W_OK) == 0 }
    }
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        if std::env::var("LIBGL_ALWAYS_SOFTWARE")
            .is_ok_and(|v| matches!(v.as_str(), "1" | "true" | "yes"))
        {
            return false;
        }
        if ["/dev/dxg", "/dev/nvidia0"]
            .iter()
            .any(|path| usable(Path::new(path)))
        {
            return true;
        }
        fs::read_dir("/dev/dri").is_ok_and(|entries| {
            entries.flatten().any(|e| {
                e.file_name().to_string_lossy().starts_with("renderD") && usable(&e.path())
            })
        })
    })
}
