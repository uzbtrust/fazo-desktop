(function () {
  var conf = window.__FAZO_SPLASH__ || {};
  var target = conf.target;
  var retryButton = document.getElementById("retry");
  var timer = null;
  var busy = false;
  var delay = 5000;

  function setState(state) {
    document.body.setAttribute("data-state", state);
  }

  function probe() {
    // Opaque (no-cors) request for a small static file served from the CDN:
    // any HTTP answer means the site is reachable.
    var ctl = typeof AbortController === "function" ? new AbortController() : null;
    var stop = setTimeout(function () {
      if (ctl) ctl.abort();
    }, 10000);
    var url = new URL("/icon.svg", target).href;
    return fetch(url, { mode: "no-cors", cache: "no-store", credentials: "omit", signal: ctl ? ctl.signal : undefined })
      .then(function () {
        return true;
      })
      .catch(function () {
        return false;
      })
      .finally(function () {
        clearTimeout(stop);
      });
  }

  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(attempt, delay);
    delay = Math.min(delay * 2, 60000);
  }

  function attempt() {
    if (!target || busy) return;
    busy = true;
    retryButton.disabled = true;
    clearTimeout(timer);
    probe().then(function (ok) {
      busy = false;
      retryButton.disabled = false;
      if (ok) {
        location.replace(target);
      } else {
        setState("offline");
        schedule();
      }
    });
  }

  retryButton.addEventListener("click", function () {
    delay = 5000;
    attempt();
  });
  window.addEventListener("online", function () {
    delay = 5000;
    attempt();
  });

  if (!target) return;
  if (/^http:\/\//.test(target)) {
    // Debug override pointing at a local http server: no probe needed.
    location.replace(target);
    return;
  }
  attempt();
})();
