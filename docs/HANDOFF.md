# Mail admin dashboard: handoff for Claude Code

Admin dashboard for a self-hosted mail server. Read this file first, then open the
screen files in `design/screens/` as you build each part.

- **Mail server:** docker-mailserver (DMS) on a Hetzner VPS, deployed with Dokploy on the same VPS.
- **Calendars and contacts:** Radicale (CalDAV/CardDAV) at `dav.chiteshe.co.zw`, same logins as mailboxes.
- **Users:** the owner (admin), his family, his clients (domain owners) and his boss.
- **Server in the designs:** `mail.chiteshe.co.zw`, IP `116.203.48.17`. All other names in the designs are sample data.
- **Design canvas (private, for the owner):** https://claude.ai/artifact/Nnn4A5Pqvui4sG2ox38NL6
- **The owner wants to learn the process:** explain each layer in plain language as you build it.

---

## 1. Stack

| Part | Choice |
|---|---|
| Backend | **Laravel Rust** (official, beta since 1 Dec 2026, built on Axum + Tokio). Docs: https://laravel.com/rust/docs. The crate also ships Markdown docs matched to the version in `Cargo.lock`: read those, not memory of PHP Laravel. Do **not** assume PHP Laravel APIs exist or behave the same. |
| Create app | `laravel new mail-admin --rust`, then `laravel migrate`, `laravel dev`. New apps include Inertia + React + TypeScript + Tailwind + Vite Plus. |
| Frontend | Inertia + React + TypeScript, **shadcn/ui** throughout: Data Table, Dialog, AlertDialog, Sheet, Form, Badge, Progress, Tabs, Command, Sonner, Select, Checkbox, RadioGroup, Tooltip. |
| Database | PostgreSQL (Laravel Rust's default). Queue driver: database. Cache store: database (needed for rate limits across processes). |
| Two-step sign-in | `laravel-two-factor-rust` (https://github.com/mischasigtermans/laravel-two-factor-rust). TOTP, QR, 8 recovery codes, encrypted secrets, 5-try bucket, `verify_once`. Very new (no releases): **read its source before use and pin an exact git commit.** You build the routes, middleware and pages. |
| Pin versions | Laravel Rust is 0.x: pin the exact version in `Cargo.toml` and commit `Cargo.lock`. |

---

## 2. The core rule: no `docker exec`, no Docker socket

The dashboard never runs `setup.sh` and never gets `/var/run/docker.sock` (that is root on the VPS).
Instead it **edits DMS's config files on a shared volume**. DMS's change detector checks the files
every ~2 s, regenerates accounts and reloads Postfix/Dovecot by itself.

### Volumes (Dokploy: mount the same host paths into both services)

| Host path (example) | In DMS | Dashboard access |
|---|---|---|
| `/srv/dms/config` | `/tmp/docker-mailserver` | read-write |
| `/srv/dms/mail-data` | `/var/mail` | **read-only** (mail export only) |
| `/srv/dms/mail-logs` | `/var/log/mail` | read-only |
| `/srv/dms/mail-state` | `/var/mail-state` | read-only (queue size: count files under `spool-postfix/{active,deferred,incoming}`) |
| `/srv/radicale/rights`, `/srv/radicale/collections` | Radicale | read-write (sharing rules; calendar import) |

### Operations (full table in `operations.csv`)

| Operation | File the worker writes |
|---|---|
| Create mailbox / reset password | `postfix-accounts.cf`: `address|{SHA512-CRYPT}hash`, hashed in Rust |
| Aliases (many destinations) | `postfix-virtual.cf`: `alias dest1,dest2` |
| Quotas | `dovecot-quotas.cf` |
| Suspend send/receive | `postfix-send-access.cf`, `postfix-receive-access.cf` (**verify** the change detector picks these up) |
| Suspend login | swap hash for a locked value; keep the real hash in our DB so Enable restores it |
| DKIM keys, rotation | generate RSA 2048 in Rust, write where Rspamd reads DKIM keys (**verify** which files the change detector's Rspamd step watches) |
| Logs, failed logins | parse `/var/log/mail` |
| Queue size | count files in the Postfix spool |
| fail2ban unban | not offered |

### How every write happens

1. All mail-server writes go through **one queued job type** with a **fixed allowlist of operations** (an enum, not strings).
2. The queue for these jobs runs **one job at a time**, so two jobs never edit the same file.
3. Write to a temp file in the same folder, `fsync`, then `rename` into place. Never write in place.
4. After writing, wait for the change to apply (poll the generated state or the log line) with a 30 s timeout, then report success or failure to the page (Sonner toast via broadcast / live props).
5. Parse files with a real parser that preserves comments and lines the dashboard doesn't own.

---

## 3. Security requirements

- Secrets never reach logs: use `laravel::hash::Password` for form fields, `#[serde(skip)]` on hashes and encrypted fields, and never log job payloads that carry a password.
- **Shown once:** sender SMTP passwords, API keys, new mailbox passwords, recovery codes. Store only hashes:
  - mailbox and sender SMTP passwords: SHA512-CRYPT in `postfix-accounts.cf`;
  - API keys: SHA-256 in our DB, shown as prefix + last 4 (`msk_live_…r2Fz`);
  - dashboard passwords: bcrypt (framework default).
- When a job needs a plaintext password (e.g. to create the Radicale calendar as the new user), pass it encrypted in the job payload and drop it after use.
- Rate limits:
  - dashboard login: `rate_limit` with `Limit::per_minute(5)` keyed on email + IP (as in the Laravel Rust auth docs);
  - two-step codes: the crate's bucket;
  - sending API: per-sender per-hour and per-day limits, checked before queueing;
  - SMTP per-sender limits: Rspamd ratelimit module (**verify** per-user config).
- **Roles:**
  - **Admin:** everything.
  - **Domain owner:** only their assigned domains. Enforce in every input struct's `authorize` and every query, not just the menu. Another domain → 403.
- Two-step sign-in required for admins.
- Dashboard accounts are separate from mailbox logins.
- Audit log for:
  - mailbox create, delete and suspend;
  - password reset;
  - export;
  - key rotate and revoke;
  - role change;
  - every invite auto-added to a calendar.
- **Mail export:** the mailbox owner is emailed whenever an export is made. Download links are single-use and expire in 24 h, and the file is deleted afterwards.
- Allowed From addresses per sender are enforced over SMTP (DMS `SPOOF_PROTECTION` + login maps, **verify**) and over the API.

---

## 4. Calendars and meeting invites

- Radicale auth type `imap`, pointed at DMS's Dovecot, so calendar logins = mailbox logins with no password sync.
- Creating a mailbox also creates `Personal` (calendar) and `Contacts` (address book) via MKCALENDAR/MKCOL as that user.
- Sharing = lines in Radicale's rights file (**verify** whether Radicale reloads it without a restart).
- **Invites must appear in every client automatically:**
  1. A global Sieve script in DMS pipes copies of messages carrying `text/calendar` to a small script (config files only, no exec; **verify** DMS's sieve pipe/extprograms setup).
  2. The script POSTs to a private dashboard endpoint, which queues a job.
  3. The job checks: passed spam filter, DKIM pass, recipient is a listed ATTENDEE. Aliases fan out to each mailbox.
  4. It writes the event into that person's Personal calendar as tentative.
  5. `METHOD:REQUEST` with the same UID updates the event; `METHOD:CANCEL` removes it.
  6. **Replies:** when a user's PARTSTAT changes on the event (accepted in any app, from mail or calendar), the server emails the iMIP reply to the organiser, because Radicale does not do CalDAV scheduling.
- **Device setup:**
  - signed `.mobileconfig` for iOS/macOS (server + username, never the password), single-use QR link valid 30 min;
  - Thunderbird and DAVx5 instructions as in the design.

---

## 5. Sending (apps and websites)

- A **sender** = one app. It is a send-only DMS account (e.g. `contact-form@harare-bakehouse.com`, receive restricted) plus an API key.
- SMTP: `mail.chiteshe.co.zw`, 587 STARTTLS or 465 TLS.
- `POST /api/v1/emails`, Bearer key:
  1. check the key hash;
  2. check the rate limit;
  3. check From is allowed;
  4. queue the job, respond `202 {"id":"em_…","status":"queued"}`;
  5. the job submits via 587 with the sender's own login, so it is DKIM-signed and logged like SMTP mail.
- Code samples on the page: Laravel `.env`, Node (Nodemailer), Python (`smtplib`), PHP (PHPMailer), curl. Samples read secrets from env vars.
- Send test email shows the real result (server reply, DKIM/SPF/DMARC).
- Warn when the sender's domain fails SPF/DKIM/DMARC or the server IP has no PTR.

---

## 6. Screens

Each screen file is a self-contained HTML mock with **exact** styles (inline) and sample data in its
`renderVals()` script. Build the React/shadcn version to match the layout, spacing, copy and states.
`{{name}}` placeholders are bound to values in the script at the bottom of each file. Ignore
`support.js`, `<x-dc>`, `<sc-for>`, `<sc-if>`: they are the mock tool's runtime (`sc-for` = map,
`sc-if` = conditional).

| # | Screen | Route (suggested) | Design file |
|---|---|---|---|
| 1 | Sign in, two-step code, two-step setup, recovery codes | `/login`, `/two-factor`, `/settings/two-factor` | `Auth.dc.html` |
| 2 | Overview | `/` | `Overview.dc.html` |
| 3 | Domains list | `/domains` | `Main.dc.html` |
| 4 | Add domain, step 1 (name, live validation, catch-all) | `/domains/new` | `AddDomain.dc.html` (`startStep` 1) |
| 5 | Add domain, step 2 (DNS records, copy, copy all, zone file) | `/domains/new/{d}/records` | `DnsRecords.dc.html` |
| 6 | Add domain, step 3 (verify, live status, expected vs found, retry timer) | `/domains/new/{d}/verify` | `AddDomain.dc.html` (`startStep` 3) |
| 7 | Add domain, step 4 (first mailbox) | `/domains/new/{d}/mailbox` | `AddDomain.dc.html` (`startStep` 4) |
| 8 | Domain detail (health, DKIM rotation, DMARC reports, tabs, delivery) | `/domains/{d}` | `DomainDetail.dc.html` |
| 9 | Mailboxes (+ New mailbox sheet, row menu, Export mail dialog, Delete confirm) | `/mailboxes` | `Mailboxes.dc.html` |
| 10 | Mailbox dialogs: reset password, change quota, suspend | dialogs on `/mailboxes` | `Dialogs.dc.html` |
| 11 | Aliases (+ New alias dialog) | `/aliases` | `Aliases.dc.html` |
| 12 | Alias delete confirm | dialog | `Dialogs.dc.html` |
| 13 | Sending (senders, shown-once credentials, code tabs, test, limits, recent sends, New sender sheet) | `/sending`, `/sending/{id}` | `Sending.dc.html` |
| 14 | Sender rotate keys, revoke | dialogs | `Dialogs.dc.html` |
| 15 | Calendars (shared calendars, permissions, device setup, invites log) | `/calendars` | `Calendars.dc.html` |
| 16 | Logs (search, filters, expandable rows, CSV export, empty state) | `/logs` | `Logs.dc.html` |
| 17 | Settings: people and roles, exports, server | `/settings/*` | `Settings.dc.html` |
| 18 | Command palette (Ctrl K) | global | `Dialogs.dc.html` |
| 19 | Domain-owner view (reduced sidebar, fixed to own domains) | same routes, filtered | `Dialogs.dc.html` |
| 20 | Loading, empty, error, toasts, inline form errors | everywhere | `States.dc.html` |
| — | Type, colour, density rules | — | `Direction.dc.html` + `tokens.css` |

### Layout rules that apply to every page

- Sidebar 232 px, **sticky** (`position: sticky; top: 0; height: 100vh`) at ≥ 900 px wide. On narrow screens it stacks above the content.
- Content max width 1160 px (forms 920 px), padding 28px 32px.
- Desktop-first, works at phone width: tables scroll horizontally in their card.
- Dark and light mode (`tokens.css`).
- **Colour only for status.** Every status also has a distinct icon (tick, triangle, cross) and text.
- Monospace (IBM Plex Mono) for every address, DNS value, key, ID and number column.
- No gradients, no emoji, no filler stats, no lorem ipsum.
- Errors show the real message, cause, fix and a request ID.
- Skeletons appear only after 300 ms.

---

## 7. Data model (starting point)

- `users` (dashboard): name, email, password, role (`admin|domain_owner`), two-factor columns from the crate.
- `domain_user` (owner ↔ domain).
- `domains`: name, catch_all, quota_gb, created_by.
- `dns_checks`: domain, record, status (`found|pending|mismatch`), expected, actual, resolver, checked_at; keep history.
- `dkim_keys`: domain, selector, bits, status (`active|publishing|retiring|retired`), created_at, activated_at, retire_at.
- `mailboxes`: address, display_name, quota, status, suspended_hash (encrypted), last_login_at, last_client.
- `aliases`, `alias_destinations`.
- `senders`: domain, name, smtp_login, api_key_hash, api_key_last4, limit_hour, limit_day, revoked_at.
- `sender_from_addresses`.
- `send_events` (from logs + API).
- `mail_log_entries`: grouped by queue ID, kept 30 days, indexed for search.
- `calendar_shares`.
- `invite_events`.
- `exports`: mailbox, format, folders, status, size, sha256, expires_at, downloaded_at.
- `audit_log`.

---

## 8. Things to verify before relying on them

1. Which Rspamd DKIM files DMS's change detector watches (and whether keys reload without a restart).
2. Whether `postfix-send-access.cf` / `postfix-receive-access.cf` changes are applied without a restart.
3. Whether Radicale reloads its rights file without a restart.
4. DMS Sieve pipe setup for the global invite script.
5. Rspamd per-user rate limits for SMTP senders; DMS `SPOOF_PROTECTION` with per-sender From lists.
6. `laravel-two-factor-rust`: read the source, pin the commit.
7. Laravel Rust APIs for running background jobs, broadcasting/live props and file storage: check the bundled docs for the pinned version.

## 9. Suggested build order

1. Project setup, Postgres, auth + two-step, roles, layout shell (sticky sidebar, dark/light, Ctrl K).
2. Config-file layer + the single mail-server job worker (allowlist, temp+rename, wait-for-apply), with tests against fixture files.
3. Domains: list, add wizard, DNS generation + checks, domain detail, DKIM rotation.
4. Mailboxes + aliases (+ Radicale calendar creation).
5. Logs parser and Logs page; Overview.
6. Sending: senders, SMTP accounts, API endpoint, test send, limits.
7. Calendars: sharing, device setup, invite pipeline and replies.
8. Mail export; Settings; every loading/empty/error state.
