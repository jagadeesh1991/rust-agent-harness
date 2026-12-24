# ai-harness

- All code in this project is Rust.
- Before committing: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- Tests use the SDK's `MockHttpClient`; they need no API key and no network.
- This crate is the engine of a larger project. Read `docs/PLAN.md` before you add a feature.
