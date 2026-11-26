//! Reader view (`js/readerView.js` + Readability-style extraction).
//!
//! Min loads a separate `min://reader` page that fetches and renders the
//! article. This build extracts in place instead: the injected script scores
//! paragraph containers, drops site chrome and replaces the document with a
//! styled article, so no round-trip or custom scheme is needed. Reloading (or
//! pressing the shortcut again) restores the original page.

use crate::Shell;
use crate::types::{Command, Mode};
use gpui_kit::Context;

impl Shell {
    /// `shift+mod+r` in Min (`toggleReaderView`); a second press reloads the
    /// page to leave reader mode. State is per tab, like Min's reader URL.
    pub(crate) fn toggle_reader(&mut self, cx: &mut Context<Self>) {
        let tab = self.active_tab().id;
        let url = self.active_tab().url.clone();
        if url.is_empty() || url == "about:blank" {
            return;
        }
        self.close_find(cx);
        self.mode = Mode::Tabs;
        self.query.clear();
        if self.reader_tabs.remove(&tab) {
            tracing::debug!("reader: leaving tab {tab}");
            self.reload(cx);
            return;
        }
        tracing::info!("reader: injecting into tab {tab} ({url})");
        self.reader_tabs.insert(tab);
        self.commands.borrow_mut().push(Command::ExecuteScript {
            tab,
            code: SCRIPT.to_string(),
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn script_marks_its_log_lines() {
        let script = super::SCRIPT;
        assert!(script.contains("var LOG = 'min-next-reader'"));
        assert!(script.contains("': ok chars='"));
        assert!(script.contains("querySelectorAll('p,pre,blockquote,li')"));
        assert!(script.contains("data-min-reader"));
    }
}

/// Self-contained extraction: no helper URLs, one `innerHTML` replacement.
pub(crate) const SCRIPT: &str = r#"
(function () {
  'use strict';
  var LOG = 'min-next-reader';
  try {
    var doc = document;
    var body = doc.body;
    console.log(LOG + ': start ' + location.href + ' ready=' + doc.readyState + ' len=' + (body ? body.innerText.length : -1));
    if (!body) { console.log(LOG + ': no body'); return; }
    var css = [
      'html,body{background:#fbfbfa!important;color:#1b1b1b!important;margin:0!important;padding:0!important;}',
      '.min-reader{max-width:700px;margin:0 auto;padding:56px 24px 96px;font:19px/1.65 Georgia,"Iowan Old Style","Times New Roman",serif;color:#1b1b1b;}',
      '.min-reader h1{font-size:34px;line-height:1.2;font-weight:600;margin:0 0 24px;}',
      '.min-reader-content p{margin:0 0 1.1em;}',
      '.min-reader-content a{color:#0b62c4;}',
      '.min-reader-content img,.min-reader-content video{max-width:100%;height:auto;display:block;margin:1.5em auto;}',
      '.min-reader-content h2,.min-reader-content h3{font-weight:600;margin:1.6em 0 .6em;}',
      '.min-reader-content pre{overflow:auto;background:#f2f2ef;padding:12px 14px;border-radius:6px;font:14px/1.5 ui-monospace,monospace;}',
      '.min-reader-content code{font-family:ui-monospace,monospace;font-size:.9em;}',
      '.min-reader-content blockquote{margin:1.2em 0;padding-left:16px;border-left:3px solid #e3e3df;color:#555;}',
      '.min-reader-content li{margin:0 0 .4em;}',
      '.min-reader-content table{width:100%;border-collapse:collapse;}',
      '.min-reader-content td,.min-reader-content th{border:1px solid #e3e3df;padding:6px 8px;}'
    ].join('\n');

    var clone = body.cloneNode(true);
    var drop = 'script,style,noscript,iframe,svg,canvas,form,input,button,select,textarea,nav,header,footer,aside,[role="navigation"],[role="banner"],[role="complementary"],[aria-hidden="true"]';
    Array.prototype.forEach.call(clone.querySelectorAll(drop), function (el) { el.remove(); });

    var paragraphs = Array.prototype.slice.call(clone.querySelectorAll('p,pre,blockquote,li'));
    var scores = new Map();
    var total = 0;
    paragraphs.forEach(function (p) {
      var len = (p.textContent || '').trim().length;
      if (len < 25) { return; }
      total += len;
      var node = p.parentElement;
      for (var depth = 0; node && depth < 4; depth++, node = node.parentElement) {
        scores.set(node, (scores.get(node) || 0) + len);
      }
    });
    var best = null;
    var bestScore = 0;
    scores.forEach(function (score, node) {
      if (score > bestScore) { best = node; bestScore = score; }
    });
    if (total < 400 || !best) {
      console.log(LOG + ': not readable chars=' + total);
      return;
    }

    var heading = doc.querySelector('h1');
    var title = (heading && heading.textContent.trim()) || doc.title || location.hostname;
    var content = best.innerHTML;

    Array.prototype.forEach.call(doc.head.querySelectorAll('style,link[rel="stylesheet"]'), function (el) {
      el.remove();
    });
    body.removeAttribute('style');
    body.className = '';
    while (body.firstChild) { body.removeChild(body.firstChild); }

    var style = doc.createElement('style');
    style.setAttribute('data-min-reader', '1');
    style.textContent = css;
    doc.head.appendChild(style);

    var wrap = doc.createElement('div');
    wrap.className = 'min-reader';
    var h1 = doc.createElement('h1');
    h1.textContent = title;
    wrap.appendChild(h1);
    var article = doc.createElement('div');
    article.className = 'min-reader-content';
    article.innerHTML = content;
    wrap.appendChild(article);
    body.appendChild(wrap);
    doc.documentElement.style.background = '#fbfbfa';
    window.scrollTo(0, 0);
    console.log(LOG + ': ok chars=' + total + ' title=' + JSON.stringify(title));
  } catch (error) {
    console.log(LOG + ': error ' + error);
  }
})();
"#;
