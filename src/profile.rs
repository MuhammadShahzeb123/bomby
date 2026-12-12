use crate::{
    data::{profile_dir, root, Store},
    extensions::Extension,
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
}
pub struct Engine {
    pub context: WebContext,
    pub settings: Settings,
    pub content: UserContentManager,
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
        });
        if !private {
            OPEN.with(|o| o.borrow_mut().insert(name.into(), Rc::downgrade(&profile)));
        }
        Ok(profile)
    }
    pub fn private(&self) -> bool {
        self.dir.is_none()
    }
    pub fn engine(&self) -> &Engine {
        self.engine.get_or_init(|| {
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
                let ctx = WebContext::with_website_data_manager(&data);
                ctx.cookie_manager().unwrap().set_persistent_storage(
                    &dir.join("cookies.sqlite").to_string_lossy(),
                    CookiePersistentStorage::Sqlite,
                );
                ctx
            } else {
                WebContext::new_ephemeral()
            };
            context.set_sandbox_enabled(true);
            context.connect_download_started(crate::downloads::started);
            let engine = Engine {
                context,
                settings: Settings::new(),
                content: UserContentManager::new(),
            };
            self.configure(&engine);
            if let Err(e) = Extension::apply(&self.db, &engine.content) {
                eprintln!("Extensions: {e}")
            }
            engine
        })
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
        s.set_auto_load_images(db.flag("images", true));
        s.set_enable_webgl(db.flag("webgl", true));
        s.set_enable_developer_extras(true);
        s.set_enable_page_cache(!compact);
        s.set_enable_smooth_scrolling(db.flag("smooth", true));
        s.set_media_playback_requires_user_gesture(db.flag("gesture", true));
        s.set_hardware_acceleration_policy(if db.flag("gpu", true) {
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
