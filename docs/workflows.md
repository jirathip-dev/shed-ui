# Workflow files

A workflow file is TypeScript that the service runs in steps. What a step gave is kept, so a run goes on where it was after the service or the computer started again. A run can wait for days, ask you, and have agents work in threads.

For one prompt at a set time, use a scheduled task. For a few prompts one after another, use a workflow of written steps.

Files are off until you turn them on under Workflows. They are ordinary programs that run with your rights. They need Node 22.18 or newer.

## A file

Put `NAME.ts` into the folder `workflows` of shed-ui's data, `~/.shed-ui/workflows`. A change is seen within seconds. The name has letters, digits, `-`, `_` and `.`. Files in folders below it are for shared code and start nothing.

```ts
export default {
  about: "Upgrades dependencies after asking",
  every: "1 day",
  async run(w, given) {
    const audit = await w.agent("audit", {
      project: "app",
      brief: "List the outdated dependencies. Change no file.",
      returns: {
        type: "object",
        required: ["outdated"],
        properties: { outdated: { type: "array", items: { type: "string" } } },
      },
    });
    const { outdated } = audit.value;
    if (outdated.length === 0) w.stop("nothing is outdated");
    const answer = await w.ask("approve", {
      title: `Upgrade ${outdated.length} dependencies?`,
      choices: ["Upgrade", "Skip"],
      timeout: "2 days",
    });
    if (answer?.choice !== "Upgrade") w.stop("not approved");
    await w.agent("upgrade", { thread: audit.thread, brief: "Upgrade them, run the tests, and say what changed." });
  },
};
```

What the default export can have besides `run`:

| Key | Meaning |
| --- | --- |
| `about` | One line for the list |
| `takes` | A JSON schema of `given`. The form for "Run" comes from its `properties` |
| `every` | Runs by itself, such as `"2 hours"`. A minute at least |
| `daily` | Runs at this time, such as `"09:00"`. Left out when the computer was off for more than 10 minutes then |
| `hook: true` | Another program can start it with a web hook. The address is on its page. `given` is `{ headers, query, body }` |
| `issues`, `pulls` | `true`, or a list of project names: runs for every issue or pull request opened from now on. `given` has `kind`, `project`, `number`, `title`, `link` and `author` |
| `concurrency` | How many runs go on at once. The others wait |
| `retry` | When a failed step is tried again. `["5 minutes", "20 minutes", "80 minutes"]` when left out |
| `onEnd(w, given, end)` | Cleans up once when a run is over. `end` has `id`, `outcome` and `reason` |

## The one rule

The code of `run` runs again from the top each time something it waited for is there. Steps that are done give their kept result at once. So:

- Everything that reads or changes something outside belongs into `w.step`: files, the network, the clock, chance.
- Every step has its own name, the same each time. In a loop, put the item into the name.
- Results are kept as JSON.
- A step that was cut off in the middle runs again. Make it safe to run twice.

A run keeps the code it started with. When it was paused and you resume it, it goes on with the file as it is now, so you can mend the file first.

## What `w` can do

| Call | What it does |
| --- | --- |
| `w.id` | The id of the run |
| `await w.step(name, fn)` | Runs `fn` once and keeps what it gives. When it fails it is tried again later, and then the run is paused. `w.step(name, { retry: false }, fn)` throws instead |
| `await w.agent(name, {…})` | An agent works on `brief` in a thread. Gives `{ thread, text, value }` |
| `await w.ask(name, {…})` | Asks you. Gives `{ choice, reason, at }`, or `null` when time ran out or you gave no answer |
| `await w.sleep(name, "3 hours")` | Waits |
| `await w.wait(name, { channel, timeout })` | Waits for a signal and gives its value, or `null` |
| `await w.pull(name, { project, link, until, timeout })` | Waits until a pull request is merged or closed, or with `until: "checks"` until its checks ended. Gives `{ state, passed, link }` |
| `await w.invoke(name, "other", given)` | Runs another file and gives its result |
| `await w.within("builders", { limit: 2 }, fn)` | At most two runs are inside at once, over all files |
| `w.title(text)`, `w.tags([…])`, `w.subject(link)` | What lists show |
| `w.stop(reason)` | Ends the run early |

Only inside a step or `onEnd`: `w.store.get(key)` and `w.store.set(key, value)` for what lasts between runs, `w.signal("file", "channel", value)`, and `w.start("file", given, { key })`, where the same key starts it once.

`console.log` writes to the run's page.

`w.agent` takes `brief` and, if you like, `project` (a name, id or folder; none gives a new folder), `title`, `agent`, `model`, `access` (`"ask"` or `"full"`), `worktree`, `base`, `timeout`, and `thread` to go on in a thread from before. With `returns`, a JSON schema, the agent has to hand in a fitting result, which is `value`. It is reminded three times when it does not. With `quiet: "20 minutes"` a reminder waits until the thread was idle that long, for work it handed on.

When that thread is busy, the brief waits in its queue. “Send now” puts it first there. It never joins the running turn: it starts a turn of its own when that one ends, so the step gets its own answer.

`w.ask` takes `title`, `detail` in Markdown, `choices` (texts, or `{ value, description, requireReason }`; none for any text), `links` (`{ label, url }`) and `timeout`.

Several steps can run beside each other with `Promise.all`.

## From a terminal

```sh
shed-ui workflow start NAME --input '{"name": "x"}' --key once
shed-ui workflow list --status paused
shed-ui workflow show RUN
shed-ui workflow questions
shed-ui workflow answer RUN STEP "Upgrade"
shed-ui workflow withdraw RUN STEP
shed-ui workflow signal NAME CHANNEL '{"ok": true}'
shed-ui workflow resume RUN
shed-ui workflow cancel RUN --reason "not needed"
shed-ui workflow hooks
shed-ui workflow store KEY '"value"'
```

A signal that nobody waits for is kept for 7 days. The latest 300 runs that are over stay.
