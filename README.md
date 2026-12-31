# shed-ui

A workspace for coding agents that run on [shed](https://github.com/jirathip-dev/shed). Start a thread in a project,
watch the agent work, answer its requests, review the diff, then commit, push and open a pull request.

- **macOS app**, native and drawn with [GPUI](https://crates.io/crates/gpui).
- **iPhone and iPad app** in SwiftUI, over the same Rust client.
- **A background service** that owns the projects, threads and worktrees. Agents keep working with both apps closed.

shed-ui is an unofficial project. Its layout and feature set follow [T3 Code](https://github.com/pingdotgg/t3code),
and it is not made or endorsed by T3 Tools. See [Credits](#credits).

> **0.x:** everything may still change, and there are no ready-made downloads yet. It is developed on Apple silicon.

## Run it

You need macOS 15 or newer, Rust, Git 2.31 or newer, a running shed 0.7 and one agent, such as
`shed agents add claude-acp`. The service runs on Linux too; see [Several computers](docs/computers.md#on-linux).

```sh
cargo build --release -p shed-ui-desktop -p shed-ui-service
target/release/shed-ui
```

The app starts the service when it is not running. `scripts/package-macos-app.sh` makes `dist/shed-ui.app`.

To try it without an agent or an account, run a scripted one: `cargo run -p shed-ui-service --example demo`. It prints
an address and a pairing code for the iOS app.

## On a phone

The service listens on its own computer only. [Tailscale Serve](docs/phone.md) makes it reachable from your devices, and
a one-time code pairs each of them. To build the app: `scripts/build-apple-ffi.sh`, then `xcodegen` in `apple/App`.

## Where things are

| Folder | What it holds |
|---|---|
| `crates/core` | Wire models, client state and view rules, with no I/O |
| `crates/forge` | Git, and the sites with pull requests and issues |
| `crates/service` | The background service and its database |
| `crates/client` | The connection both apps keep to the service |
| `crates/kit` | The design tokens and the few GPUI components |
| `crates/desktop` | The macOS app |
| `crates/web` | The web view for GPUI, the only hand-written unsafe code |
| `crates/ffi` | The Swift bridge |
| `apple/App` | The iOS app |
| `apple/Voice` | Dictation and reading aloud for both apps |

Read [how it fits together](docs/architecture.md) and [what is still missing next to T3 Code](docs/parity.md).

## Contributing

```sh
./.gatekeeper/run check
```

That checks a change. Issues are welcome; pull requests are by invitation, see [CONTRIBUTING.md](CONTRIBUTING.md). Report a
vulnerability as [SECURITY.md](SECURITY.md) says.

## Credits

T3 Code is MIT licensed, copyright (c) 2026 T3 Tools Inc. shed-ui follows its design and contains none of its code,
name or artwork.

shed-ui is under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you prefer.
