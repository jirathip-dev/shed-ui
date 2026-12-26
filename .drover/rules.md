# shed-ui rules

- Keep Rust source and tests free of comments except a single line of public API documentation, `// SAFETY:` directly above unsafe code and issue-linked `// TODO(#N)` notes (enforced by: core/arch).
- **Both apps together**: a user-facing change updates the macOS app (`crates/desktop`) and the iOS app (`apple/`) in the same PR, unless its issue names one of them (enforced by: PR review).
- **Rules live once**: models, timeline folding, Markdown, diffs and wording that both apps share stay in `crates/core`, never in a view (enforced by: PR review).
- **The service decides**: an app changes state only by sending a `Command`; git, files, worktrees and shed calls stay in `crates/service` (enforced by: PR review).
- One light and one dark theme, no theme picker. A new component goes in `crates/kit`, and only when no present one can do the job (enforced by: PR review).
- The service listens on loopback only, and every request carries a token (enforced by: rust/test).
- shed-ui is its own brand: never add the T3 Code name, logo or artwork to the apps (enforced by: PR review).
- A desktop feature is a file or folder in `crates/desktop/src/features` with its own state and one `FEATURE`; it reaches the window and other features only through `Wish` and `News` (enforced by: core/arch, rust/test).
- **Lists come from folders**: `scripts/gen.sh` writes the lists of pages, menu entries, desktop features and service tests; run it after adding, moving or deleting a file there and never edit them by hand (enforced by: core/arch).
- **Late work names its message**: a step that ends later (starting, sending, stopping, cancelling, moving) changes a thread only after it checked, under the world's lock, that its own turn or prompt is still the current one, and it saves everything that belongs together at once (enforced by: rust/test, PR review).
- **When in doubt, files stay**: check again right before removing or replacing files, and leave them when git cannot tell or something changed (enforced by: rust/test, PR review).
