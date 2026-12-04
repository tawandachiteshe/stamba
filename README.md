# Stamba

Admin dashboard for a self-hosted docker-mailserver: domains, mailboxes, aliases, sending keys,
calendars and logs. Built with Laravel for Rust, Inertia, React and shadcn/ui.

- What to build: [`docs/HANDOFF.md`](docs/HANDOFF.md) and the screens in `docs/design/`.
- How and in what order: [`docs/PLAN.md`](docs/PLAN.md).

## Local development

```sh
cp .env.example .env          # then set APP_KEY, VALKEY_PASSWORD and POSTGRES_PASSWORD
docker compose -f compose.dev.yml up -d   # Valkey on 127.0.0.1:6379, Postgres on 127.0.0.1:5442
cargo run -- migrate
npm install && npm run dev    # app, queue worker and Vite
```

Checks: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`,
`npm run types:check`, `npm run check`.
