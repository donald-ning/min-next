//! Optional in-page input diagnostics, enabled with `MIN_NEXT_LOG_INPUT=1`.
//!
//! The script logs composition (IME), text input, wheel and scroll events to
//! the page console; CEF's display handler forwards those lines to the app log.
//! It never reads field values or sends anything over the network.

pub(crate) const SCRIPT: &str = r#"
(() => {
  if (window.__minNextInput) return;
  window.__minNextInput = true;
  const log = (...args) => console.log('min-next input:', ...args);
  document.addEventListener('compositionstart', () => log('compositionstart'), true);
  document.addEventListener('compositionupdate', (e) => log('compositionupdate', JSON.stringify(e.data || '')), true);
  document.addEventListener('compositionend', (e) => log('compositionend', JSON.stringify(e.data || '')), true);
  document.addEventListener('beforeinput', (e) => log('beforeinput', e.inputType, JSON.stringify(e.data || '')), true);
  document.addEventListener('focusin', (e) => log('focusin', e.target && e.target.tagName), true);
  let wheelAt = 0;
  window.addEventListener('wheel', (e) => {
    const now = Date.now();
    if (now - wheelAt < 250) return;
    wheelAt = now;
    log('wheel', Math.round(e.deltaX), Math.round(e.deltaY));
  }, { passive: true, capture: true });
  let scrollAt = 0;
  window.addEventListener('scroll', () => {
    const now = Date.now();
    if (now - scrollAt < 250) return;
    scrollAt = now;
    log('scroll', Math.round(window.scrollY));
  }, { passive: true, capture: true });
})();
"#;
