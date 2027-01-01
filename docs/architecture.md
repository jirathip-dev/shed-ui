# Architecture

```text
 macOS app (GPUI) ──┐
                    ├─ client ── HTTP + event stream ── service ── Unix socket ── shed ── agents
 iOS app (SwiftUI) ─┘                                     │
        via ffi                                           └─ SQLite, git, worktrees
```

**The service decides, the apps show.** Every change is a `Command` the service carries out, and every result comes back
as an `Event` on one stream. An app holds a `Store` that adds events up, so two open apps always agree.

**Rules live once.** What a sidebar section holds, how a turn folds and how Markdown, diffs and code are read is all in
`core`. The desktop calls it directly and iOS calls it through `ffi`. A renderer only decides how things look.

**The list has parts.** `Store::parts` puts every thread in exactly one part, by state, by project or the newest first.
A row shows the repositories its thread works in. The service notes them when a step changed a file or a pull request was
opened, so drawing a list reads no disk and runs no git. What needs the person, also in a helper or a side chat, wins over
what a thread does itself. `Store::raised` gives threads that way to what shows them outside of a list, such as a widget.

**Pages come from the service.** Pull requests, issues, tasks, usage and every settings screen are a `Page`:
rows, text, charts, diffs and the actions with the fields they ask for. Each app has one renderer for all of them. A new
screen is a file in `crates/service/src/pages` and no code in either app. Its `ENTRY` names the places it shows and the
actions it does; a file in `crates/core/src/stops` puts it in a menu.

**A row says why it needs you.** `core::why` makes one line of it: the question, the error, the usage limit with the time it
resets, or the computer on which an agent of the thread asks. A list puts it into `Thread.why`, also for what a helper or a
side chat needs, and `Thread::reason` says it. The service only sends the question, in `Thread.asks`. `Store::need_you`
counts the threads for the row of the control thread, and `Store::first_steps` says what to do while there is no thread.

**A warning is shown once.** What goes wrong beside the threads is a `Warning` in the `Snapshot`, as long as it lasts. Its id
is a new one when it comes back. Each app shows it at the top for some seconds, counts only those in which it can be seen, and
keeps the ids it showed; `core::warning` says which are new. The row of the settings that leads there says it in amber until it
is over. `crates/service/src/trouble.rs` holds what is wrong with the computers; `docs/computers.md` says when.

**One list for all computers.** An app talks to one service. That service asks the linked ones which threads are open there
and keeps them in the `Snapshot`, apart from its own (`There`). `core::there` joins them for a list, with `Reach` saying which
computers it shows, so an app draws all rows the same way. `Thread.elsewhere` says where one is and what may be done to it
from here. The service of the other computer decides that each time; `docs/computers.md` has the rules.

**One thread can watch the others.** The person makes a thread the control thread. It stands above every list. What
happens to another thread is saved as a line of news with the change itself, and leaves that list only when the agent of the
control thread has it. `docs/control.md` has the rules.

**Every site looks the same.** `crates/forge` has one trait for sites with pull requests and issues. A new site is one
file there and an entry in `KINDS`.

**Commands are grouped by area.** Thread, git, files, terminal, browser, device, project and page each have the same four
files: the enum in `crates/core/src/call`, its handler in `crates/service/src/calls`, the Swift shapes in
`crates/ffi/src/shapes` and the tests in `crates/service/tests/service`. A new command touches one area only.

**The desktop is a window around features.** `crates/desktop/src` has three layers, and each may use only the ones before
it:

| Folder | Holds |
| --- | --- |
| `base` | What every feature shares: what the window shows (`here.rs`), how a feature describes itself (`feature.rs`) and takes part (`part.rs`), preferences, and a few pieces of look |
| `features` | One file or folder for each feature, with its own state. None of them uses another one |
| `window` | The frame, the connection, dialogs, notices and menus. It knows features only through `FEATURES` |

A feature exports one `FEATURE`: its shortcuts, palette entries, `/` commands, settings page and side panel. It fills a `Slot` when the
window asks, hears `News` about what happened, and sends a `Wish` for what only the window can do. Its own preferences are
a section it reads with `prefs.own` and keeps with `remember`.

To add one: write `features/<name>.rs` with its `FEATURE`, then run `scripts/gen.sh`. Tests check that no
shortcut, command, page or panel is used twice and that no feature uses another one.

`.drover/arch.toml` says which crate and folder may use which and how long a file may be. `core/arch` checks it.

## The browser

Each app shows pages in the system's own web view. On macOS that is `crates/web`, the one crate where unsafe code is
allowed besides the generated bindings. A page on the service's computer reaches a phone through a tunnel: the app
listens on the same port of its own loopback and sends the bytes over its connection. When that port is taken it uses
another one, and still shows and tells the agent the real address.

## Voice

`apple/Voice` writes down speech and reads text aloud with Apple's own models, on the device. The iOS app uses it as a
library. The macOS app starts its small program `shed-ui-voice`, which prints one JSON line for everything it hears and
stops when its input closes, so no unsafe code is needed in Rust. It needs macOS 26; the rest of the app does not.

## Pictures of other windows

`apple/Snap` builds `shed-ui-snap`, which the macOS app starts in the same way. It lists windows, takes a picture of one
with its text, and can watch for a shortcut while another app is in front. It writes to a temporary folder that the app
empties when it begins to watch.

While no app takes an agent's job, `crates/service/src/chrome` does it in a browser without a window. It speaks the
DevTools protocol over two pipes, so no port is open, and each thread has a browser context of its own.

A `Glass` is a live picture that a person can touch from any app. An app asks for the next picture and gets it once it
differs from the last one; places on it are in ten thousandths of its sides. Such a page is the only kind so far.

## Sign-ins from other browsers

`apple/Jar` builds `shed-ui-jar`. It lists the browsers on this Mac and reads the cookies of one profile, which the app
puts into a new profile of its own. It reads a copy in a private folder that it removes, and prints cookies only to the
app that started it. The key of a Chromium browser comes from the keychain, so macOS asks the person first.
`swift test --package-path apple/Jar` tests it with invented profiles.

## The service

- It names its shed terminals `ui-<thread>` and labels them. It never touches a terminal it did not start.
- Its own events are numbered, and an opened thread says which number it holds. A client then adds what was said while the
  thread was on its way and skips what it already has.
- A fork or a side chat starts from the agent's own session when shed can fork it and the conversation has not moved on.
  Otherwise the new session hears the conversation retold.
- It follows shed's events from the last number it saw, so nothing is lost while it restarts. When shed itself lost
  events, it reads the terminals again.
- A thread's agent may exit. The next prompt starts it again on the same agent session.
- **Ask first** holds whatever mode an agent's own settings start it in. The service puts the agent in its asking mode
  before each prompt, unless the user picked a mode for that thread.
- A thread can work on a cloud machine that shed makes for it (`crates/service/src/cloud`). It never falls back to this
  computer. The machine ends when the thread settles, is archived or deleted, or the person says so, but not while its agent still
  works there, and shed brings its
  commits back before it deletes it. The thread then says where they are. What shed does not say counts as unknown, never
  as fine, and such a thread needs the person. A machine whose agent never got a message is ended by itself, also after
  the service stopped in the middle of its start. While shed cannot delete a machine the thread needs the person as well,
  and the service follows the machine until it is gone. A project is asked for its permission before every new machine.
  The branch of such a thread is never renamed. A copy or a side chat of it works on this computer and says so.
  Such a thread says once for each machine that a command left running there is not seen, since shed lists none.
- When "Ask first" cannot be set on a cloud machine yet, its agent keeps full access, since ending it would end the machine.
  Nothing starts or joins a turn there then: no message of the person, of another thread or of a schedule, and no news of
  helpers. The thread says why, and the messages wait (`crates/service/src/calls/open.rs`). The service tries again every few
  seconds, and once it is set they go out in their order. Only the person can let one go before that, with "Send now" on it,
  and that counts for this message alone. A turn that runs goes on, and Stop works.
- Data is in `~/.shed-ui`: `shed-ui.sqlite`, `token`, `worktrees` and the desktop's own `desktop.json`, `stash.json` and
  `drafts`, with a file for each message that is still being written. Only the first copy of the app on a folder keeps
  texts there.

## Security

- It listens on `127.0.0.1` only. A client on the network has to come through a proxy with TLS, and the client library
  refuses plain `http://` to any other host.
- Every request needs a token. The local one is in a file only its user can read. A device gets its own by trading a
  pairing code, which works once, for five minutes and five tries. Only a hash of it is stored.
- A paired device can do what the user can do in the app, which includes running commands in a terminal. It cannot pair
  or remove devices.
- A tunnel reaches loopback ports of the service's computer only, and needs a token like every other request.
- The line that says why a row needs you may hold words of an agent. It is one line of plain text, never Markdown, without
  signs that turn the direction of writing.
- A site's access token is sent over https or loopback only, never to another host, and no page shows it.
- An agent's icon is foreign content. The service reads it from the https address, file or data that shed names, without
  following a redirect, up to 128 KB and 10 seconds. It draws it into a small PNG and keeps that, so no app loads anything.
  An SVG may only hold plain shapes: nothing that runs, loads, or repeats other parts without end.
- Reading and writing files stays inside the thread's folder. Links in messages open only when they are web addresses.

## The kit

One light and one dark set of tokens in `crates/kit/src/theme.rs`, repeated in `apple/App/Sources/Theme.swift`, and a test
that keeps their contrast readable. The components are the ones the app needs and no more: a button, an icon button, a
text field, a menu, a dialog, a toast, a switch, a segment and a badge. Add one only when a screen cannot do without it.

## Checking the look

`cargo build -p shed-ui-desktop --features shots` adds a player that clicks through a script and saves what the window
draws. `crates/desktop/src/window/shots.rs` lists its steps. The step `tour <folder>` saves what the app opens on, the
rows and the details of a row, dark and light. Play it with the demo started as `demo 7811 full`, and once with the plain demo
for a list without threads.
