# AGENTS.md

shed-ui is a macOS app (`crates/desktop`, GPUI), an iPhone and iPad app (`apple/App`, SwiftUI) and the service both talk
to (`crates/service`). The service owns projects, threads, git and worktrees, and runs agents through shed.
`docs/architecture.md` explains the design, `.drover/rules.md` holds the rules, `.drover/arch.toml` the ones a gate checks.

## Layers

| Folder | Holds | May use |
|---|---|---|
| `crates/core` | Models, commands, wording and view rules both apps share. No files, network or programs | nothing |
| `crates/forge` | Git, and one file for each code hosting site | core |
| `crates/client` | The connection to the service | core |
| `crates/kit`, `crates/web` | GPUI components; the macOS web view | nothing |
| `crates/service` | Every decision and every change of state | core, forge |
| `crates/desktop` | `base`, then `features`, then `window`; a feature never uses another one | core, client, kit, web |
| `crates/ffi`, `apple/` | The Swift bindings of core and client; the iPhone app and three small helpers | core, client |

## Add something

After adding, moving or deleting a file in a collected folder, run `scripts/gen.sh`. It writes the lists marked as
generated in `.drover/arch.toml`. Never edit those by hand; on a merge conflict in one, run it again.

| To add | Do this |
|---|---|
| A screen or settings page | `crates/service/src/pages/<name>.rs` with an `ENTRY`: the places it shows and the actions it does. Both apps draw it without new code. To put it in a menu add `crates/core/src/stops/<place>.rs` with a rank, leaving gaps, and what it is for in one line; what is seldom needed goes under `.more()`, and pages that belong together share one entry with `.parts()`. First say what a page does for the person; addresses and folders go in `details()` at its end |
| A feature of the macOS window | `crates/desktop/src/features/<name>.rs` with a `FEATURE`: shortcuts, palette entries, `/` commands, settings page and panel. It fills a `Slot`, hears `News` and sends a `Wish` |
| A command | A case in its area: `crates/core/src/call`, `crates/service/src/calls`, `crates/ffi/src/shapes` and the tests. Prefer a page's action, which needs none of these |
| A tool for agents | A file in `crates/service/src/own` with `TOOLS`, and its group in `own/mod.rs` |
| A code hosting site | One file in `crates/forge/src` that implements `Forge`, and its kind in `lib.rs` |
| A screen of the iPhone app | A Swift file in `apple/App/Sources`; XcodeGen finds it |
| A test of the service | A file in `crates/service/tests/service`, with the helpers of `rig.rs` |

State that must survive a restart goes in the database with `world.db.set("<name>", …)`. State in memory belongs to the
feature's own type, held by one field of `Hub`. `docs/parity.md` records the comparison with T3 Code of December 2026: do
not add rows for new features.

## Run

Port 7795 and `~/.shed-ui` belong to the person who uses this computer. Always take another port and folder.

```sh
cargo run -p shed-ui-service --example demo 7811
SHED_UI_PORT=7811 SHED_UI_DATA=<the folder the demo prints> cargo run -p shed-ui-desktop
```

The demo has its own project, a pretend agent and a pretend `gh`. With `full` after the port it has threads in every state too, and a second computer, "Studio", with agents that work for one of them. With `full warn` the disk of Studio is almost full, for the warning at the top. It needs no account and prints an address and a pairing
code for the iPhone app. With `--features shots` and `SHED_UI_SHOTS=<file>` the macOS app plays a script and saves what the
window draws: `crates/desktop/src/window/shots.rs` lists the steps.

For the iPhone app: `scripts/build-apple-ffi.sh`, then `cd apple/App && xcodegen`. Use simulators, never a person's phone.

## Test

- One area: `cargo nextest run -p shed-ui-service <word>`, or `cargo test -p shed-ui-service --test service <file>::`.
- Before a pull request: `cargo fmt`, commit, then `./.gatekeeper/run check --base origin/staging --pr-body <file>`.
- `core/hygiene` needs the owner's list of private names in `DROVER_PRIVATE_NAMES`. Drover and CI set it. Without it that
  gate fails with `list-missing`: say so, and never write a name from the list anywhere.
- Tests use the pretend shed of `rig.rs`, wait with `until` and never sleep. No test needs a real agent, account or site.
- Say in the pull request what you did not see: how a screen looks, or anything that needs a device or an account.

## Keep in mind

- A change a person sees goes in both apps, unless the issue names one.
- `docs/turn-rule.md` says when a turn is over and what waits for it. Check a change of `queue.rs`, `launch.rs`, `hub.rs`
  or `world.rs` in the service against its table.
- A computer that is paired can run commands here. Check every new route, page and tool for who may call it: the token, the
  level of a link, and the access of the thread.
- `apple/App/Sources` is compiled by no gate. Build it when you touch it, or change what `crates/ffi` exports.
- The repository has a public copy: placeholders only, no names, hosts or keys.
