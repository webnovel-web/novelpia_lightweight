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
