# Contributing

* Rust 1.89 or newer, edition 2024, `unsafe` is forbidden.
* Before a pull request: `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test`,
  `cargo test --features test-hooks`, `cargo deny check`.
* Protocol interoperability tests need the pinned engine:
  `cargo install shoes --version 0.3.2 --locked` and `IVM_SHOES=<path>`.
* Browser tests: `tests/browser/run.sh` (Node with Playwright and Chrome).
* Never commit secrets, real credentials, subscription links or customer
  data; tests use synthetic values only.
* Panel adapters: cite the upstream source or documentation revision,
  declare every operation in the adapter's allowlist, keep unavailable
  fields as `None`, and add fixtures in the upstream response shape.
* Never report a feature as verified without the evidence; update
  ACCEPTANCE.md with the exact test.
* Code, comments, commit messages, the web interface, the installer and the
  `ivm` command line are in English. Only Telegram messages have an optional
  second language (Persian).
* By contributing you agree to license your work under AGPL-3.0-only.
