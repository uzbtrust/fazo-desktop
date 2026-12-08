// Injected by the Fazo desktop shell at document start into the main window only.
// Rust replaces __FAZO_CONFIG__ with a JSON object before injection.
(function () {
  "use strict";
  var CONFIG = __FAZO_CONFIG__;
  var w = window;

  // Main frame only (WebView2 also runs document-created scripts in subframes).
  try {
    if (w.self !== w.top) return;
  } catch (e) {
    return;
  }

  var loc = w.location;
  var origin = loc.protocol + "//" + loc.host;

  // The bundled splash page gets only the address it should open.
  if (CONFIG.local.indexOf(origin) !== -1) {
    Object.defineProperty(w, "__FAZO_SPLASH__", { value: Object.freeze({ target: CONFIG.target }) });
    return;
  }

  // The bridge exists only on the Fazo origin (plus the debug-only dev origin).
  if ((loc.protocol !== "https:" && loc.protocol !== "http:") || CONFIG.origins.indexOf(origin) === -1) return;
  if (Object.prototype.hasOwnProperty.call(w, "fazoDesktop")) return;

  var STORE_KEY = "fazoDesktop:state";
  var state = { fullscreen: !!CONFIG.fullscreen };

  // Best-effort value from the last known state of this window (survives reloads, not restarts).
  try {
    var cached = JSON.parse(w.sessionStorage.getItem(STORE_KEY) || "null");
    if (cached && typeof cached.fullscreen === "boolean") state.fullscreen = cached.fullscreen;
  } catch (e) {}

  function remember() {
    try {
      w.sessionStorage.setItem(STORE_KEY, JSON.stringify(state));
    } catch (e) {}
  }

  function call(cmd, args) {
    try {
      var internals = w.__TAURI_INTERNALS__;
      if (!internals || typeof internals.invoke !== "function") return Promise.resolve(undefined);
      return Promise.resolve(internals.invoke(cmd, args || {})).then(
        function (value) {
          return value;
        },
        function () {
          return undefined;
        },
      );
    } catch (e) {
      return Promise.resolve(undefined);
    }
  }

  function fire() {
    try {
      w.dispatchEvent(new Event("fazo-desktop"));
    } catch (e) {}
  }

  var ready = false;
  var confirmed = false;

  function apply(next, announce) {
    if (!next || typeof next.fullscreen !== "boolean") return;
    var changed = next.fullscreen !== state.fullscreen;
    state.fullscreen = next.fullscreen;
    remember();
    if (changed && announce && ready) fire();
  }

  function maybeReady() {
    if (ready || !confirmed || document.readyState === "loading") return;
    ready = true;
    fire();
  }

  var bridge = {
    badge: function (count) {
      if (typeof count !== "number" || !isFinite(count) || count < 0) return;
      call("badge", { count: Math.min(Math.floor(count), 1000000) });
    },
    notify: function (title, body) {
      if (typeof title !== "string") return;
      if (body !== undefined && body !== null && typeof body !== "string") return;
      call("notify", { title: title.slice(0, 256), body: (body || "").slice(0, 2048) });
    },
    theme: function (mode) {
      if (mode !== "light" && mode !== "dark") return;
      call("theme", { mode: mode });
    },
    autostart: function () {
      return call("autostart").then(function (on) {
        return on === true;
      });
    },
    setAutostart: function (on) {
      if (typeof on !== "boolean") return bridge.autostart();
      return call("set_autostart", { on: on }).then(function (value) {
        return value === true;
      });
    },
    checkUpdate: function () {
      return call("check_update").then(function (result) {
        if (result && result.available === true && typeof result.version === "string") {
          return { available: true, version: result.version };
        }
        return { available: false };
      });
    },
  };

  Object.defineProperty(bridge, "version", { value: CONFIG.version, enumerable: true });
  Object.defineProperty(bridge, "platform", { value: CONFIG.platform, enumerable: true });
  Object.defineProperty(bridge, "fullscreen", {
    enumerable: true,
    get: function () {
      return state.fullscreen;
    },
  });
  Object.freeze(bridge);
  Object.defineProperty(w, "fazoDesktop", { value: bridge, enumerable: true });

  // The shell pushes state changes here (window.eval from Rust).
  Object.defineProperty(w, "__fazoDesktopSync", {
    value: function (next) {
      apply(next, true);
    },
  });

  remember();
  call("desktop_state").then(function (current) {
    apply(current, true);
    confirmed = true;
    maybeReady();
  });
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", maybeReady, { once: true });
  }
})();
