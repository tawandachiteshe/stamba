# Stamba

A web dashboard and webmail for a self-hosted [docker-mailserver](https://github.com/docker-mailserver/docker-mailserver).

Stamba manages domains, mailboxes, aliases, DKIM keys, sending keys, calendars and logs, and
lets people read and write their own mail in the browser. It changes the mail server only by
editing docker-mailserver's own config files on a shared folder. It never runs `docker exec`
and never touches the Docker socket.

> **Status:** early. It runs one production server, and settings or the database may still
> change between releases. Read the release notes before updating.

## Features

**Domains**
- Add a domain and get the exact DNS records to publish: MX, SPF, DKIM, DMARC, autoconfig.
- DNS checks every 15 minutes against several public resolvers, with a plain-language fix for
  each failing record.
- DKIM keys are generated in Rust and stored encrypted. Rotation has a waiting period: the new
  key signs only after DNS serves it, and the old key is removed 7 days later.

**Mailboxes and aliases**
- Create, suspend (login, sending or receiving separately), reset passwords, set quotas.
- Aliases with several destinations.
- `mailserver:import` brings an existing server's accounts, aliases, quotas and DKIM keys in.

**Sending**
- Senders with API keys for apps: `POST /api/v1/emails` submits through the mail server as that
  sender, so DKIM, limits and logs apply.
- Every mailbox has a sending limit (100 recipients an hour, 500 a day), so a stolen password
  can't send a spam run.
- The server's IP is checked against six blacklists every six hours. Admins get an email when it
  is listed and when it is removed.

**Calendars and contacts**
- [Radicale](https://radicale.org) with the same logins as mail. Every mailbox gets a calendar
  and an address book.
- Shared calendars, meeting invites added to calendars, and replies sent back to the organiser.
- Signed iPhone/Mac setup profiles with a QR code.

**Webmail** (optional, on its own address)
- Sign in with a mailbox. Folders, reading, attachments, writing, replying, forwarding, drafts.
- Email HTML is cleaned and sandboxed. Remote pictures load only when asked.

**Logs, export, people**
- Delivery logs, failed sign-ins and deferred mail read from `mail.log`.
- Mail export as mbox, Maildir or `.eml`, with calendars and contacts. The mailbox owner is
  emailed before anything is read, and the file downloads once within 24 hours.
- Roles: admins and domain owners, who only ever see their own domains. Invitations,
  two-step sign-in (TOTP plus recovery codes) and an audit trail.

## How it works

```
             ┌───────────── shared host folders ─────────────┐
 Stamba ───► │ config (read-write)   mail, logs (read-only)  │ ◄─── docker-mailserver
             └───────────────────────────────────────────────┘
```

1. A change made in the dashboard is queued as a job on the `mailserver` queue.
2. One worker, exactly one at a time, writes the config file (`postfix-accounts.cf`,
   `postfix-virtual.cf`, DKIM keys…). It writes atomically and keeps the previous file as
   `*.bak`.
3. docker-mailserver notices the change and reloads Postfix and Dovecot by itself.
4. Stamba watches `mail.log` for the reload, then tells the page the change is live.

## Stack

| Part | Choice |
|---|---|
| Backend | [Laravel for Rust](https://laravel.com/rust/docs) 0.2 (Axum, Tokio) |
| Frontend | Inertia, React 19, TypeScript, Tailwind 4, shadcn/ui |
| Data | PostgreSQL. Valkey for queues, cache and sessions |
| Mail | docker-mailserver 17 with Rspamd |
| Calendars | Radicale |

## Requirements

- docker-mailserver **17.0.0** on the same host, with its config, mail and log folders
  reachable from Stamba.
- Docker, or Rust (edition 2024, see `rust-version` in `Cargo.toml`) and Node 22.18+ for building
  from source.
- PostgreSQL 18 and Valkey 8 (both included in the deployment compose file).

## Deploying

The supported setup is [Dokploy](https://dokploy.com). The guide is in
[`deploy/dokploy/README.md`](deploy/dokploy/README.md). In short:

1. Prepare the host folders and permissions.
2. Create the app from [`deploy/dokploy/compose.yml`](deploy/dokploy/compose.yml) and set the
   environment.
3. Create the first admin. There is no sign-up page:

   ```sh
   docker exec -it <web container> /app/stamba users:create you@example.com "Your Name" --admin
   ```

4. Open **Settings › Server**. Every line should be green.

More guides:

- [`deploy/dms/`](deploy/dms/README.md): docker-mailserver settings Stamba expects, upgrading
  from 15 to 17, staying off blacklists.
- [`deploy/radicale/`](deploy/radicale/README.md): calendars and contacts.

Every setting is listed with a comment in [`.env.example`](.env.example).

## Development

```sh
cp .env.example .env                      # set APP_KEY, VALKEY_PASSWORD and POSTGRES_PASSWORD
docker compose -f compose.dev.yml up -d   # Valkey on 127.0.0.1:6379, Postgres on 127.0.0.1:5442
cargo run -- migrate
npm install && npm run dev                # app, queue worker and Vite
```

`compose.lab.yml` runs a local docker-mailserver and Radicale for testing changes against a
real mail server.

Before sending a change:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
npm run types:check
npm run check
```

The build plan and design decisions are in [`docs/PLAN.md`](docs/PLAN.md). The product brief
is in [`docs/HANDOFF.md`](docs/HANDOFF.md).

## Versioning

Stamba uses [calendar versioning](https://calver.org): `YYYY.MM.PATCH`, such as `2026.12.0`.
The first two numbers say when a release was made; `PATCH` counts releases within that month
and starts at 0. Releases are tagged `v2026.12.0` and listed under
[Releases](https://github.com/tawandachiteshe/stamba/releases).

## Security

- No Docker socket and no shell access to the mail server. Writes go through a fixed list of
  operations.
- Mailbox passwords are hashed in the web request. Only the hash is queued.
- DKIM private keys and two-step secrets are encrypted in the database.

To report a vulnerability, use [private vulnerability reporting](https://github.com/tawandachiteshe/stamba/security/advisories/new)
instead of opening a public issue.

## License

MIT. See [LICENSE.md](LICENSE.md).
