# Vendored copy of laravel-two-factor-rust

- Upstream: https://github.com/mischasigtermans/laravel-two-factor-rust
- Commit: `20658fe056ca02a9694d9aad3fb4bbf2e6246157` (tag `v0.2.0`, 2 Dec 2026), reviewed 4 Dec 2026.
- Why vendored: upstream depends on `laravel-rust 0.1.x`; this app pins `=0.2.0`. Using upstream
  as-is pulls in a second framework copy whose config and cache it would read instead of ours.

## Changes from upstream

Only `Cargo.toml`: `laravel-rust` `0.1.2` → `=0.2.0` (dependencies and dev-dependencies).
No source changes. Upstream's 41 tests and clippy pass against 0.2.0.

Drop this folder and depend on upstream once it releases a version built on `laravel-rust 0.2`.
