// The phone remote's page script. Served by `pstr_core::remote`, from the
// same origin and path as the page: every request here is relative to it.
"use strict";

const $ = (id) => document.getElementById(id);
const UNREACHABLE = "The TV cannot be reached.";
const TURNED_OFF = "This remote was turned off on the TV. Scan the code again.";
// How long a finger rests on a button before it repeats, or means "menu".
const HOLD_MS = 450;
const REPEAT_MS = 110;
let dragging = false;
let polling = 0;

function send(command) {
  if (navigator.vibrate) navigator.vibrate(10);
  return fetch("command", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(command),
  }).then((response) => {
    status(response.ok ? "" : response.status === 404 ? TURNED_OFF : response.status === 429 ? "" : "The TV did not take that.");
    // What it changed shows without waiting for the next poll.
    schedule(300);
  }).catch(() => status(UNREACHABLE));
}

function status(text) {
  $("status").textContent = text;
}

function clock(seconds) {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const s = Math.floor(seconds % 60).toString().padStart(2, "0");
  const m = Math.floor(seconds / 60) % 60;
  const h = Math.floor(seconds / 3600);
  return h > 0 ? `${h}:${m.toString().padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** Whether `value` is new for `element`, which then remembers it. */
function changed(element, value) {
  const signature = JSON.stringify(value);
  if (element.dataset.signature === signature) return false;
  element.dataset.signature = signature;
  return true;
}

function fill(select, tracks, none) {
  if (!changed(select, tracks)) return;
  select.replaceChildren();
  if (none) select.append(new Option("Off", "0", false, !tracks.some((t) => t.selected)));
  for (const track of tracks) select.append(new Option(track.label, String(track.id), false, track.selected));
  select.disabled = tracks.length === 0;
}

function cards(list, items, choose) {
  if (!changed(list, items)) return;
  list.replaceChildren(...items.map((card) => {
    const button = document.createElement("button");
    button.type = "button";
    const name = document.createElement("span");
    name.textContent = card.name;
    const about = document.createElement("span");
    about.className = "about";
    about.textContent = card.line;
    button.append(name, about);
    if (card.progress != null) {
      const bar = document.createElement("progress");
      bar.max = 1;
      bar.value = card.progress;
      button.append(bar);
    }
    button.addEventListener("click", () => choose(card));
    const item = document.createElement("li");
    item.append(button);
    return item;
  }));
}

function drawField(field) {
  $("type").hidden = !field;
  if (!changed($("type"), field) || !field) return;
  $("field").textContent = field.label;
  $("text").value = "";
  $("typing").hidden = field.secret;
  $("secret").hidden = !field.secret;
}

function draw(state) {
  const playing = state.title != null;
  $("title").textContent = state.title ?? "Nothing playing";
  $("subtitle").textContent = state.subtitle ?? "";
  $("player").hidden = !playing;
  $("volume").hidden = !state.volume;
  drawField(state.field);
  $("continue").hidden = playing || state.shelf.length === 0;
  cards($("shelf"), state.shelf, (card) => send(
    card.episode == null ? { do: "open", title: card.title } : { do: "play", title: card.title, episode: card.episode },
  ));
  const found = state.found;
  $("found").hidden = !found || found.cards.length === 0;
  $("nothing").hidden = !found || found.cards.length > 0;
  if (found) {
    $("nothing").textContent = `No title found for "${found.query}".`;
    cards($("found"), found.cards, (card) => send({ do: "open", title: card.title }));
  }
  if (!playing) return;
  const length = state.duration ?? 0;
  $("length").textContent = clock(length);
  $("seek").max = String(Math.max(1, Math.floor(length)));
  if (!dragging) {
    $("seek").value = String(Math.floor(state.position));
    $("at").textContent = clock(state.position);
  }
  $("play-icon").setAttribute("href", state.paused ? "#i-play" : "#i-pause");
  $("next").disabled = !state.has_next;
  $("previous").disabled = !state.has_previous;
  $("skip").hidden = state.skip == null;
  $("skip").textContent = state.skip ?? "";
  fill($("audio"), state.audio, false);
  fill($("subtitles"), state.subtitles, true);
}

async function poll() {
  let wait = 1000;
  if (!document.hidden) {
    try {
      const response = await fetch("state", { cache: "no-store" });
      if (response.ok) {
        draw(await response.json());
        if ($("status").textContent === UNREACHABLE) status("");
      } else if (response.status === 404) {
        status(TURNED_OFF);
        wait = 5000;
      }
    } catch {
      status(UNREACHABLE);
      wait = 3000;
    }
  }
  schedule(wait);
}

function schedule(wait) {
  clearTimeout(polling);
  polling = setTimeout(poll, wait);
}

/**
 * Press `button` with a finger, a keyboard or a screen reader. `tap` is what
 * it does. Held, it does `hold` once, or `tap` again and again if `repeat`:
 * each waits for the TV to take the one before, so none queue up behind a
 * finger that is long gone.
 */
function press(button, tap, { hold = null, repeat = false } = {}) {
  let down = 0;
  const release = () => {
    down = 0;
    button.classList.remove("held");
  };
  button.addEventListener("contextmenu", (event) => event.preventDefault());
  button.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    button.setPointerCapture(event.pointerId);
    const mine = down = Math.random() + 1;
    button.classList.add("held");
    if (repeat) tap();
    setTimeout(async () => {
      if (down !== mine) return;
      if (hold) {
        release();
        hold();
      }
      while (repeat && down === mine) {
        await tap();
        await new Promise((done) => setTimeout(done, REPEAT_MS));
      }
    }, HOLD_MS);
  });
  button.addEventListener("pointerup", () => {
    if (down && !repeat) tap();
    release();
  });
  button.addEventListener("pointercancel", release);
  // No pointer behind it: Enter, or a screen reader.
  button.addEventListener("click", (event) => {
    if (event.detail === 0) tap();
  });
}

document.addEventListener("DOMContentLoaded", () => {
  const key = (name) => () => send({ do: "key", key: name });
  for (const button of document.querySelectorAll("[data-key]")) press(button, key(button.dataset.key), { repeat: true });
  // Holding OK opens the menu, as on the TV's own remote.
  press($("ok"), key("ok"), { hold: key("menu") });
  for (const name of ["back", "home", "menu"]) $(name).addEventListener("click", key(name));
  for (const button of document.querySelectorAll("[data-volume]")) {
    press(button, () => send({ do: "volume", change: button.dataset.volume }), { repeat: true });
  }
  $("mute").addEventListener("click", () => send({ do: "volume", change: "mute" }));
  for (const button of document.querySelectorAll("[data-seek]")) {
    press(button, () => send({ do: "seek-by", seconds: Number(button.dataset.seek) }), { repeat: true });
  }
  $("play").addEventListener("click", () => send({ do: "play-pause" }));
  $("next").addEventListener("click", () => send({ do: "next-episode" }));
  $("previous").addEventListener("click", () => send({ do: "previous-episode" }));
  $("skip").addEventListener("click", () => send({ do: "skip" }));
  const seek = $("seek");
  seek.addEventListener("input", () => {
    dragging = true;
    $("at").textContent = clock(Number(seek.value));
  });
  seek.addEventListener("change", () => {
    dragging = false;
    send({ do: "seek-to", seconds: Number(seek.value) });
  });
  $("audio").addEventListener("change", (event) => send({ do: "audio", id: Number(event.target.value) }));
  $("subtitles").addEventListener("change", (event) => send({ do: "subtitle", id: Number(event.target.value) }));
  $("search").addEventListener("submit", (event) => {
    event.preventDefault();
    const text = event.target.q.value.trim();
    if (text) send({ do: "search", text });
    event.target.q.blur();
  });
  let typed = 0;
  const type = () => send({ do: "type", field: $("field").textContent, text: $("text").value });
  $("text").addEventListener("input", () => {
    clearTimeout(typed);
    typed = setTimeout(type, 250);
  });
  $("typing").addEventListener("submit", (event) => {
    event.preventDefault();
    clearTimeout(typed);
    type();
    $("text").blur();
  });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) schedule(0);
  });
  poll();
});
