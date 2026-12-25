"use strict";

const at = location.pathname.replace(/\/$/, "");
const $ = (id) => document.getElementById(id);
const most = 10 * 1024 * 1024;
let files = [];
let stream;
let until = 0;
let low = true;

const post = (path, body) => fetch(at + path, { method: "POST", body, headers: { "content-type": "text/plain" } });

function end(why) {
  stream?.close();
  $("form").hidden = true;
  $("state").textContent = "";
  $("trouble").textContent = why;
}

function part(item) {
  const box = document.createElement("div");
  box.dataset.id = item.id;
  box.innerHTML = item.html;
  return box;
}

function place(item) {
  const old = $("items").querySelector(`[data-id="${item.id}"]`);
  const box = part(item);
  if (!old) {
    $("items").append(box);
    return;
  }
  const open = [...old.querySelectorAll("details")].map((d) => d.open);
  box.querySelectorAll("details").forEach((d, i) => {
    d.open = open[i] ?? false;
  });
  old.replaceWith(box);
}

function waiting(sent) {
  $("sent").replaceChildren(
    ...sent.map((one) => {
      const box = document.createElement("div");
      box.className = "me waits";
      const text = document.createElement("div");
      const note = document.createElement("small");
      text.textContent = one.text;
      note.textContent = "Waiting to be read";
      box.append(text, note);
      return box;
    }),
  );
}

function left() {
  const minutes = Math.max(0, Math.round((until - Date.now() / 1000) / 60));
  $("left").textContent = minutes > 90 ? `Open for ${Math.round(minutes / 60)} hours` : `Open for ${minutes} minutes`;
}

function bottom() {
  if (low) document.scrollingElement.scrollTop = document.scrollingElement.scrollHeight;
}

function show(sight) {
  const page = document.scrollingElement;
  low = page.scrollHeight - page.scrollTop - page.clientHeight < 120;
  if (sight.all) {
    $("items").replaceChildren(...sight.items.map(part));
    $("earlier").hidden = !sight.earlier;
  } else {
    sight.items.forEach(place);
  }
  document.title = sight.title;
  $("title").textContent = sight.title;
  $("state").textContent = sight.busy ? "Working…" : "";
  $("asks").hidden = !sight.asks;
  $("asks").textContent = sight.asks ? `Waiting for the owner: ${sight.asks}` : "";
  until = sight.until;
  waiting(sight.sent);
  left();
  $("form").hidden = false;
  bottom();
}

function follow() {
  stream = new EventSource(`${at}/events`);
  stream.onmessage = (frame) => {
    $("trouble").textContent = "";
    show(JSON.parse(frame.data));
  };
  stream.onerror = async () => {
    stream.close();
    $("state").textContent = "Connecting…";
    const answer = await post("/enter", "").catch(() => null);
    if (answer?.status === 403) end("This link has ended.");
    else setTimeout(follow, 2000);
  };
}

function chosen() {
  $("files").replaceChildren(
    ...files.map((file, i) => {
      const drop = document.createElement("button");
      drop.type = "button";
      drop.textContent = `${file.name} ×`;
      drop.setAttribute("aria-label", `Remove ${file.name}`);
      drop.onclick = () => {
        files.splice(i, 1);
        chosen();
      };
      return drop;
    }),
  );
}

function add(more) {
  const all = [...files, ...more];
  const size = all.reduce((sum, file) => sum + file.size, 0);
  const fits = all.length <= 4 && size <= most;
  $("trouble").textContent = fits ? "" : "Send up to 4 files with 10 MB together.";
  if (fits) files = all;
  chosen();
}

async function send(event) {
  event?.preventDefault();
  const text = $("text").value.trim();
  if ($("send").disabled || (!text && !files.length)) return;
  $("send").disabled = true;
  const head = JSON.stringify({ text, files: files.map((f) => ({ name: f.name, size: f.size })) });
  const answer = await post("/say", new Blob([head, "\n", ...files])).catch(() => null);
  $("send").disabled = false;
  if (!answer?.ok) {
    $("trouble").textContent = answer ? await answer.text() : "That did not arrive. Try again.";
    return;
  }
  $("trouble").textContent = "";
  $("text").value = "";
  files = [];
  chosen();
}

$("earlier").onclick = async () => {
  const first = $("items").firstElementChild;
  const answer = first && (await fetch(`${at}/before/${first.dataset.id}`).catch(() => null));
  if (!answer?.ok) return;
  const items = await answer.json();
  $("items").prepend(...items.map(part));
  $("earlier").hidden = items.length < 200;
};
$("items").addEventListener("load", bottom, true);
$("pick").onchange = () => {
  add([...$("pick").files]);
  $("pick").value = "";
};
$("text").onpaste = (event) => {
  if (event.clipboardData.files.length) {
    event.preventDefault();
    add([...event.clipboardData.files]);
  }
};
$("text").onkeydown = (event) => {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing && matchMedia("(pointer: fine)").matches) send(event);
};
$("form").onsubmit = send;
setInterval(left, 30000);

(async () => {
  const token = location.hash.slice(1);
  const answer = await post("/enter", token).catch(() => null);
  if (!answer) return end("The computer of this thread cannot be reached.");
  if (!answer.ok) return end(`${await answer.text()}.`);
  history.replaceState(null, "", at);
  follow();
})();
