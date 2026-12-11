#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser_args;
mod config;
mod filter;
mod inject_js;
#[cfg(windows)]
mod win_app;

fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = win_app::run() {
            eprintln!("Novelviewer error: {err}");
        }
    }

    #[cfg(not(windows))]
    {
        let mut cfg = config::AppConfig::load_from_path(&config::config_path());
        cfg.apply_cli_args(std::env::args().skip(1));
        println!("Novelviewer targets Windows WebView2.");
        println!("Initial URL: {}", cfg.initial_url());
        println!(
            "Browser args: {}",
            browser_args::build_browser_arguments(&cfg)
        );
    }
}
