import { AsyncLocalStorage } from "node:async_hooks";
import { writeSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { format } from "node:util";

let text = "";
for await (const part of process.stdin.setEncoding("utf8")) text += part;
const { sign, file, what, id, given, marks, store, end } = JSON.parse(text);

const say = (message) => writeSync(1, `\n${sign}${JSON.stringify(message)}\n`);
const plain = (value) => JSON.parse(JSON.stringify(value ?? null));
const why = (e) => String(e?.stack ?? e?.message ?? e);
const leave = (message) => {
  say(message);
  process.exit(0);
};
for (const way of ["log", "info", "warn", "error", "debug"]) {
  console[way] = (...words) => say({ log: format(...words) });
}
process.on("beforeExit", () => leave({ waits: true }));
process.on("unhandledRejection", (e) => leave({ broke: why(e) }));
process.on("uncaughtException", (e) => leave({ broke: why(e) }));

const waits = new Promise(() => {});
const used = new Set();
const claim = (name) => {
  if (typeof name !== "string" || !name.trim() || name.length > 200) throw new Error("Every step needs a name");
  if (used.has(name)) throw new Error(`Two steps are called "${name}"`);
  used.add(name);
  return marks[name];
};
const known = (mark) => {
  if (mark.error !== undefined) throw new Error(mark.error);
  return plain(mark.value);
};
const ask = async (kind, name, wants = {}) => {
  const mark = claim(name);
  if (mark?.done) return known(mark);
  if (!mark) say({ open: name, kind, wants: plain(wants) });
  return waits;
};

const units = { second: 1, minute: 60, hour: 3600, day: 86400, week: 604800 };
const seconds = (length) => {
  if (typeof length === "number" && length >= 0) return Math.ceil(length);
  const [, count, unit] = /^\s*(\d+(?:\.\d+)?)\s*([a-z]+?)s?\s*$/.exec(String(length)) ?? [];
  if (!units[unit]) throw new Error(`"${length}" is no length of time, such as "20 minutes"`);
  return Math.ceil(count * units[unit]);
};
const timed = (wants, ...keys) => {
  const out = { ...wants };
  for (const key of keys) if (out[key] !== undefined) out[key] = seconds(out[key]);
  return out;
};

const inside = new AsyncLocalStorage();
const once = (what) => {
  if (!inside.getStore()) throw new Error(`Call ${what} inside a step, so that it happens once`);
};
const rooms = new Map();
const w = {
  id,
  async step(name, options, work) {
    if (typeof options === "function") [options, work] = [{}, options];
    if (typeof work !== "function") throw new Error(`The step "${name}" has nothing to do`);
    const mark = claim(name);
    if (mark?.done) return known(mark);
    if (mark?.later) return waits;
    say({ begin: name });
    let value;
    try {
      value = plain(await inside.run(true, work));
    } catch (e) {
      say({ fail: name, why: why(e), again: options.retry !== false });
      if (options.retry !== false) return waits;
      throw new Error(why(e));
    }
    say({ done: name, value });
    return value;
  },
  agent: (name, wants) => ask("agent", name, timed(wants, "timeout", "quiet")),
  ask: (name, wants) => ask("ask", name, timed(wants, "timeout")),
  wait: (name, wants = {}) => ask("wait", name, timed({ channel: name, ...wants }, "timeout")),
  sleep: (name, length) => ask("sleep", name, { seconds: seconds(length) }),
  invoke: (name, flow, payload) => ask("invoke", name, { flow, given: payload ?? null }),
  pull: (name, wants) => ask("pull", name, timed(wants, "timeout")),
  async within(pool, { limit = 1 } = {}, work) {
    const count = (rooms.get(pool) ?? 0) + 1;
    rooms.set(pool, count);
    const name = `@pool:${pool}#${count}`;
    await ask("pool", name, { pool, limit });
    try {
      return await work();
    } finally {
      say({ leave: name });
    }
  },
  title: (title) => say({ title: String(title) }),
  tags: (tags) => say({ tags: tags.map(String) }),
  subject: (subject) => say({ subject: String(subject) }),
  stop: (reason = "") => leave({ stop: String(reason) }),
  start: (flow, payload, { key } = {}) => {
    once("start");
    say({ start: flow, given: plain(payload), key });
  },
  signal: (flow, channel, value) => {
    once("signal");
    say({ signal: flow, channel, value: plain(value) });
  },
  store: {
    get: (key) => {
      once("store.get");
      return plain(store[key]);
    },
    set: (key, value) => {
      once("store.set");
      store[key] = plain(value);
      say({ keep: key, value: store[key] });
    },
  },
};

try {
  const flow = (await import(pathToFileURL(file).href)).default;
  if (typeof flow?.run !== "function") throw new Error("The file must export default { run(w, given) { … } }");
  if (what === "about") {
    const { about, takes, every, daily, concurrency, hook, issues, pulls, retry } = flow;
    const all = { about, takes, daily, hook, issues, pulls, limit: concurrency };
    leave({ about: plain({ ...all, every: every && seconds(every), retry: retry?.map(seconds), ends: !!flow.onEnd }) });
  }
  if (what === "end") {
    await inside.run(true, () => flow.onEnd(w, plain(given), end));
    leave({ end: null });
  }
  leave({ end: plain(await flow.run(w, plain(given))) });
} catch (e) {
  leave({ broke: why(e) });
}
