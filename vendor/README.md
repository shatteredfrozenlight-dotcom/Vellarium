# Vendored crates

Two crates from [craft-libs](https://github.com/storytold/craft-libs) (commit `823197fc`), copied here and
patched for Vellarium. `Cargo.toml` at the workspace root points the build at these copies with `[patch]`.

| Crate | Change |
|---|---|
| `craft-font-store` | `src/http.rs` replaced: no HTTP client. Every request fails at once; fonts already on the computer still work. Upstream tests (which ran a local web server) are left out. |
| `craft-ui-patterns` | Docked panes use the see-through chrome surface instead of the opaque panel surface (`src/patterns/dock/panes.rs`), for the glass theme. Upstream tests are left out. |

Both are Copyright (c) 2026 ArtCraft Team and contributors, licensed MIT OR Apache-2.0, like the rest of
craft-libs. Each `Cargo.toml` notes what changed.
