use std::cell::RefCell;
use std::rc::Rc;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

use crate::config::{config_path, is_safe_novelpia_resume_url, AppConfig};
use crate::filter::{is_auth_or_security_url, is_novelpia_url, should_block_request, ResourceKind};
use crate::inject_js::{build_document_script, build_tracker_blocker_script};

pub fn run() -> Result<(), String> {
    let mut cfg = AppConfig::load_from_path(&config_path());
    cfg.apply_cli_args(std::env::args().skip(1));

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Novelpia")
        .with_inner_size(LogicalSize::new(
            cfg.window_width as f64,
            cfg.window_height as f64,
        ))
        .with_maximized(cfg.window_maximized)
        .build(&event_loop)
        .map_err(|e| format!("Failed to create macOS window: {e}"))?;

    let init_script = build_macos_init_script(&cfg);
    let initial_url = cfg.initial_url().to_string();

    let state = Rc::new(RefCell::new(cfg.clone()));

    let state_nav = state.clone();
    let block_ads = cfg.block_ads_trackers;

    let _webview = WebViewBuilder::new()
        .with_url(&initial_url)
        .with_devtools(false)
        .with_incognito(false)
        .with_initialization_script(&init_script)
        .with_navigation_handler(move |url| {
            if should_block_request(&url, ResourceKind::Document, block_ads, false) {
                return false;
            }
            if is_safe_novelpia_resume_url(&url) {
                let mut st = state_nav.borrow_mut();
                if st.last_url.as_deref() != Some(url.as_str()) {
                    st.last_url = Some(url);
                    st.save_to_path(&config_path());
                }
            }
            true
        })
        .with_new_window_req_handler(move |url| {
            // Allow OAuth/security popups (Kakao/Naver/Google/Apple), block extraneous popups.
            is_auth_or_security_url(&url) || is_novelpia_url(&url)
        })
        .build(&window)
        .map_err(|e| format!("Failed to initialize WKWebView: {e}"))?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                let scale = window.scale_factor();
                let logical = size.to_logical::<i32>(scale);
                if logical.width >= 360 && logical.height >= 400 && !window.is_maximized() {
                    let mut st = state.borrow_mut();
                    st.window_width = logical.width;
                    st.window_height = logical.height;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let mut st = state.borrow_mut();
                st.window_maximized = window.is_maximized();
                st.save_to_path(&config_path());
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

fn build_macos_init_script(cfg: &AppConfig) -> String {
    let mut script = build_document_script(cfg.disable_animations);

    if cfg.block_ads_trackers {
        script.push('\n');
        script.push_str(&build_tracker_blocker_script());
    }

    if cfg.block_images {
        script.push_str(
            r#"
(function(){
  var s = document.createElement('style');
  s.textContent = 'img, picture, video { display: none !important; }';
  (document.head || document.documentElement).appendChild(s);
})();
"#,
        );
    }

    script
}
