// The phone remote's page script. Served by `pstr_core::remote`, from the
// same origin and path as the page: every request here is relative to it.
"use strict";

const $ = (id) => document.getElementById(id);
let dragging = false;
let lastState = null;

function send(command) {
  if (navigator.vibrate) navigator.vibrate(10);
  return fetch("command", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(command),
  }).then((response) => {
    status(response.ok ? "" : response.status === 404 ? "This remote was turned off on the TV. Scan the code again." : "The TV did not take that.");
  }).catch(() => status("The TV cannot be reached."));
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

function fill(select, tracks, none) {
  const signature = JSON.stringify(tracks) + none;
  if (select.dataset.signature === signature) return;
  select.dataset.signature = signature;
  select.replaceChildren();
  if (none) select.append(new Option("Off", "0", false, !tracks.some((t) => t.selected)));
  for (const track of tracks) select.append(new Option(track.label, String(track.id), false, track.selected));
  select.disabled = tracks.length === 0;
}

function draw(state) {
  lastState = state;
  const playing = state.title != null;
  $("title").textContent = state.title ?? "Nothing playing";
  $("subtitle").textContent = state.subtitle ?? "";
  $("player").hidden = !playing;
  if (!playing) return;
  const length = state.duration ?? 0;
  $("length").textContent = clock(length);
  $("seek").max = String(Math.max(1, Math.floor(length)));
  if (!dragging) {
    $("seek").value = String(Math.floor(state.position));
    $("at").textContent = clock(state.position);
  }
  $("play").textContent = state.paused ? "▶" : "⏸";
  $("next").disabled = !state.has_next;
  fill($("audio"), state.audio, false);
  fill($("subtitles"), state.subtitles, true);
}

async function poll() {
  if (!document.hidden) {
    try {
      const response = await fetch("state", { cache: "no-store" });
      if (response.ok) {
        draw(await response.json());
        if ($("status").textContent === "The TV cannot be reached.") status("");
      } else if (response.status === 404) {
        status("This remote was turned off on the TV. Scan the code again.");
      }
    } catch {
      status("The TV cannot be reached.");
    }
  }
  setTimeout(poll, 1000);
}

document.addEventListener("DOMContentLoaded", () => {
  for (const button of document.querySelectorAll("[data-key]")) {
    button.addEventListener("click", () => send({ do: "key", key: button.dataset.key }));
  }
  for (const button of document.querySelectorAll("[data-seek]")) {
    button.addEventListener("click", () => send({ do: "seek-by", seconds: Number(button.dataset.seek) }));
  }
  $("play").addEventListener("click", () => send({ do: "play-pause" }));
  $("next").addEventListener("click", () => send({ do: "next-episode" }));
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
  });
  poll();
});
