use crate::config::AppConfig;

/// Constructs Chromium / WebView2 command-line flags tuned specifically to minimize
/// both RAM and CPU overhead for a single-site Novelpia reading window.
#[allow(dead_code)]
pub fn build_browser_arguments(cfg: &AppConfig) -> String {
    let mut args: Vec<&str> = vec![
        // Strip browser chrome, extensions, sync, and background network chatter (saves RAM + CPU)
        "--disable-extensions",
        "--disable-background-networking",
        "--disable-sync",
        "--disable-translate",
        "--disable-default-apps",
        "--disable-component-update",
        "--disable-domain-reliability",
        "--disable-client-side-phishing-detection",
        "--disable-breakpad",
        "--no-first-run",
        "--metrics-recording-only",
        // Disable BackForwardCache (prevents keeping full previous chapters in RAM)
        // and Edge-specific sidebar/hub/optimization bloat.
        "--disable-features=BackForwardCache,Translate,OptimizationHints,MediaRouter,DialMediaRouteProvider,InterestFeedContentSuggestions,AutofillServerCommunication,msEdgeSidebarV2,msHubApps,msUndersideButton",
        // Single renderer process for a single dedicated window.
        "--renderer-process-limit=1",
        // Keep disk and media caches small.
        "--disk-cache-size=10485760",
        "--media-cache-size=1048576",
    ];

    if cfg.low_memory_mode {
        // Favor lower V8 heap size over aggressive JIT memory expansion.
        args.push("--js-flags=--max-old-space-size=128 --optimize-for-size");
    }

    if cfg.disable_gpu {
        // Extreme RAM mode: eliminates the dedicated GPU process (~50-100 MB RAM),
        // at the tradeoff of software rendering on CPU during fast scrolling.
        args.push("--disable-gpu");
        args.push("--disable-gpu-compositing");
    }

    args.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_args_enable_low_mem_and_disable_gpu() {
        let cfg = AppConfig::default();
        let args = build_browser_arguments(&cfg);
        assert!(args.contains("--renderer-process-limit=1"));
        assert!(args.contains("BackForwardCache"));
        assert!(args.contains("--optimize-for-size"));
        assert!(args.contains("--disable-gpu"));
        assert!(args.contains("--disable-gpu-compositing"));
    }

    #[test]
    fn enable_gpu_omits_disable_gpu_flags() {
        let mut cfg = AppConfig::default();
        cfg.disable_gpu = false;
        let args = build_browser_arguments(&cfg);
        assert!(!args.contains("--disable-gpu"));
    }
}
