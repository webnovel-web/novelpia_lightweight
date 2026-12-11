/// Resource categories mapped from WebView2 `COREWEBVIEW2_WEB_RESOURCE_CONTEXT`.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    Document,
    Stylesheet,
    Image,
    Media,
    Font,
    Script,
    XhrOrFetch,
    Other,
}

/// Domains that must never be blocked (authentication, OAuth popups, anti-bot challenges).
const AUTH_AND_SECURITY_DOMAINS: &[&str] = &[
    "kauth.kakao.com",
    "accounts.kakao.com",
    "logins.daum.net",
    "nid.naver.com",
    "accounts.google.com",
    "apis.google.com",
    "appleid.apple.com",
    "challenges.cloudflare.com",
    "hcaptcha.com",
    "recaptcha.net",
    "www.google.com",
];

/// Third-party ad, analytics, and telemetry hosts blocked at network level
/// before download, JS parsing, or V8 heap allocation.
const BLOCKED_TRACKER_HOSTS: &[&str] = &[
    // Google Ads / Analytics / Tag Manager
    "googletagmanager.com",
    "google-analytics.com",
    "analytics.google.com",
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "adservice.google.com",
    "pagead2.googlesyndication.com",
    "tpc.googlesyndication.com",
    "fundingchoicesmessages.google.com",
    // Meta / Facebook Pixel
    "connect.facebook.net",
    // Korean Ad / Analytics networks (carefully preserving Kakao/Naver login hosts)
    "ad.daum.net",
    "track.tiara.kakao.com",
    "wcs.naver.net",
    "siape.veta.naver.com",
    "adcr.naver.com",
    "dable.io",
    "api.dable.io",
    "static.dable.io",
    "mobon.net",
    "img.mobon.net",
    "mediacategory.com",
    "widerplanet.com",
    "acecounter.com",
    "ngc.nsm-corp.com",
    "criteo.com",
    "criteo.net",
    "taboola.com",
    "outbrain.com",
    // General telemetry / session replay / marketing SDKs
    "clarity.ms",
    "hotjar.com",
    "static.hotjar.com",
    "sentry.io",
    "amplitude.com",
    "mixpanel.com",
    "appsflyer.com",
    "braze.com",
    "branch.io",
    "onesignal.com",
    "adnxs.com",
    "rubiconproject.com",
    "pubmatic.com",
    "openx.net",
    "casalemedia.com",
    "amazon-adsystem.com",
    // Novelpia-observed third-party ad/conversion trackers & unused widgets
    "cueknow.co.kr",
    "ad4989.co.kr",
    "creativecdn.com",
    "dnh523js9661q.cloudfront.net",
    "translate.google.com",
    "translate.googleapis.com",
];

/// Specific path substrings on shared CDN hosts that belong to ads/trackers only.
const BLOCKED_URL_PATTERNS: &[&str] = &[
    "t1.daumcdn.net/adfit",
    "t1.daumcdn.net/kas",
    "ssl.pstatic.net/adimg",
    "facebook.com/tr",
    "novelpia.com/js/gtag",
    "gstatic.com/_/translate_http/",
];

pub fn extract_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host_port = rest.split('/').next()?;
    let host_port = host_port.split('?').next()?;
    let host_port = host_port.split('#').next()?;
    let host = host_port.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain
        || (host.len() > domain.len()
            && host.ends_with(domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

pub fn is_novelpia_url(url: &str) -> bool {
    let Some(host) = extract_host(url) else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host_matches(&host, "novelpia.com")
}

#[allow(dead_code)]
pub fn is_auth_or_security_url(url: &str) -> bool {
    let Some(host) = extract_host(url) else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    AUTH_AND_SECURITY_DOMAINS
        .iter()
        .any(|domain| host_matches(&host, domain))
}

#[allow(dead_code)]
pub fn should_block_request(
    url: &str,
    kind: ResourceKind,
    block_ads_trackers: bool,
    block_images: bool,
) -> bool {
    let lower = url.to_ascii_lowercase();

    // Always allow data/blob/about schemes used internally by pages.
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return false;
    }

    let Some(host) = extract_host(&lower) else {
        return false;
    };

    // Never interfere with login/OAuth or anti-bot verification.
    if AUTH_AND_SECURITY_DOMAINS
        .iter()
        .any(|domain| host_matches(host, domain))
    {
        return false;
    }

    if block_ads_trackers {
        if BLOCKED_TRACKER_HOSTS
            .iter()
            .any(|domain| host_matches(host, domain))
        {
            return true;
        }
        if BLOCKED_URL_PATTERNS.iter().any(|pat| lower.contains(pat)) {
            return true;
        }
    }

    if block_images && matches!(kind, ResourceKind::Image | ResourceKind::Media) {
        // Keep tiny favicons or inline UI sprites if desired? Blocking all Image/Media
        // requests gives maximum RAM+CPU savings during pure text reading.
        return true;
    }

    false
}

/// Generates a WebKit Content Blocker JSON rule list (compatible with Linux WebKitGTK
/// `UserContentFilterStore` and macOS `WKContentRuleListStore`) from the shared blocklists.
#[allow(dead_code)]
pub fn build_webkit_content_rules_json(block_ads_trackers: bool, block_images: bool) -> String {
    let mut rules: Vec<String> = Vec::new();

    let unless_domains: String = AUTH_AND_SECURITY_DOMAINS
        .iter()
        .map(|d| format!("\"*{d}\""))
        .collect::<Vec<_>>()
        .join(",");

    if block_ads_trackers {
        for host in BLOCKED_TRACKER_HOSTS {
            let escaped = host.replace('.', "\\\\.");
            rules.push(format!(
                "{{\"trigger\":{{\"url-filter\":\"^https?://([^/]+\\\\.)?{escaped}([:/]|$)\",\"unless-domain\":[{unless_domains}]}},\"action\":{{\"type\":\"block\"}}}}"
            ));
        }
        for pat in BLOCKED_URL_PATTERNS {
            let escaped = pat.replace('.', "\\\\.").replace('/', "\\\\/");
            rules.push(format!(
                "{{\"trigger\":{{\"url-filter\":\"{escaped}\",\"unless-domain\":[{unless_domains}]}},\"action\":{{\"type\":\"block\"}}}}"
            ));
        }
    }

    if block_images {
        rules.push(format!(
            "{{\"trigger\":{{\"url-filter\":\"^https?://\",\"resource-type\":[\"image\",\"media\"],\"unless-domain\":[{unless_domains}]}},\"action\":{{\"type\":\"block\"}}}}"
        ));
    }

    format!("[{}]", rules.join(","))
}

/// Returns the list of blocked tracker hosts for lightweight JS-level filtering on platforms
/// where a WebView wrapper does not expose native content-rule stores.
#[allow(dead_code)]
pub fn blocked_tracker_hosts() -> &'static [&'static str] {
    BLOCKED_TRACKER_HOSTS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_known_trackers_and_ads() {
        assert!(should_block_request(
            "https://www.googletagmanager.com/gtag/js?id=G-123",
            ResourceKind::Script,
            true,
            false
        ));
        assert!(should_block_request(
            "https://wcs.naver.net/wcslog.js",
            ResourceKind::Script,
            true,
            false
        ));
        assert!(should_block_request(
            "https://t1.daumcdn.net/adfit/static/ba.min.js",
            ResourceKind::Script,
            true,
            false
        ));
        assert!(should_block_request(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            ResourceKind::Script,
            true,
            false
        ));
        assert!(should_block_request(
            "https://assets.cueknow.co.kr/script/setconv.min.30.js",
            ResourceKind::Script,
            true,
            false
        ));
        assert!(should_block_request(
            "https://tags.creativecdn.com/Ia2n3reS3UT3JNA477ic.js",
            ResourceKind::Script,
            true,
            false
        ));
        assert!(should_block_request(
            "https://translate.google.com/translate_a/element.js",
            ResourceKind::Script,
            true,
            false
        ));
    }

    #[test]
    fn allows_novelpia_and_oauth_domains() {
        assert!(!should_block_request(
            "https://novelpia.com/viewer/123456",
            ResourceKind::Document,
            true,
            false
        ));
        assert!(!should_block_request(
            "https://kauth.kakao.com/oauth/authorize?client_id=abc",
            ResourceKind::Document,
            true,
            true
        ));
        assert!(!should_block_request(
            "https://nid.naver.com/oauth2.0/authorize",
            ResourceKind::Document,
            true,
            true
        ));
        assert!(!should_block_request(
            "https://challenges.cloudflare.com/turnstile/v0/api.js",
            ResourceKind::Script,
            true,
            true
        ));
    }

    #[test]
    fn image_blocking_toggle_only_blocks_images_and_media() {
        assert!(!should_block_request(
            "https://images.novelpia.com/imagebox/cover/abc.jpg",
            ResourceKind::Image,
            true,
            false
        ));
        assert!(should_block_request(
            "https://images.novelpia.com/imagebox/cover/abc.jpg",
            ResourceKind::Image,
            true,
            true
        ));
        assert!(!should_block_request(
            "https://novelpia.com/css/viewer.css",
            ResourceKind::Stylesheet,
            true,
            true
        ));
    }

    #[test]
    fn detects_novelpia_urls() {
        assert!(is_novelpia_url("https://novelpia.com/"));
        assert!(is_novelpia_url("https://m.novelpia.com/viewer/1"));
        assert!(!is_novelpia_url("https://evil-novelpia.com/"));
    }

    #[test]
    fn generates_valid_webkit_content_rules_json() {
        let json = build_webkit_content_rules_json(true, true);
        assert!(json.starts_with('[') && json.ends_with(']'));
        assert!(json.contains("googletagmanager\\\\.com"));
        assert!(json.contains("cueknow\\\\.co\\\\.kr"));
        assert!(json.contains("\"resource-type\":[\"image\",\"media\"]"));
        assert!(json.contains("\"*kauth.kakao.com\""));

        let empty = build_webkit_content_rules_json(false, false);
        assert_eq!(empty, "[]");
    }
}
