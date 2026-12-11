use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_START_URL: &str = "https://novelpia.com";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub start_url: String,
    pub last_url: Option<String>,
    pub block_ads_trackers: bool,
    pub block_images: bool,
    pub disable_animations: bool,
    pub disable_gpu: bool,
    pub low_memory_mode: bool,
    pub suspend_on_minimize: bool,
    pub window_width: i32,
    pub window_height: i32,
    pub window_maximized: bool,
    pub debug_mode: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            start_url: DEFAULT_START_URL.to_string(),
            last_url: None,
            block_ads_trackers: true,
            block_images: false,
            disable_animations: true,
            disable_gpu: true,
            low_memory_mode: true,
            suspend_on_minimize: true,
            window_width: 1120,
            window_height: 820,
            window_maximized: false,
            debug_mode: false,
        }
    }
}

impl AppConfig {
    pub fn initial_url(&self) -> &str {
        self.last_url
            .as_deref()
            .filter(|u| is_safe_novelpia_resume_url(u))
            .unwrap_or(&self.start_url)
    }

    pub fn apply_cli_args<I, S>(&mut self, args: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for arg in args {
            match arg.as_ref() {
                "--disable-gpu" => self.disable_gpu = true,
                "--enable-gpu" => self.disable_gpu = false,
                "--block-images" => self.block_images = true,
                "--allow-images" => self.block_images = false,
                "--no-adblock" => self.block_ads_trackers = false,
                "--animations" => self.disable_animations = false,
                "--home" => self.last_url = None,
                "--debug" => self.debug_mode = true,
                other if other.starts_with("https://novelpia.com") => {
                    self.last_url = Some(other.to_string());
                }
                _ => {}
            }
        }
    }

    pub fn parse_ini(content: &str) -> Self {
        let mut cfg = Self::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let val = val.trim();
            match key {
                "start_url" if !val.is_empty() => cfg.start_url = val.to_string(),
                "last_url" => {
                    if val.is_empty() {
                        cfg.last_url = None;
                    } else if is_safe_novelpia_resume_url(val) {
                        cfg.last_url = Some(val.to_string());
                    }
                }
                "block_ads_trackers" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.block_ads_trackers = b;
                    }
                }
                "block_images" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.block_images = b;
                    }
                }
                "disable_animations" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.disable_animations = b;
                    }
                }
                "disable_gpu" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.disable_gpu = b;
                    }
                }
                "low_memory_mode" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.low_memory_mode = b;
                    }
                }
                "suspend_on_minimize" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.suspend_on_minimize = b;
                    }
                }
                "window_width" => {
                    if let Ok(n) = val.parse::<i32>() {
                        cfg.window_width = n.clamp(360, 7680);
                    }
                }
                "window_height" => {
                    if let Ok(n) = val.parse::<i32>() {
                        cfg.window_height = n.clamp(400, 4320);
                    }
                }
                "window_maximized" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.window_maximized = b;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn to_ini(&self) -> String {
        let last_url = self.last_url.as_deref().unwrap_or("");
        format!(
            "# Novelviewer configuration (memory & CPU optimization)\n\
             start_url={}\n\
             last_url={}\n\
             block_ads_trackers={}\n\
             block_images={}\n\
             disable_animations={}\n\
             disable_gpu={}\n\
             low_memory_mode={}\n\
             suspend_on_minimize={}\n\
             window_width={}\n\
             window_height={}\n\
             window_maximized={}\n",
            self.start_url,
            last_url,
            self.block_ads_trackers,
            self.block_images,
            self.disable_animations,
            self.disable_gpu,
            self.low_memory_mode,
            self.suspend_on_minimize,
            self.window_width,
            self.window_height,
            self.window_maximized,
        )
    }

    pub fn load_from_path(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(content) => Self::parse_ini(&content),
            Err(_) => Self::default(),
        }
    }

    #[allow(dead_code)]
    pub fn save_to_path(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, self.to_ini());
    }
}

pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            if !local_app_data.trim().is_empty() {
                return PathBuf::from(local_app_data).join("Novelviewer");
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("Novelviewer");
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("novelviewer");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".config").join("novelviewer");
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.join("data");
        }
    }
    PathBuf::from("novelviewer_data")
}

pub fn config_path() -> PathBuf {
    data_dir().join("novelviewer.ini")
}

#[allow(dead_code)]
pub fn webview_data_dir() -> PathBuf {
    data_dir().join("WebView2")
}

#[allow(dead_code)]
pub fn debug_log_path() -> PathBuf {
    data_dir().join("debug.log")
}

pub fn is_safe_novelpia_resume_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://novelpia.com")
        || lower.starts_with("https://www.novelpia.com")
        || lower.starts_with("https://m.novelpia.com"))
        && !lower.contains("/proc/logout")
}

fn parse_bool(val: &str) -> Option<bool> {
    match val.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_roundtrip_preserves_values() {
        let mut cfg = AppConfig::default();
        cfg.last_url = Some("https://novelpia.com/viewer/12345".to_string());
        cfg.block_images = true;
        cfg.disable_gpu = true;
        cfg.window_width = 900;
        cfg.window_height = 700;
        cfg.window_maximized = true;

        let serialized = cfg.to_ini();
        let parsed = AppConfig::parse_ini(&serialized);
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn ignores_non_novelpia_resume_urls() {
        let ini = "last_url=https://accounts.kakao.com/login\n";
        let cfg = AppConfig::parse_ini(ini);
        assert_eq!(cfg.last_url, None);
        assert_eq!(cfg.initial_url(), DEFAULT_START_URL);
    }

    #[test]
    fn cli_args_override_config() {
        let mut cfg = AppConfig::default();
        cfg.apply_cli_args([
            "--enable-gpu",
            "--block-images",
            "https://novelpia.com/novel/42",
        ]);
        assert!(!cfg.disable_gpu);
        assert!(cfg.block_images);
        assert_eq!(cfg.initial_url(), "https://novelpia.com/novel/42");
    }
}
