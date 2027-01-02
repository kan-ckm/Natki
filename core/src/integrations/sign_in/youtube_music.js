// runs strictly on music.youtube.com so accounts.google.com sign-in and 2FA remain untouched
(function() {
  if (location.hostname !== 'music.youtube.com') return;
  if (window.__natkiYtmHooked) return;
  window.__natkiYtmHooked = true;
  var sent = {};

  function report(kind, value) {
    try {
      value = String(value || '').trim();
      if (!value) return;
      var k = kind + '|' + value;
      if (sent[k]) return;
      sent[k] = 1;
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify({ kind: kind, value: value }));
      }
    } catch (e) {}
  }

  function scanConfig() {
    try {
      report('page', location.href);
      if (window.ytcfg && typeof window.ytcfg.get === 'function') {
        var idx = window.ytcfg.get('SESSION_INDEX');
        if (idx !== undefined && idx !== null && String(idx) !== '') {
          report('auth_user', String(idx));
        }
        var vd = window.ytcfg.get('VISITOR_DATA');
        if (typeof vd === 'string' && vd.length > 8) {
          report('visitor_data', vd);
        }
        var dsid = window.ytcfg.get('DATASYNC_ID');
        if (typeof dsid === 'string' && dsid.length > 2) {
          report('data_sync_id', dsid);
        }
        var pid = window.ytcfg.get('DELEGATED_SESSION_ID');
        if (typeof pid === 'string' && pid.length > 2) {
          report('page_id', pid);
        }
        var loggedIn = window.ytcfg.get('LOGGED_IN');
        if (loggedIn === true) {
          report('logged_in', '1');
        }
      }
    } catch (e) {}
  }

  try {
    var origSet = XMLHttpRequest.prototype.setRequestHeader;
    XMLHttpRequest.prototype.setRequestHeader = function(n, v) {
      try {
        if (String(n || '').toLowerCase() === 'x-goog-authuser') {
          report('auth_user', String(v || ''));
        }
      } catch (e) {}
      return origSet.apply(this, arguments);
    };
  } catch (e) {}

  try {
    var origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function(input, init) {
        try {
          var headers = (init && init.headers) || (input && input.headers);
          if (headers) {
            if (typeof Headers !== 'undefined' && headers instanceof Headers) {
              var au = headers.get('x-goog-authuser');
              if (au) report('auth_user', au);
            } else if (typeof headers === 'object') {
              Object.keys(headers).forEach(function(k) {
                if (k.toLowerCase() === 'x-goog-authuser') report('auth_user', headers[k]);
              });
            }
          }
        } catch (e) {}
        return origFetch.apply(this, arguments);
      };
    }
  } catch (e) {}

  scanConfig();
  document.addEventListener('DOMContentLoaded', scanConfig);
  window.addEventListener('load', scanConfig);
  setInterval(scanConfig, 800);
})();
