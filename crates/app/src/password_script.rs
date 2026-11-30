//! Page script injected for password capture and autofill.

pub(crate) const SCRIPT: &str = r#"
(function () {
  'use strict';
  if (window.__minNextPass) { return; }
  window.__minNextPass = true;
  function send(action, data) {
    var payload = { action: action };
    if (data) {
      for (var key in data) { payload[key] = data[key]; }
    }
    var query = window.minNextPassQuery;
    if (!query) { return; }
    query({
      request: JSON.stringify(payload),
      persistent: false,
      onSuccess: function () {},
      onFailure: function () {}
    });
  }
  function visible(el) {
    return !!el && el.offsetParent !== null && !el.disabled && !el.readOnly;
  }
  function passwordFields() {
    return Array.prototype.slice
      .call(document.querySelectorAll('input[type="password"]'))
      .filter(visible);
  }
  function usernameFor(field) {
    var form = field.form || document;
    var candidates = Array.prototype.slice.call(form.querySelectorAll(
      'input[type="text"],input[type="email"],input[autocomplete="username"],input[name*="user"],input[id*="user"],input[name*="email"]'
    ));
    return candidates.filter(visible)[0] || null;
  }
  window.minNextPassAutofill = function (list) {
    if (!list || !list.length) { return; }
    var field = passwordFields()[0];
    if (!field || field.value) { return; }
    var entry = list[0];
    var user = usernameFor(field);
    if (user && !user.value && entry.username) {
      user.value = entry.username;
      user.dispatchEvent(new Event('input', { bubbles: true }));
    }
    if (entry.password) {
      field.value = entry.password;
      field.dispatchEvent(new Event('input', { bubbles: true }));
      field.dispatchEvent(new Event('change', { bubbles: true }));
      console.log('min-next-pass: autofilled ' + location.host);
    }
  };
  var lastKey = '';
  function promptSave(username, password) {
    if (!password || window.minNextPassNeverSave) { return; }
    var key = username + '\u0000' + password;
    if (key === lastKey) { return; }
    lastKey = key;
    var previous = document.getElementById('minnextpass-bar');
    if (previous) { previous.remove(); }
    var bar = document.createElement('div');
    bar.id = 'minnextpass-bar';
    bar.style.cssText = 'position:fixed;left:50%;bottom:18px;transform:translateX(-50%);z-index:2147483647;background:#fff;color:#1b1b1b;border:1px solid #ddd;border-radius:8px;box-shadow:0 6px 24px rgba(0,0,0,.18);padding:10px 14px;font:13px -apple-system,Helvetica,sans-serif;display:flex;gap:12px;align-items:center;';
    var label = document.createElement('span');
    label.textContent = 'Save password for ' + location.host + '?';
    var save = document.createElement('button');
    save.id = 'minnextpass-save';
    save.textContent = 'Save';
    save.style.cssText = 'border:none;background:#0b62c4;color:#fff;padding:5px 12px;border-radius:5px;cursor:pointer;font:inherit;';
    save.addEventListener('click', function () {
      send('capture', { username: username, password: password });
      bar.remove();
    });
    var neverSite = document.createElement('button');
    neverSite.id = 'minnextpass-never-site';
    neverSite.textContent = 'Never for this site';
    neverSite.style.cssText = 'border:none;background:transparent;color:#666;padding:5px 8px;cursor:pointer;font:inherit;';
    neverSite.addEventListener('click', function () {
      window.minNextPassNeverSave = true;
      send('ignore', {});
      bar.remove();
    });
    var later = document.createElement('button');
    later.id = 'minnextpass-never';
    later.textContent = 'Not now';
    later.style.cssText = 'border:none;background:transparent;color:#666;padding:5px 8px;cursor:pointer;font:inherit;';
    later.addEventListener('click', function () { bar.remove(); });
    bar.appendChild(label);
    bar.appendChild(save);
    bar.appendChild(neverSite);
    bar.appendChild(later);
    document.body.appendChild(bar);
  }
  document.addEventListener('submit', function (event) {
    var form = event.target;
    if (!form || !form.querySelector) { return; }
    var field = form.querySelector('input[type="password"]');
    if (!visible(field)) { return; }
    setTimeout(function () {
      var user = usernameFor(field);
      promptSave(user ? user.value : '', field.value);
    }, 50);
  }, true);
  setTimeout(function () {
    if (passwordFields()[0]) { send('request'); }
  }, 400);
})();
"#;
