const byId = id => document.getElementById(id);
const modal = byId("modal");
const board = byId("board");
const keyboard = byId("keyboard");
const headers = { "X-Quackword": "1" };
const panels = { stats: "Statistics", settings: "Settings", help: "How to play" };
const dateFormat = new Intl.DateTimeFormat("en", {
  timeZone: "UTC", month: "short", day: "numeric", year: "numeric"
});

let game, previous, animation, wake, midnight, toastTimeout, announced;
const tiles = [], keys = [], bars = [];

function element(tag, parent, className) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  parent.append(node);
  return node;
}

function buildBoard() {
  for (let r = 0; r < 6; r++) {
    const row = element("div", board);
    row.setAttribute("role", "row");
    for (let col = 0; col < 5; col++) {
      const tile = element("div", row, "tile");
      tile.setAttribute("role", "gridcell");
      tiles.push(tile);
    }
    const bar = element("li", byId("distribution"));
    bar.textContent = String(r + 1);
    bars.push(element("span", bar, "bar"));
  }
}

function buildKeyboard(faces) {
  let row;
  for (const [index, face] of faces.entries()) {
    if (index === 0 || index === 10 || index === 19) {
      row = element("div", keyboard, "keyrow");
    }
    const key = element("button", row, "key");
    if (face.text === "↵") {
      key.dataset.key = "Enter";
      key.textContent = "Enter";
      key.classList.add("special");
    } else if (face.text === "⌫") {
      key.dataset.key = "Backspace";
      key.append(byId("delete").content.cloneNode(true));
      key.classList.add("special");
    } else {
      key.dataset.key = face.text;
      key.textContent = face.text;
    }
    keys.push(key);
  }
}

function cssColor(rgb) {
  return "#" + rgb.toString(16).padStart(6, "0");
}

function updateFace(node, face, prev, tile) {
  if (prev?.scale !== face.scale) node.style.transform =
    face.scale === 100 ? "" : "scaleY(" + Math.max(.035, face.scale / 100) + ")";
  if (prev?.bg !== face.bg) node.style.backgroundColor = cssColor(face.bg);
  if (prev?.fg !== face.fg) node.style.color = cssColor(face.fg);
  if (prev?.active !== face.active) node.classList.toggle("active", face.active);
  if (prev?.text === face.text && prev.mark === face.mark) return;

  if (face.mark) node.dataset.mark = face.mark;
  else delete node.dataset.mark;
  if (tile) {
    node.textContent = face.text.trim();
    node.classList.toggle("typed", !!node.textContent && !face.mark);
  }
  const label = tile ? face.text.trim() || "Empty" : node.dataset.key;
  node.setAttribute("aria-label", face.mark ? label + ", " + face.mark : label);
}

function showStats(frame) {
  const stats = frame.stats;
  byId("played").textContent = stats.played;
  byId("wins").textContent = frame.win_percent;
  byId("streak").textContent = stats.streak;
  byId("best").textContent = stats.best;
  const max = Math.max(1, ...stats.distribution);
  bars.forEach((bar, i) => {
    const count = stats.distribution[i];
    bar.style.width = count / max * 100 + "%";
    bar.textContent = count;
    bar.classList.toggle("today", frame.outcome === "won" && frame.completed === i + 1);
  });
}

function updatePanel(frame) {
  if (frame.panel === "game") {
    if (modal.open) modal.close();
    return;
  }
  byId("modal-title").textContent = panels[frame.panel];
  for (const id of Object.keys(panels)) byId(id).hidden = id !== frame.panel;
  if (frame.panel === "stats") showStats(frame);
  if (!modal.open) modal.showModal();
}

function scheduleRollover(day) {
  const remaining = Date.parse(day + "T00:00:00Z") + 86400000 - Date.now();
  clearTimeout(midnight);
  midnight = setTimeout(() => location.reload(), Math.max(60000, remaining + 1000));
}

function render() {
  cancelAnimationFrame(animation);
  clearTimeout(wake);
  const frame = JSON.parse(game.frame(performance.now()));
  if (!keys.length) buildKeyboard(frame.keys);
  if (previous?.date !== frame.date) {
    byId("feedback").textContent = "";
    byId("number").textContent = (frame.offline ? "Offline #" : "Daily #") + frame.number;
    byId("number").classList.toggle("offline", frame.offline);
    byId("day").dateTime = frame.date;
    byId("day").textContent = dateFormat.format(new Date(frame.date + "T00:00:00Z"));
    scheduleRollover(frame.date);
  }
  if (previous?.contrast !== frame.contrast || previous?.reduced !== frame.reduced) {
    byId("contrast").setAttribute("aria-checked", frame.contrast);
    byId("motion").setAttribute("aria-checked", frame.reduced);
    document.body.classList.toggle("contrast", frame.contrast);
    document.body.classList.toggle("reduced", frame.reduced);
    if (previous) {
      try {
        localStorage.setItem("quackword.preferences", JSON.stringify({
          contrast: frame.contrast, reduced: frame.reduced
        }));
      } catch { /* Preferences still work until the next reload. */ }
    }
  }

  if (previous?.shake !== frame.shake) board.style.transform = "translateX(" + frame.shake * 5 + "px)";
  tiles.forEach((node, i) => updateFace(node, frame.tiles[i], previous?.tiles[i], true));
  keys.forEach((node, i) => {
    updateFace(node, frame.keys[i], previous?.keys[i], false);
    if (frame.outcome !== previous?.outcome) node.disabled = frame.outcome !== "playing";
  });
  if (previous?.message !== frame.message || previous?.outcome !== frame.outcome) {
    byId("message").textContent = frame.message;
    byId("message").dataset.state = frame.outcome;
  }
  if (frame.panel !== previous?.panel) updatePanel(frame);
  if (previous?.share !== frame.share) byId("share").hidden = !frame.share;
  const result = frame.date + "/" + frame.completed;
  if (frame.completed && frame.next === null && result !== announced) {
    const line = frame.tiles.slice(5 * (frame.completed - 1), 5 * frame.completed);
    byId("feedback").textContent = "Guess " + frame.completed + ". " +
      line.map(face => face.text + " " + face.mark).join(", ");
    announced = result;
  }
  previous = frame;
  if (frame.next != null) {
    if (frame.next <= 33) animation = requestAnimationFrame(render);
    else wake = setTimeout(render, frame.next);
  }
}

async function press(input) {
  if (!game) return;
  const body = game.press(input, performance.now());
  render();
  if (!body) return;
  try {
    const response = await fetch("/api/guess", {
      method: "POST",
      headers: { ...headers, "Content-Type": "application/json" },
      body, signal: AbortSignal.timeout(12000)
    });
    if (response.status === 401) {
      game.failed("Enable cookies and reload", performance.now());
      byId("retry").hidden = false;
    } else if (response.status === 429) {
      game.failed("Try again in a moment", performance.now());
    } else if (response.ok) {
      game.receive(await response.text(), performance.now());
    } else {
      throw new Error("Cannot submit");
    }
  } catch {
    // The row number makes retries safe after a lost response.
    game.failed("Connection lost. Press Enter to retry.", performance.now());
  }
  render();
}

function toast(message) {
  clearTimeout(toastTimeout);
  byId("toast").textContent = message;
  byId("toast").hidden = false;
  toastTimeout = setTimeout(() => { byId("toast").hidden = true; }, 1900);
}

async function copy(text, success) {
  try {
    await navigator.clipboard.writeText(text);
    toast(success);
  } catch {
    window.prompt("Copy this text", text);
  }
}

document.addEventListener("click", event => {
  const control = event.target.closest("button");
  if (!control) return;
  if (event.detail > 0) control.blur();
  if (control.dataset.key) press(control.dataset.key);
});
document.addEventListener("keydown", event => {
  if (!game || event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
  if (event.key === "Enter" && event.target instanceof HTMLButtonElement) return;
  if (modal.open && event.key === "Escape") return; // handled by dialog's cancel event
  if (!/^[a-zA-Z?/12]$/.test(event.key) &&
      !["Backspace", "Delete", "Enter", "Escape"].includes(event.key)) return;
  event.preventDefault();
  if (!modal.open && /^[a-zA-Z]$/.test(event.key) && event.target instanceof HTMLButtonElement) {
    event.target.blur();
  }
  if (!event.repeat || event.key === "Backspace") press(event.key);
});
modal.addEventListener("cancel", event => {
  event.preventDefault();
  press("Escape");
});
modal.addEventListener("click", event => {
  if (event.target !== modal) return;
  const rect = modal.getBoundingClientRect();
  if (event.clientX < rect.left || event.clientX > rect.right ||
      event.clientY < rect.top || event.clientY > rect.bottom) press("Escape");
});
byId("retry").addEventListener("click", () => location.reload());
byId("share").addEventListener("click", () => copy(previous.share, "Score copied"));
byId("ssh").addEventListener("click", () => copy(byId("command").textContent, "SSH command copied"));

async function start() {
  buildBoard();
  let prefs = {};
  try { prefs = JSON.parse(localStorage.getItem("quackword.preferences")) ?? {}; } catch { /* defaults */ }
  const reduced = prefs.reduced ?? matchMedia("(prefers-reduced-motion: reduce)").matches;
  try {
    const [response, { WebGame }] = await Promise.all([
      fetch("/api/today", { headers, signal: AbortSignal.timeout(15000) }),
      import("/pkg/wordle_web.js").then(async module => {
        await module.default();
        return module;
      })
    ]);
    if (!response.ok) throw new Error("Cannot load game");
    game = new WebGame(await response.text(), !!prefs.contrast, !!reduced);
    const port = Number(response.headers.get("x-ssh-port")) || 2222;
    byId("command").textContent = "ssh -p " + port + " play@" + location.hostname;
    byId("ssh").hidden = false;
    render();
  } catch {
    byId("message").textContent = "Could not load today’s puzzle.";
    byId("retry").hidden = false;
  }
}

start();
