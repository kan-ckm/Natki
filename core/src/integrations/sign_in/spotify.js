// adapted from realidkroo/Mochy-Music CaptureWebView.kt: intercepts headers, tokens, inline scripts, and Pathfinder hashes
(function() {
  // leave accounts.spotify.com and challenge.spotify.com completely untouched so anti-bot checks and sign-in work natively
  if (location.hostname !== 'open.spotify.com') return;
  if (window.__natkiHooked) return;
  window.__natkiHooked = true;
  var wanted = { 'authorization': 1, 'client-token': 1, 'app-platform': 1, 'spotify-app-version': 1 };
  var seen = {};
  var seenCount = 0;

  function send(payload) {
    try {
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify(payload));
      }
    } catch (e) {}
  }

  function reportHeader(name, value, url) {
    try {
      name = String(name || '').toLowerCase();
      if (!wanted[name] || !value) return;
      var k = name + '|' + value;
      if (seen[k]) return;
      if (seenCount > 400) { seen = {}; seenCount = 0; }
      seen[k] = 1; seenCount++;
      send({ kind: 'header', name: name, value: String(value), url: String(url || location.href) });
    } catch (e) {}
  }

  function reportTokenResponse(url, text) {
    try {
      url = String(url || '');
      if (!text || text.charAt(0) !== '{') return;
      if (url.indexOf('/api/token') >= 0 || url.indexOf('/get_access_token') >= 0) {
        var parsed = JSON.parse(text);
        if (parsed && (parsed.accessToken || parsed.clientId)) {
          send({
            kind: 'token',
            token: parsed.accessToken || null,
            anonymous: typeof parsed.isAnonymous === 'boolean' ? parsed.isAnonymous : null,
            clientId: parsed.clientId || null
          });
        }
      } else if (url.indexOf('/clienttoken') >= 0) {
        var ct = JSON.parse(text);
        var granted = ct && ct.granted_token && ct.granted_token.token;
        if (granted) send({ kind: 'header', name: 'client-token', value: String(granted), url: url });
      }
    } catch (e) {}
  }

  function reportQuery(url, body) {
    try {
      url = String(url || '');
      if (url.indexOf('/pathfinder/') < 0) return;
      var addr = new URL(url, location.href);
      var name, hash, post;
      if (typeof body === 'string' && body.charAt(0) === '{') {
        var parsed = JSON.parse(body);
        name = parsed.operationName;
        hash = parsed.extensions && parsed.extensions.persistedQuery && parsed.extensions.persistedQuery.sha256Hash;
        post = true;
      } else {
        name = addr.searchParams.get('operationName');
        var ext = JSON.parse(addr.searchParams.get('extensions') || '{}');
        hash = ext.persistedQuery && ext.persistedQuery.sha256Hash;
        post = false;
      }
      if (!name || !hash) return;
      addr.search = '';
      var k = 'q|' + name + '|' + hash;
      if (seen[k]) return;
      seen[k] = 1; seenCount++;
      send({ kind: 'query', name: name, hash: hash, url: addr.toString(), post: post });
    } catch (e) {}
  }

  function scanHeaders(headers, url) {
    try {
      if (!headers) return;
      if (typeof Headers !== 'undefined' && headers instanceof Headers) {
        headers.forEach(function(v, k) { reportHeader(k, v, url); });
      } else if (Array.isArray(headers)) {
        headers.forEach(function(pair) { reportHeader(pair[0], pair[1], url); });
      } else if (typeof headers === 'object') {
        Object.keys(headers).forEach(function(k) { reportHeader(k, headers[k], url); });
      }
    } catch (e) {}
  }

  function scanInlineScripts() {
    try {
      var sessionEl = document.getElementById('session');
      if (sessionEl && sessionEl.textContent) {
        var s = JSON.parse(sessionEl.textContent);
        if (s && (s.accessToken || s.clientId)) {
          send({
            kind: 'token',
            token: s.accessToken || null,
            anonymous: typeof s.isAnonymous === 'boolean' ? s.isAnonymous : null,
            clientId: s.clientId || null
          });
        }
      }
    } catch (e) {}
    try {
      var cfgEl = document.getElementById('appServerConfig');
      if (cfgEl && cfgEl.textContent) {
        var decoded = atob(cfgEl.textContent.trim());
        var cfg = JSON.parse(decoded);
        if (cfg && cfg.clientVersion) {
          send({ kind: 'version', value: String(cfg.clientVersion) });
        }
      }
    } catch (e) {}
    try {
      if (location.href.indexOf('open.spotify.com') >= 0) {
        send({ kind: 'page', url: location.href });
      }
    } catch (e) {}
    scanBundles();
  }

  // scans spotify's web player js chunks for library, liked songs, playlist and profile persisted query hashes
  function scanBundles() {
    try {
      if (window.__natkiQueriesDone || window.__natkiScanning) return;
      var scanned = window.__natkiScanned = window.__natkiScanned || {};
      var known = window.__natkiFoundQueries = window.__natkiFoundQueries || {};
      var sources = [];
      [].forEach.call(document.scripts, function(s) { if (s.src) sources.push(s.src); });
      (performance.getEntriesByType('resource') || []).forEach(function(e) { sources.push(e.name); });
      sources = sources.filter(function(src, i) {
        return /spotifycdn\.com\/.*\.js(?:[?#]|$)/.test(src) && !scanned[src] && sources.indexOf(src) === i;
      });
      if (!sources.length) return;
      window.__natkiScanning = true;
      var names = 'libraryV\\d+|fetchLibraryTracks|fetchPlaylistContents|fetchPlaylist|fetchPlaylistWithGatedEntityRelations|profileAttributes';
      var tuple = new RegExp('["\'](' + names + ')["\']\\s*,\\s*["\']query["\']\\s*,\\s*["\']([0-9a-f]{64})["\']', 'g');
      var obj = new RegExp('(?:operationName|name)\\s*:\\s*["\'](' + names + ')["\'][^}]{0,220}?(?:sha256Hash|hash)\\s*:\\s*["\']([0-9a-f]{64})["\']', 'g');
      Promise.all(sources.slice(0, 24).map(function(src) {
        scanned[src] = true;
        return fetch(src).then(function(r) { return r.text(); }).then(function(text) {
          var m;
          while ((m = tuple.exec(text))) {
            known[m[1]] = m[2];
            send({ kind: 'query', name: m[1], hash: m[2], url: 'https://api-partner.spotify.com/pathfinder/v2/query', post: true });
          }
          while ((m = obj.exec(text))) {
            if (!known[m[1]]) {
              known[m[1]] = m[2];
              send({ kind: 'query', name: m[1], hash: m[2], url: 'https://api-partner.spotify.com/pathfinder/v2/query', post: true });
            }
          }
        }).catch(function() {});
      })).then(function() {
        var hasLib = Object.keys(known).some(function(k) { return /^libraryV\d+$/.test(k); });
        var hasLiked = !!known.fetchLibraryTracks;
        var hasPl = !!(known.fetchPlaylistContents || known.fetchPlaylist || known.fetchPlaylistWithGatedEntityRelations);
        if (hasLib && hasLiked && hasPl) window.__natkiQueriesDone = true;
        window.__natkiScanning = false;
      });
    } catch (e) {
      window.__natkiScanning = false;
    }
  }

  function isInteresting(url) {
    url = String(url || '');
    return url.indexOf('/api/token') >= 0 || url.indexOf('/get_access_token') >= 0 || url.indexOf('/clienttoken') >= 0;
  }

  try {
    var origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function(input, init) {
        var url = '';
        try {
          // a request, or an address that isn't a string
          url = (typeof input === 'string') ? input : (input && (input.url || input.href)) || '';
          if (input && typeof input === 'object' && input.headers) scanHeaders(input.headers, url);
          if (init && init.headers) scanHeaders(init.headers, url);
          if (init && typeof init.body === 'string') {
            reportQuery(url, init.body);
          } else if (url.indexOf('/pathfinder/') >= 0 && input && typeof input === 'object' && typeof input.clone === 'function') {
            input.clone().text().then(function(t) { reportQuery(url, t); }).catch(function() { reportQuery(url, null); });
          } else {
            reportQuery(url, init && init.body);
          }
        } catch (e) {}
        var p = origFetch.apply(this, arguments);
        if (isInteresting(url)) {
          try {
            p.then(function(res) {
              if (res && typeof res.clone === 'function') {
                res.clone().text().then(function(t) { reportTokenResponse(url, t); }).catch(function() {});
              }
            }).catch(function() {});
          } catch (e) {}
        }
        return p;
      };
    }
  } catch (e) {}

  try {
    var origOpen = XMLHttpRequest.prototype.open;
    var origSet = XMLHttpRequest.prototype.setRequestHeader;
    var origSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function(m, u) {
      try { this.__natkiUrl = u; } catch (e) {}
      return origOpen.apply(this, arguments);
    };
    XMLHttpRequest.prototype.setRequestHeader = function(n, v) {
      reportHeader(n, v, this.__natkiUrl);
      return origSet.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function(body) {
      var xhr = this;
      reportQuery(xhr.__natkiUrl, body);
      if (isInteresting(xhr.__natkiUrl)) {
        try {
          xhr.addEventListener('load', function() {
            try { reportTokenResponse(xhr.__natkiUrl, xhr.responseText); } catch (e) {}
          });
        } catch (e) {}
      }
      return origSend.apply(this, arguments);
    };
  } catch (e) {}

  // prevent Widevine DRM prompts from breaking open.spotify.com inside WebKitGTK
  try {
    var origAccess = navigator.requestMediaKeySystemAccess;
    if (origAccess) {
      navigator.requestMediaKeySystemAccess = function(ks, cfgs) {
        return origAccess.apply(navigator, arguments).catch(function(err) {
          if (!cfgs || !cfgs.length) throw err;
          return {
            keySystem: ks,
            getConfiguration: function() { return cfgs[0]; },
            createMediaKeys: function() { return Promise.reject(err); }
          };
        });
      };
    }
  } catch (e) {}

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', scanInlineScripts);
  } else {
    scanInlineScripts();
  }
  window.addEventListener('load', scanInlineScripts);
  setInterval(scanInlineScripts, 1200);
})();
