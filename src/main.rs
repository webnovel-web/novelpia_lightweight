#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser_args;
mod config;
mod filter;
mod inject_js;
#[cfg(target_os = "linux")]
mod linux_app;
#[cfg(target_os = "macos")]
mod macos_app;
#[cfg(windows)]
mod win_app;

fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = win_app::run() {
            eprintln!("Novelviewer error: {err}");
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Err(err) = linux_app::run() {
            eprintln!("Novelviewer error: {err}");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Err(err) = macos_app::run() {
            eprintln!("Novelviewer error: {err}");
        }
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let mut cfg = config::AppConfig::load_from_path(&config::config_path());
        cfg.apply_cli_args(std::env::args().skip(1));
        println!("Novelviewer unsupported platform.");
        println!("Initial URL: {}", cfg.initial_url());
        println!(
            "Browser args: {}",
            browser_args::build_browser_arguments(&cfg)
        );
    }
}
