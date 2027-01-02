// hooks only music.apple.com so idmsa.apple.com sign-in and 2FA remain completely untouched
(function() {
  if (location.hostname !== 'music.apple.com') return;
  if (window.__natkiAppleHooked) return;
  window.__natkiAppleHooked = true;
  var seen = {};

  function send(payload) {
    try {
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify(payload));
      }
    } catch (e) {}
  }

  function report(kind, value) {
    try {
      value = String(value || '').trim();
      if (!value) return;
      var k = kind + '|' + value;
      if (seen[k]) return;
      seen[k] = 1;
      send({ kind: kind, value: value });
    } catch (e) {}
  }

  function reportHeader(name, value) {
    try {
      name = String(name || '').toLowerCase();
      value = String(value || '').trim();
      if (!value) return;
      if (name === 'media-user-token' || name === 'music-user-token') {
        if (value.length >= 16) report('user_token', value);
      } else if (name === 'authorization') {
        var m = value.match(/^Bearer\s+(eyJ[A-Za-z0-9._-]+)$/i);
        if (m && m[1].length >= 60) report('dev_token', m[1]);
      }
    } catch (e) {}
  }

  function scanHeaders(headers) {
    try {
      if (!headers) return;
      if (typeof Headers !== 'undefined' && headers instanceof Headers) {
        headers.forEach(function(v, k) { reportHeader(k, v); });
      } else if (Array.isArray(headers)) {
        headers.forEach(function(pair) { reportHeader(pair[0], pair[1]); });
      } else if (typeof headers === 'object') {
        Object.keys(headers).forEach(function(k) { reportHeader(k, headers[k]); });
      }
    } catch (e) {}
  }

  function scanState() {
    try {
      if (window.MusicKit && typeof window.MusicKit.getInstance === 'function') {
        var mk = window.MusicKit.getInstance();
        if (mk) {
          if (mk.musicUserToken && mk.musicUserToken.length >= 16) report('user_token', mk.musicUserToken);
          if (mk.developerToken && mk.developerToken.length >= 60) report('dev_token', mk.developerToken);
          if (mk.storefrontId) report('storefront', mk.storefrontId);
        }
      }
    } catch (e) {}
    try {
      var cookies = String(document.cookie || '').split(';');
      for (var i = 0; i < cookies.length; i++) {
        var c = cookies[i].trim();
        if (c.indexOf('media-user-token=') === 0) {
          var v = decodeURIComponent(c.slice('media-user-token='.length)).trim();
          if (v.length >= 16) report('user_token', v);
        }
      }
    } catch (e) {}
  }

  try {
    var origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function(input, init) {
        try {
          if (input && typeof input === 'object' && input.headers) scanHeaders(input.headers);
          if (init && init.headers) scanHeaders(init.headers);
        } catch (e) {}
        return origFetch.apply(this, arguments);
      };
    }
  } catch (e) {}

  try {
    var origSet = XMLHttpRequest.prototype.setRequestHeader;
    XMLHttpRequest.prototype.setRequestHeader = function(n, v) {
      reportHeader(n, v);
      return origSet.apply(this, arguments);
    };
  } catch (e) {}

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', scanState);
  } else {
    scanState();
  }
  window.addEventListener('load', scanState);
  setInterval(scanState, 800);
})();
