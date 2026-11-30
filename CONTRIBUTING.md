# Contributing to Cued

Issues and pull requests are welcome. By contributing you agree that your
contribution is licensed under **GPL-3.0-or-later**, like the rest of Cued.

- Read CLAUDE.md / ARCHITECTURE.md / PORTAGE.md first: the layering rules
  (engine / cue / show), the real-time audio rules (no allocation, locks or
  I/O in the callback) and the cross-platform rules are enforced in review.
- Rust code is formatted with `cargo fmt --all` (CI checks it).
- Every change keeps `pnpm build`, `pnpm test`, `cargo test`,
  `cargo clippy --all-targets -- -D warnings` green, and adds tests for new
  behaviour.
- New dependencies must pass `cargo deny check` (GPL-3.0-compatible licences
  only) and be justified in the PR.
- Report security problems privately (SECURITY.md), not in issues.
