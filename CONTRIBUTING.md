# Contributing

Issues are welcome. Pull requests are by invitation: open an issue first, and a maintainer asks for one when it fits.
Work lands on `staging` on the project's own forge; GitHub holds a copy.

## Run the gates

```sh
./.gatekeeper/run check
```

[Gatekeeper](.gatekeeper/config.toml) runs formatting, lints, tests, dependency and duplication checks. Every gate
passes before a pull request is opened. Gates that are off or have an exemption give the reason in that file.

The iOS app needs Xcode 26 or newer and [XcodeGen](https://github.com/yonaskolb/XcodeGen):

```sh
scripts/build-apple-ffi.sh
cd apple/App && xcodegen
```

Its UI test runs against `cargo run -p shed-ui-service --example demo`. Pass the address and code the demo prints as
`TEST_RUNNER_SHED_UI_ADDRESS` and `TEST_RUNNER_SHED_UI_CODE`.

## Rules of the code

[AGENTS.md](AGENTS.md) says where things go and how to add one. The full list is in [.drover/rules.md](.drover/rules.md). The ones met most often:

- No comments, except one line of documentation on a public item, `// SAFETY:` and issue-linked `// TODO(#N)`.
- Functions stay within 60 lines. No duplicated code. Tests wait for events and never sleep.
- Rules that both apps share live in `crates/core`. Only the service changes state.
- A user-facing change covers macOS and iOS together.

## Pull requests

- Say what changed, how it was tested and what was not verified. Name the head commit and include a `## For humans`
  section.
- Give new behaviour a test that fails without it.
- Use placeholders only in docs, tests and fixtures (`example.com`, `/home/user`): no personal names, hostnames or
  secrets.

By contributing you agree your work is dual-licensed under MIT OR Apache-2.0.
