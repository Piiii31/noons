// The two pages over other programs, glow.html and card.html. src-tauri/src/overlay.rs says what
// they show, and says it again when nothing has changed.
(function () {
  var last = null;
  var waiting = [];

  /** Looks as the person set Noon to look: see theme.ts. */
  function look() {
    var saved = {};
    try {
      saved = JSON.parse(localStorage.getItem("flowagent.appearance")) || {};
    } catch {
      // Never saved: as the system looks.
    }
    var dark = window.matchMedia("(prefers-color-scheme: dark)").matches;
    if (saved.theme === "dark" || saved.theme === "light") dark = saved.theme === "dark";
    var page = document.documentElement.dataset;
    page.theme = dark ? "dark" : "light";
    page.text = saved.textSize || "normal";
    page.motion = saved.reduceMotion ? "reduced" : "system";
  }

  function news(told) {
    var now = JSON.stringify(told);
    if (now === last) return false;
    last = now;
    look();
    return true;
  }

  /** The light, and the places the cursor goes to in turn, as parts of the page. Null: neither. */
  window.noonGlow = function (path) {
    if (!news(path)) return;
    waiting.forEach(clearTimeout);
    var cursor = document.getElementById("cursor");
    document.documentElement.dataset.on = String(path !== null);
    var hidden = cursor.dataset.on !== "true";
    cursor.dataset.on = String(Boolean(path && path.length));
    function go(at) {
      cursor.style.transform = "translate(" + at[0] * 100 + "vw, " + at[1] * 100 + "vh)";
    }
    waiting = (path || []).map(function (at, turn) {
      // The first time it comes from a little way off.
      if (hidden && turn === 0) go([Math.min(1, at[0] + 0.05), Math.min(1, at[1] + 0.08)]);
      return setTimeout(function () {
        go(at);
        cursor.dataset.press = String(turn % 2);
      }, 60 + turn * 800);
    });
  };

  /** The card for the app that is worked in, and the one for what ended or waits. */
  window.noonCard = function (told) {
    if (!news(told)) return;
    var working = document.getElementById("working");
    var notice = document.getElementById("notice");
    working.hidden = !told.working;
    notice.hidden = !told.notice;
    if (told.working) {
      working.querySelector("b").textContent = "Noon is using " + told.working;
      var stop = working.querySelector("button");
      stop.disabled = false;
      stop.textContent = "Stop";
    }
    if (told.notice) {
      notice.querySelector("b").textContent = told.notice.title;
      notice.querySelector(".said span").textContent = told.notice.text;
    }
  };

  document.addEventListener("click", function (event) {
    var button = event.target.closest("[data-press]");
    if (!button) return;
    if (button.dataset.press === "stop") {
      button.disabled = true;
      button.textContent = "Stopping…";
    }
    window.__TAURI_INTERNALS__.invoke("card_press", { press: button.dataset.press });
  });
})();
