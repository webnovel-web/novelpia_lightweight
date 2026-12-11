use std::cell::RefCell;
use std::rc::Rc;

use gtk::gdk::ModifierType;
use gtk::glib;
use gtk::prelude::*;
use gtk::{Window, WindowType};
use webkit2gtk::{
    CacheModel, HardwareAccelerationPolicy, LoadEvent, ProcessModel, SettingsExt, URIRequestExt,
    UserContentInjectedFrames, UserContentManager, UserContentManagerExt, UserScript,
    UserScriptInjectionTime, WebContext, WebContextExt, WebView, WebViewExt, WebsiteDataManager,
};

use crate::config::{
    config_path, data_dir, is_safe_novelpia_resume_url, AppConfig, DEFAULT_START_URL,
};
use crate::filter::{is_auth_or_security_url, is_novelpia_url};
use crate::inject_js::{build_document_script, build_tracker_blocker_script};

struct LinuxState {
    config: AppConfig,
    is_fullscreen: bool,
}

impl LinuxState {
    fn save_config(&self) {
        self.config.save_to_path(&config_path());
    }
}

pub fn run() -> Result<(), String> {
    gtk::init().map_err(|e| format!("GTK init failed: {e}"))?;

    let mut cfg = AppConfig::load_from_path(&config_path());
    cfg.apply_cli_args(std::env::args().skip(1));

    let base_dir = data_dir();
    let webkit_data = base_dir.join("webkit_data");
    let webkit_cache = base_dir.join("webkit_cache");
    let _ = std::fs::create_dir_all(&webkit_data);
    let _ = std::fs::create_dir_all(&webkit_cache);

    let data_mgr = WebsiteDataManager::builder()
        .base_data_directory(webkit_data.to_string_lossy().as_ref())
        .base_cache_directory(webkit_cache.to_string_lossy().as_ref())
        .build();

    let context = WebContext::with_website_data_manager(&data_mgr);
    // DocumentViewer is WebKitGTK's lowest-memory cache model; SharedSecondaryProcess
    // keeps a single WebProcess for our single dedicated Novelpia window.
    context.set_cache_model(CacheModel::DocumentViewer);
    context.set_process_model(ProcessModel::SharedSecondaryProcess);

    let ucm = UserContentManager::new();
    let mut init_js = build_document_script(cfg.disable_animations);
    if cfg.block_ads_trackers {
        init_js.push('\n');
        init_js.push_str(&build_tracker_blocker_script());
    }
    let user_script = UserScript::new(
        &init_js,
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
    ucm.add_script(&user_script);

    let webview = WebView::builder()
        .web_context(&context)
        .user_content_manager(&ucm)
        .build();

    if let Some(settings) = WebViewExt::settings(&webview) {
        settings.set_enable_developer_extras(false);
        settings.set_enable_page_cache(false);
        settings.set_enable_smooth_scrolling(false);
        settings.set_enable_webgl(false);
        settings.set_auto_load_images(!cfg.block_images);
        if cfg.disable_gpu {
            settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        }
    }

    let window = Window::new(WindowType::Toplevel);
    window.set_title("Novelpia");
    window.set_default_size(cfg.window_width, cfg.window_height);
    if cfg.window_maximized {
        window.maximize();
    }
    window.add(&webview);

    let state = Rc::new(RefCell::new(LinuxState {
        config: cfg.clone(),
        is_fullscreen: false,
    }));

    webview.load_uri(cfg.initial_url());

    // Keep Novelpia target="_blank" links in the same WebView (zero extra renderer RAM).
    {
        let wv = webview.clone();
        webview.connect_create(move |_, nav_action| {
            if let Some(req) = nav_action.request() {
                if let Some(uri) = req.uri() {
                    let uri_str = uri.as_str();
                    if is_novelpia_url(uri_str) && !is_auth_or_security_url(uri_str) {
                        wv.load_uri(uri_str);
                        return None;
                    }
                }
            }
            None
        });
    }

    // Remember last visited Novelpia URL.
    {
        let st = state.clone();
        webview.connect_load_changed(move |wv, event| {
            if event == LoadEvent::Finished {
                if let Some(uri) = wv.uri() {
                    let uri_str = uri.as_str();
                    if is_safe_novelpia_resume_url(uri_str) {
                        let mut s = st.borrow_mut();
                        if s.config.last_url.as_deref() != Some(uri_str) {
                            s.config.last_url = Some(uri_str.to_string());
                            s.save_config();
                        }
                    }
                }
            }
        });
    }

    // Keyboard shortcuts (zero UI chrome, matching Windows shortcuts).
    {
        let st = state.clone();
        let wv = webview.clone();
        let win = window.clone();
        window.connect_key_press_event(move |_, ev| {
            let keyval = ev.keyval();
            let mods = ev.state();
            let ctrl = mods.contains(ModifierType::CONTROL_MASK);
            let shift = mods.contains(ModifierType::SHIFT_MASK);
            let alt = mods.contains(ModifierType::MOD1_MASK);

            let name = keyval.name();
            let key_str = name.as_deref().unwrap_or("");

            // F11: Fullscreen toggle
            if key_str == "F11" && !ctrl && !shift && !alt {
                let mut s = st.borrow_mut();
                if s.is_fullscreen {
                    win.unfullscreen();
                    s.is_fullscreen = false;
                } else {
                    win.fullscreen();
                    s.is_fullscreen = true;
                }
                return glib::Propagation::Stop;
            }

            // F5 or Ctrl+R: Reload
            if (key_str == "F5" && !ctrl && !alt)
                || (ctrl && !shift && !alt && key_str.eq_ignore_ascii_case("r"))
            {
                wv.reload();
                return glib::Propagation::Stop;
            }

            // Alt+Left / Alt+Right: History navigation
            if alt && !ctrl && !shift && key_str == "Left" {
                wv.go_back();
                return glib::Propagation::Stop;
            }
            if alt && !ctrl && !shift && key_str == "Right" {
                wv.go_forward();
                return glib::Propagation::Stop;
            }

            // Ctrl+Shift+I: Toggle native WebKitGTK image auto-loading + reload
            if ctrl && shift && !alt && key_str.eq_ignore_ascii_case("i") {
                let block_images = {
                    let mut s = st.borrow_mut();
                    s.config.block_images = !s.config.block_images;
                    s.save_config();
                    s.config.block_images
                };
                if let Some(settings) = WebViewExt::settings(&wv) {
                    settings.set_auto_load_images(!block_images);
                }
                wv.reload();
                return glib::Propagation::Stop;
            }

            // Ctrl+Shift+G: Toggle disable_gpu for next launch
            if ctrl && shift && !alt && key_str.eq_ignore_ascii_case("g") {
                let mut s = st.borrow_mut();
                s.config.disable_gpu = !s.config.disable_gpu;
                s.save_config();
                return glib::Propagation::Stop;
            }

            // Ctrl+Shift+H: Novelpia home
            if ctrl && shift && !alt && key_str.eq_ignore_ascii_case("h") {
                wv.load_uri(DEFAULT_START_URL);
                return glib::Propagation::Stop;
            }

            // Ctrl + / - / 0: Zoom
            if ctrl && !shift && !alt {
                match key_str {
                    "plus" | "equal" | "KP_Add" => {
                        let next = (wv.zoom_level() + 0.1).clamp(0.5, 2.5);
                        wv.set_zoom_level(next);
                        return glib::Propagation::Stop;
                    }
                    "minus" | "KP_Subtract" => {
                        let next = (wv.zoom_level() - 0.1).clamp(0.5, 2.5);
                        wv.set_zoom_level(next);
                        return glib::Propagation::Stop;
                    }
                    "0" | "KP_0" => {
                        wv.set_zoom_level(1.0);
                        return glib::Propagation::Stop;
                    }
                    _ => {}
                }
            }

            glib::Propagation::Proceed
        });
    }

    // Persist window geometry on close.
    {
        let st = state.clone();
        window.connect_delete_event(move |win, _| {
            let (w, h) = win.size();
            let maximized = win.is_maximized();
            let mut s = st.borrow_mut();
            if !maximized && !s.is_fullscreen && w >= 360 && h >= 400 {
                s.config.window_width = w;
                s.config.window_height = h;
            }
            s.config.window_maximized = maximized;
            s.save_config();
            gtk::main_quit();
            glib::Propagation::Proceed
        });
    }

    window.show_all();
    gtk::main();
    Ok(())
}
