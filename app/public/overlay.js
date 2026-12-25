// The two pages over other programs, glow.html and card.html. src-tauri/src/overlay.rs says what
// they show, and says it again when nothing has changed.
(function () {
  var last = null;
  var waiting;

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

  /** The light, and the place the cursor goes to, as a part of the page. Null: neither.
   *  And what is marked for the person, who does it themself. */
  window.noonGlow = function (path, marks) {
    if (!news([path, marks])) return;
    show(marks || []);
    clearTimeout(waiting);
    var cursor = document.getElementById("cursor");
    document.documentElement.dataset.on = String(path !== null);
    var hidden = cursor.dataset.on !== "true";
    cursor.dataset.on = String(Boolean(path && path.length));
    function go(at) {
      cursor.style.transform = "translate(" + at[0] * 100 + "vw, " + at[1] * 100 + "vh)";
    }
    var at = path && path[0];
    if (!at) return;
    // Out of nowhere it comes from a little way off.
    if (hidden) go([Math.min(1, at[0] + 0.05), Math.min(1, at[1] + 0.08)]);
    waiting = setTimeout(function () {
      go(at);
      cursor.dataset.press = cursor.dataset.press === "1" ? "0" : "1";
    }, 16);
  };

  function middle(of) {
    return [(of[0] + of[2]) / 2, (of[1] + of[3]) / 2];
  }

  /** The place in an area, or at its edge, that is nearest to another place. */
  function nearest(of, to) {
    return [0, 1].map(function (way) {
      return Math.max(of[way], Math.min(to[way], of[way + 2]));
    });
  }

  /** Where a label goes: beside what it is about, on the page, and over nothing that is taken. */
  function beside(of, wide, high, from, taken) {
    function at(left, top) {
      left = Math.max(8, Math.min(left, window.innerWidth - 8 - wide));
      top = Math.max(8, Math.min(top, window.innerHeight - 8 - high));
      return [left, top, left + wide, top + high];
    }
    function free(one) {
      return !taken.some(function (other) {
        return one[0] < other[2] && other[0] < one[2] && one[1] < other[3] && other[1] < one[3];
      });
    }
    var center = middle(of);
    for (var gap = from; gap < 400; gap += 20) {
      var found = [
        at(center[0] - wide / 2, of[3] + gap),
        at(center[0] - wide / 2, of[1] - gap - high),
        at(of[2] + gap, center[1] - high / 2),
        at(of[0] - gap - wide, center[1] - high / 2),
      ].find(free);
      if (found) return found;
    }
    return at(of[0] + 12, of[1] + 12);
  }

  function put(part, left, top) {
    part.style.left = left + "px";
    part.style.top = top + "px";
  }

  /** Marks what the person uses: a box or a circle round it, or only an arrow, and a label. */
  function show(marks) {
    var all = document.getElementById("marks");
    var said = JSON.stringify(marks.map(function (one) { return [one.shape, one.step, one.label]; }));
    // Those that only moved do not come in again.
    if (all.dataset.said !== said) {
      all.dataset.said = said;
      all.replaceChildren();
      marks.forEach(function (one) {
        var parts = ["div", "i", "span", "b", "span"].map(function (kind) {
          return document.createElement(kind);
        });
        parts[0].className = one.shape;
        parts[1].className = one.shape === "arrow" ? "line points" : "line";
        parts[2].className = "label";
        parts[3].textContent = one.step === null ? "" : one.step;
        parts[4].textContent = one.label;
        parts[2].append(parts[3], parts[4]);
        all.append(parts[0], parts[1], parts[2]);
      });
    }
    var areas = marks.map(function (one) {
      var wide = window.innerWidth, high = window.innerHeight;
      var of = [one.area[0] * wide, one.area[1] * high, one.area[2] * wide, one.area[3] * high];
      // A circle round a box is larger than it.
      var round = one.shape === "circle" ? 0.2 : 0;
      var x = 4 + (of[2] - of[0]) * round, y = 4 + (of[3] - of[1]) * round;
      return [of[0] - x, of[1] - y, of[2] + x, of[3] + y].map(Math.round);
    });
    var taken = areas.slice();
    marks.forEach(function (one, turn) {
      var of = areas[turn], arrow = one.shape === "arrow";
      var box = all.children[turn * 3], line = all.children[turn * 3 + 1], label = all.children[turn * 3 + 2];
      put(box, of[0], of[1]);
      box.style.width = of[2] - of[0] + "px";
      box.style.height = of[3] - of[1] + "px";
      var at = beside(of, label.offsetWidth, label.offsetHeight, arrow ? 48 : 10, taken);
      taken.push(at);
      put(label, at[0], at[1]);
      // From the label to what it is about, where that is not plain.
      var from = nearest(at, middle(of)), to = nearest(of, from);
      var long = Math.hypot(to[0] - from[0], to[1] - from[1]);
      put(line, from[0], from[1]);
      line.style.width = (arrow || long > 16 ? long : 0) + "px";
      line.style.transform = "rotate(" + Math.atan2(to[1] - from[1], to[0] - from[0]) + "rad)";
    });
  }

  /** The card for the app that is worked in, and the one for what ended or waits. `shows` is there
   *  while Noon shows the person how: whether something is marked, or the next step is on its way. */
  window.noonCard = function (told) {
    if (!news(told)) return;
    var working = document.getElementById("working");
    var notice = document.getElementById("notice");
    working.hidden = !told.working;
    notice.hidden = !told.notice;
    if (told.working) {
      var shows = typeof told.shows === "boolean";
      working.querySelector("b").textContent = (shows ? "Noon shows you " : "Noon is using ") + told.working;
      working.querySelector(".said span").textContent = !shows
        ? "It takes your mouse for a moment at most."
        : told.shows
          ? "You click. Noon only shows where."
          : "One moment…";
      var stop = working.querySelector("button");
      stop.disabled = false;
      stop.textContent = shows ? "Clear" : "Stop";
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
      if (button.textContent === "Stop") button.textContent = "Stopping…";
    }
    window.__TAURI_INTERNALS__.invoke("card_press", { press: button.dataset.press });
  });
})();
