use crate::filter::blocked_tracker_hosts;

/// Minimal document-start script to cut compositor CPU/GPU work and lazy-load offscreen images
/// without altering Novelpia's layout or interactive controls.
pub fn build_document_script(disable_animations: bool) -> String {
    let mut script = String::from(
        r#"(function(){
  if (window.__nvOptApplied) return;
  window.__nvOptApplied = true;
"#,
    );

    if disable_animations {
        script.push_str(
            r#"  try {
    var style = document.createElement('style');
    style.id = '__nv_low_cpu_css';
    style.textContent =
      '*,*::before,*::after{animation-duration:0.001ms !important;animation-iteration-count:1 !important;transition-duration:0.001ms !important;scroll-behavior:auto !important;}' +
      '[style*="backdrop-filter"],.backdrop-blur{backdrop-filter:none !important;-webkit-backdrop-filter:none !important;}';
    (document.head || document.documentElement).appendChild(style);
  } catch(e) {}
"#,
        );
    }

    script.push_str(
        r#"  function tuneImages(root) {
    try {
      var imgs = (root || document).querySelectorAll('img');
      for (var i = 0; i < imgs.length; i++) {
        if (!imgs[i].hasAttribute('loading')) imgs[i].setAttribute('loading', 'lazy');
        if (!imgs[i].hasAttribute('decoding')) imgs[i].setAttribute('decoding', 'async');
      }
    } catch(e) {}
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', function() { tuneImages(document); }, { once: true });
  } else {
    tuneImages(document);
  }
})();"#,
    );

    script
}

/// Lightweight fetch/XHR tracker blocker shared by WebKit hosts (Linux/macOS)
/// where per-request native network interceptors are not exposed directly.
#[allow(dead_code)]
pub fn build_tracker_blocker_script() -> String {
    let hosts_js: String = blocked_tracker_hosts()
        .iter()
        .map(|h| format!("\"{h}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"(function(){{
  if (window.__nvNetFilter) return;
  window.__nvNetFilter = true;
  var blocked = [{hosts_js}];
  function isBlocked(u) {{
    if (!u || typeof u !== 'string') return false;
    var low = u.toLowerCase();
    for (var i = 0; i < blocked.length; i++) {{
      if (low.indexOf(blocked[i]) !== -1) return true;
    }}
    return false;
  }}
  var origFetch = window.fetch;
  if (origFetch) {{
    window.fetch = function(input) {{
      var u = typeof input === 'string' ? input : (input && input.url);
      if (isBlocked(u)) return Promise.resolve(new Response('', {{ status: 204 }}));
      return origFetch.apply(this, arguments);
    }};
  }}
  var origOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function(m, u) {{
    if (isBlocked(u)) {{ this.__nvBlocked = true; return; }}
    return origOpen.apply(this, arguments);
  }};
  var origSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.send = function() {{
    if (this.__nvBlocked) return;
    return origSend.apply(this, arguments);
  }};
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_animation_override_when_enabled() {
        let js = build_document_script(true);
        assert!(js.contains("animation-duration:0.001ms"));
        assert!(js.contains("backdrop-filter:none"));
        assert!(js.contains("loading"));
    }

    #[test]
    fn omits_animation_override_when_disabled() {
        let js = build_document_script(false);
        assert!(!js.contains("animation-duration:0.001ms"));
        assert!(js.contains("loading"));
    }
}
