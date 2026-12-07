# Stamba: build plan

Working plan for turning `HANDOFF.md` into a running app. `HANDOFF.md` says *what* to build;
this file says *in what order, in which files, and how we know each step is done*. Update the
checkboxes and the "Decisions" log as work lands.

Starting point (4 Dec 2026): a fresh `laravel new --rust` scaffold. `laravel-rust 0.2.0` in
`Cargo.lock`, only the `users`, `cache` and `jobs` migrations, one `Welcome` page, no shadcn yet.
Framework docs for this exact version are in
`~/.cargo/registry/src/index.crates.io-*/laravel-rust-0.2.0/docs/` (or run
`.agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh`).

---

## 0. Open decisions (answer before the phase that needs them)

| # | Question | Why it matters | Default if unanswered |
|---|---|---|---|
| D1 | **Live updates in production.** The 0.2.0 docs say the bundled Reverb server (`reverb:start`) is for local development (one process, in-memory) and production should use Laravel Cloud's managed Reverb. We self-host on Dokploy; Valkey does not change this (it stores data, it does not hold browser WebSockets). | The "wait for apply, then toast" flow (HANDOFF §2.4) needs a way to tell the page. | Phase 2 ships with **polling** (`job_runs` row + Inertia partial reload every 1 s while a job is pending). Revisit broadcasting later: a single-replica `reverb:start` container behind Dokploy may be acceptable for one admin and a few owners. |
| D2 | Outgoing mail for the dashboard itself (export notices, iMIP replies, invites to people). | Needs SMTP credentials of a system mailbox. | A send-only DMS account `dashboard@chiteshe.co.zw`, created by hand once. |
| D3 | Where export archives live while waiting for download. | 24 h single-use files can be large. | Local disk under `storage/app/exports/` on its own Dokploy volume. |
| D4 | ~~Drop `redis` and `sqs`?~~ **Decided 2026-12-04:** keep `redis` (used for Valkey), drop `sqs`. | | |

## 1. Environment and verification spikes

These answer HANDOFF §8. Each spike is a small experiment against a **local DMS container**
(same image tag as production) with a throwaway config volume, and its result goes into the
Decisions log at the bottom. Nothing in Phase 2+ that depends on a spike is built until it is
answered.

- [x] **Local lab:** `compose.lab.yml` (not deployed): DMS **17.0.0** (pin the same tag in production),
      host folders `./lab/dms/{config,mail-data,mail-logs,mail-state}` mounted like production.
      Run it on the **plain Docker engine** (`docker --context default ...`), never Docker Desktop:
      Desktop copies shared folders into its VM late, so DMS saw stale files. Radicale joins for S3.
- [x] S1 Rspamd DKIM (2026-12-04): every file under `config/rspamd/` is hashed; a change reloads
      Rspamd. `override.d/dkim_signing.conf` (written once, by DMS's `setup config dkim`) uses the
      path template `rspamd/dkim/$domain-$selector.private` plus `rspamd/dkim_selectors.map`
      (`<domain> <selector>`, default selector `mail`). So **new domain = write one key file**;
      **rotate = new key file with a new selector + map line**. Both signed within ~3 s, no restart.
      Keys must be readable by `_rspamd` (uid 112 / gid 114 in 17.0.0): one-time setup makes
      `rspamd/` and `rspamd/dkim/` group 114, mode 2775; the dashboard runs with supplementary group
      114 and writes keys 0640. DMS never re-chowns these at start-up (only its own tool does).
- [x] S2 (2026-12-04): both files are wired into Postfix **only if they exist at container
      start** (create them empty during setup). They are *not* watched, and Postfix reads them
      only on reload, so after editing one we also rewrite a comment line
      (`# managed-by: stamba revision N`) in the watched `postfix-virtual.cf` to force a reload.
      `REJECT <text>` works for both; the text is what the sender sees.
      **Login lock:** a third field on the account line, `user|hash|nologin=y reason=...`, makes
      Dovecot refuse IMAP/POP (`[CONTACTADMIN] <reason>`; spaces in the reason must be avoided).
      It does **not** stop SMTP sending, so "suspend login" = `nologin` + a send-access REJECT.
- [x] S3 (2026-12-04, Radicale 3.5.10 in the lab): `auth type = imap` against DMS's Dovecot
      works; MKCALENDAR/MKCOL as the user give 201, a repeat gives 409, another user's
      collections 403. **The rights file is read only at start-up** (`rights/from_file.py` loads
      it in `__init__`), edited or atomically replaced. Sharing (Phase 7) therefore needs either
      a Radicale restart or a small rights plugin that re-reads the file when its mtime changes.
- [x] S4 (2026-12-05, DMS 17): yes. DMS already enables `vnd.dovecot.pipe` and copies
      `before.dovecot.sieve` (global, runs for every delivery) and `sieve-pipe/*` from its config
      folder at container creation. The script runs once per mailbox after alias expansion (an
      invite to `team@` reached each mailbox behind it). `python3` and `curl` are in the image.
      Rspamd adds no headers to mail from private addresses (`skip_local`), and headers can be
      forged anyway, so the verdict comes from our mail log by queue ID.
- [x] S5 (2026-12-04, lab, DMS 17 / Rspamd 4.1.5 / Postfix 3.10):
      **From addresses:** with `SPOOF_PROTECTION=1`, submission runs
      `reject_authenticated_sender_login_mismatch` against `smtpd_sender_login_maps`. A
      `postfix-main.cf` override appends `texthash:/tmp/docker-mailserver/stamba-sender-logins.cf`
      (`hello@x  contact-form@x`) to DMS's union. Allowed From went through; another From got
      `553 5.7.1 <other@x>: Sender address rejected: not owned by user`. Aliases were not used:
      an alias would also deliver replies to the send-only account.
      **Limits:** Rspamd `ratelimit` rules in `rspamd/override.d/ratelimit.conf`, one per sender
      and window, `selector = "user.lower.in('login')"`. DMS's `settings.conf` disables every
      check for signed-in users except DKIM, so `override.d/settings.conf` re-enables
      `RATELIMIT_CHECK`/`RATELIMIT_UPDATE` (DKIM signing still happens). Over the limit:
      `4.7.1 Ratelimit "<rule>" exceeded` (temporary, so apps retry).
      **Applying:** DMS watches every file under `rspamd/` and then reloads Rspamd *and*
      Postfix; it does not watch `stamba-sender-logins.cf`, so `ratelimit.conf` carries a
      revision line that changes with the login map: one write reloads both. Rspamd's
      `override.d` is created by root: the dashboard needs it group-writable (deploy notes).
- [x] S6 `laravel-two-factor-rust`: source read (2026-12-04). Tag `v0.2.0` = `20658fe`. Upstream
      needs `laravel-rust 0.1.x`, so it is **vendored** in `vendor/laravel-two-factor-rust/` with
      only the framework version changed (see its `VENDORED.md`); 41 upstream tests pass on 0.2.0.
      It stores nothing itself: we add the columns (encrypted secret, encrypted recovery codes,
      confirmed-at). Used recovery codes are replaced by a fresh one, so show the list again after use.
- [x] S7 Laravel Rust 0.2.0: APIs confirmed in the bundled docs as each phase used them.
- [x] S8 (2026-12-04): DMS polls every 2 s and applies in ~0.1 s. Its own log is inside the
      container (not visible to us); the visible signal is in the mounted `mail-logs/mail.log`:
      `postfix/master[..]: reload` then `dovecot: master: Warning: SIGHUP received`, timestamped
      after our write. Every change reloads both, so one signal fits all operations. Two writes
      300 ms apart were both applied (2-7 s end to end). Its lock file
      (`config/check-for-changes.sh.lock`) lives too briefly to poll for.

**Framework APIs we rely on (S7), with the doc to read:**

| Need | Doc |
|---|---|
| One-at-a-time worker for mail-server jobs: dedicated queue `mailserver`, run by exactly one `queue:work --queue=mailserver --concurrency=1` process; the general worker runs `--queue=default` only | `queues.md` → Worker options |
| Encrypted model columns (`suspended_hash`, 2FA secret) and encrypted job payloads | `encryption.md` |
| `Password` / `PasswordHash` types (redacted `Debug`) | `hashing.md` |
| Login throttle `Limit::per_minute(5)` keyed on email + IP; API per-sender limits | `rate-limiting.md` |
| Policies + input `authorize` for domain scoping | `authorization.md`, `validation.md` |
| Deferred / lazy props for slow panels (DNS, queue size) | `inertia.md` |
| Scheduled DNS checks, log ingestion, export cleanup | `scheduling.md` |
| Export files, temporary download URLs | `filesystem.md` |
| Sending as a sender over 587 with its own login | `mail.md` (if it can't take per-message SMTP credentials, use `lettre` directly in the job) |

## 2. Phases

Each phase ends with: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test`, `npm run types:check`, `npm run check`, and a short plain-language note to the
owner explaining what the layer does (HANDOFF: "the owner wants to learn the process").

### Phase 1: foundation, auth, layout

Goal: an admin can sign in with password + two-step code and see an empty shell that matches
`Direction.dc.html` / `tokens.css`.

- [x] `Cargo.toml`: pin `laravel-rust = "=0.2.0"`, apply D4, add `[lints]` (clippy pedantic,
      `unwrap_used`, `unsafe_code = "forbid"`); strict clippy passes.
- [x] Git repo initialised, `Cargo.lock` committed. Two-factor crate added (S6) and its
      `TwoFactorServiceProvider` registered in `src/app.rs`.
- [x] `.env`: Postgres; Valkey via the `redis` feature: `QUEUE_CONNECTION=redis`,
      `CACHE_STORE=redis`, `SESSION_DRIVER=redis`. Queue on Valkey DB 0, cache on DB 1 (the
      framework's default split, so flushing the cache never deletes queued jobs). Don't put a DB
      number in `REDIS_URL` (both connections would share it); use host/port/password variables.
- [x] Dev Valkey: `compose.dev.yml` (password, AOF, `noeviction`, `127.0.0.1:6379`); `.env`
      switched to the redis drivers; `laravel-rust` pinned to `=0.2.0` without `sqs` (2026-12-04).
- [x] Dev Postgres 18 in `compose.dev.yml` on `127.0.0.1:5442`, database `stamba`;
      migrations run, `cargo test` green (2026-12-04).
- [x] Migrations: `role` on `users` (default `domain_owner`), `domains`, `domain_user`,
      `audit_logs` (2026-12-04).
- [x] Two-factor columns on `users`: encrypted secret, encrypted recovery codes, confirmed-at.
- [x] `src/models/user.rs`: `Role` enum, `is_admin()`, `domains` relationship, `admin()` factory state.
- [x] `src/models/domain.rs`: `Domain`, `DomainPolicy` (admin all; owner view/update own only;
      owner cannot create/delete), factory. Tests in `tests/domain_policy.rs`.
- [x] `src/models/audit_log.rs`: `AuditLog` + `AuditAction` enum.
- [x] Audit entries: `AuditLog::record` in `src/models/audit_log.rs` (no separate actions module).
- [x] Auth handlers: `/login` (5 wrong passwords per email+IP, tries-left message), `/two-factor`
      (code or recovery code; password alone never signs in), `/settings/two-factor` (QR + key,
      8 recovery codes shown once), `/logout`. `require_two_factor` middleware sends admins to setup.
- [x] `users:create <email> <name> [--admin]` console command for the first admin (no sign-up page).
- [x] "Forgot password?" (Phase 8): the framework's one-use, 60-minute token, emailed from the
      dashboard mailbox in a background task so known and unknown addresses answer alike. A reset
      never signs in, so two-step still applies. Without the dashboard mailbox, admins copy a reset
      link from Settings › People (audited).
- [x] Settings page to turn two-step off / regenerate recovery codes (Phase 8). Both need a
      current code; for admins "turn off" is "Move to a new phone" (straight back to setup). Admins
      can reset someone else's two-step from People (audited). Existing sessions are not ended.
- [x] Domain-scoping: no `DomainScope` type; each list query uses `user.domains()` for owners and
      policies return 403 for another owner's domain (tested per resource).
- [x] Frontend: shadcn/ui in `resources/js/components/ui` (button, input, label, checkbox, card,
      alert, separator), `tokens.css` in `resources/css/app.css`, IBM Plex self-hosted via @fontsource.
- [x] Dark/light: follows the computer by default; user menu or Ctrl K switches it (stored in the browser).
- [x] `AppLayout`: 232 px sticky sidebar (≥ 900 px), stacked on narrow; reduced sidebar for
      domain owners (their domains, no server details); Ctrl K palette (pages + actions); Sonner
      toaster fed by `inertia::flash("toast", ..)`; user menu (two-step, theme, sign out).
      Unbuilt sections show greyed out with "Not built yet". Server name/IP from `MAILSERVER_*` env.
- [x] 300 ms-delayed skeleton and error panel with request ID: done in Phase 8 (States).
- [x] Pages: `Auth/Login`, `Auth/TwoFactorChallenge`, `Settings/TwoFactor`, placeholder `Overview`.
      Checked end to end in a browser (2026-12-04).
- [x] Tests (`tests/sign_in.rs`, `tests/two_factor_setup.rs`, `tests/create_user_command.rs`):
      throttle after 5 tries, admin sent to setup, code and recovery code (once), remember-me cookie.
- [x] 403 tests on another domain's routes: in `tests/domains.rs`, `mailboxes.rs`, `aliases.rs`, `senders.rs` and others.

### Phase 2: config-file layer and the mail-server worker

Goal: the only code path that touches DMS files, proven against fixtures before any UI uses it.
No `docker exec`, no Docker socket.

- [x] `src/mailserver/` (no framework types; 43 unit tests against `tests/fixtures/dms/`):
  - `address.rs`: `Address` / `Domain` newtypes, lower-cased; refuse `|`, `:`, `,` and spaces so
    a value can never break a DMS line.
  - `paths.rs`: `ConfigDir` with every file we write (accounts, aliases, quotas, both access
    files, DKIM key + selector map).
  - `files/`: one generic line-keeping `ConfigFile<E>`: comments, blank lines and lines it can't
    parse survive byte-for-byte; an edit rewrites only its line. `accounts`, `aliases`
    (`postfix-virtual.cf`, incl. the S2 revision comment), `quotas`, `access`.
  - `atomic.rs`: temp file beside the target → fsync → rename → fsync folder; mode kept;
    previous contents in `.<name>.stamba-bak`. Owner is not changed (we never run as root).
  - `crypt.rs`: SHA512-CRYPT with a **12-byte salt (16 characters)**: crypt(3) in Dovecot reads
    only 16, and a longer salt silently never matches (found by the lab test).
  - `ops.rs`: the allow-list `MailOp` (create / password / delete / quota / lock / unlock /
    send access / receive access / put alias / delete alias). `LockLogin` = `nologin` + a send
    REJECT; `UnlockLogin` lifts only its own send rule. DKIM ops move to Phase 3 (paths ready).
  - `apply.rs`: wait for the S8 reload lines after the write; clock and log source are traits.
- [x] `src/jobs/mailserver.rs`: `MailServerJob { run: JobRun, op: MailOp }` on queue
      `mailserver`, file work in `spawn_blocking`. Passwords are **hashed before dispatch**, so no
      plaintext ever reaches Valkey; `PasswordHash` and `Password` print redacted.
- [x] `job_runs` table + `JobRun` model: `queued → applying → done | failed` with the error text.
- [x] `npm run dev` starts a second worker: `queue:work --queue=mailserver --concurrency=1`.
      Dokploy needs the same as its own process (Phase 8).
- [x] Tests: round trips, single-line edits, failed write keeps the original, Dovecot-made hash
      verifies, apply timeout fails the run, missing settings fail the run clearly.
- [x] Lab check: `cargo test --test lab_mailserver -- --ignored` creates a mailbox through the job,
      logs in over IMAP, locks, unlocks and deletes it against DMS 17.0.0 (passes, ~10 s).

### Phase 3: domains

Screens 3–8: `Main`, `AddDomain` (steps 1, 3, 4), `DnsRecords`, `DomainDetail`.

- [x] Slice 1 (2026-12-04): domains list (owners see only theirs), add step 1, DNS records step
      with Copy / Copy all / zone file, placeholder domain page. Owners get 403 on other domains.
- [x] `dkim_keys` table: public key plus the private key **encrypted** (`Encrypted<String>`), so
      the key can be rewritten if DMS loses it. `PutDkimKey` is queued without the key; the worker
      loads it just before writing (0640, no backup copy). Lab test: key file + selector map +
      reload confirmed, then removed.
- [x] `dns_checks` table, one row per record per check, history kept; `domains.dns_host`.
- [x] `src/dns/`: record generator (MX, SPF, DKIM, DMARC, autoconfig, autodiscover, CalDAV and
      CardDAV SRV when `MAILSERVER_DAV_HOSTNAME` is set) and BIND zone file (TXT split at 255).
- [x] Slice 2 (2026-12-04): DNS checker (`hickory-resolver`) behind the `Dns` contract (faked in
      tests). Asks the domain's own nameservers (counts as found), then 1.1.1.1 and 8.8.8.8 only
      to warn about stale caches. Plain-language hints: other MX, two SPF records, cut DKIM key,
      doubled DMARC domain, proxied CNAME. Verify step rechecks every 30 s; Continue needs MX,
      SPF and DKIM. Step 1 shows DNS host and current mail provider while typing.
- [x] Slice 3 (2026-12-04): `RecheckDns` job every 15 minutes (`npm run dev` now runs `schedule:work`) and "Recheck all".
- [x] DKIM: RSA 2048 via the `rsa` crate, generated off the request threads; selector `mail`.
- [x] DKIM rotation `publishing → active → retiring → retired` (`src/dkim_rotation.rs`): new
      selector `mailYYYYMMDD`, written but not signing; signs once the domain's nameservers,
      1.1.1.1 and 8.8.8.8 all serve it; old key removed 7 days later and its private key wiped.
      Owners may rotate their own domain; cancel only before the new key signs.
- [x] Handlers: `domains` (index/show/create/store/destroy), `domains::records`,
      `domains::zone_file`, `domains::verify`, `domains::dns_checks`, `domains::dkim_keys`,
      `domain_lookup`, `dns_rechecks`. Domain page: health, DKIM card, delete (type the name).
- [x] Phase 4: deleting a domain is refused while it has mailboxes; its aliases go with it.
- [x] Catch-all (an outside address, or a mailbox on another domain here) is an alias row with
      no local part. "Deliver to the first mailbox" became: set it from Aliases after step 4.
- [ ] DMARC aggregate reports: parse XML from a reports mailbox (read-only Maildir) — can slip
      to Phase 5 if time is short.

### Phase 4: mailboxes and aliases (+ calendars created)

Screens 9–12.

- [x] Table `mailboxes` (domain, local part, unique address, display name, quota, status, last
      login/client). No `suspended_hash`: suspend uses S2's nologin + REJECT (slice C), so the
      hash never has to be stored here.
- [x] Slice B: tables `aliases` (catch-all = no local part, address `@domain`) and
      `alias_destinations`; `domains.catch_all` moved into them by migration. Aliases page
      (domain filter, Forwards outside / Catch-all chips, search, new/edit sheet, delete).
      Destinations on a domain here must be mailboxes; outside ones are marked. An address is
      either a mailbox or an alias, never both. Deleting a mailbox is refused while an alias
      forwards only to it, and drops it from aliases that have other destinations.
      Add-domain step 4: first mailbox plus `postmaster@` and `abuse@` aliases to it. Shared
      rules live in `src/addresses.rs`.
- [x] Slice A: Mailboxes table (domain filter, Suspended / Never signed in chips, search),
      New mailbox sheet (5-word EFF passphrase from `POST /password-suggestions`, JSON so it
      never sits in page history; quota presets within the domain's unallocated plan),
      delete (type the address). Created and deleted are audited; hash computed in the
      request, plaintext never queued or stored. Row status comes from the latest JobRun.
- [x] Slice C: reset password, change storage limit (within its own quota plus the domain's
      unallocated), suspend (optional reason) / enable, each audited. Suspend = S2's `nologin`
      + send REJECT: sign-in and sending stop, **mail keeps arriving** (the design said
      receiving stops and mail bounces after 5 days; a receive REJECT would bounce at once and
      a 4xx deferral is untested, so mail is kept instead). A new password keeps a suspension.
      Open IMAP sessions aren't kicked on reset (no doveadm from the worker); apps re-ask on
      their next connection.
- [x] Slice D: `SetUpCalendars` (default queue, first try after 15 s, 6 tries with backoff up to
      5 min) creates `personal` (MKCALENDAR) and `contacts` (MKCOL) as the new user. The
      password travels sealed with the app key (`SealedPassword`, redacted `Debug`) and only
      this job opens it. 409/405 count as done, 401 retries (DMS not reloaded yet). It shares the
      mailbox's job-run subject, so the row says "Setting up" / "Not applied: Calendar not
      created: …". A password reset runs it again, which backfills older mailboxes.
      `RADICALE_URL` configures it; lab test `a_new_mailbox_signs_in_to_radicale…` passes.
- [x] Deleting a mailbox removes its calendars (2026-12-06, Phase 7 slice D): `RetireCalendars`
      (a minute after the delete, once DMS has dropped the login) moves
      `collection-root/<address>/` to `collections/.stamba-deleted/<unix time>-<address>/` under
      Radicale's lock, so a mailbox made later with the address starts empty; its shared
      calendars go too (shares cascade, `SyncCalendarSharing` drops the links and rules).
      `PurgeDeletedCalendars` deletes them after 30 days; until then an admin can move a folder
      back by hand. The delete dialog says so. Proven in the lab through the UI.
      Note: DMS keeps the deleted mailbox's mail on disk; a mailbox made later with the same
      address would get it back. Not handled yet (the dashboard has no write access to mail).
- [x] Aliases: many destinations, delete confirm. Fan-out for invites is Phase 7.
- [x] Tests: domain owner can't touch another domain's mailbox; the plaintext is not in the
      queued job, job runs, audit log or mailbox rows. The framework has no log capture in
      tests; `Password` redacts itself in `Debug`, which is what tracing would print.
- [x] Tests: suspend → enable queues lock then unlock and clears the reason; the file-level
      round trip and "new password keeps the lock" are unit tests in `ops.rs`.

### Phase 5: logs and overview

Screens 2 and 16.

- [x] `src/maillog/`: `postfix` (message started, subject, queued, each delivery attempt,
      refused at RCPT, milter-rejected), `rspamd` (action, score, SPF/DKIM/DMARC), `dovecot`
      (sign-ins and failed sign-ins). Fixtures in `tests/fixtures/` are real lab lines from test
      traffic (delivered, unknown user, GTUBE spam, bounce, signed-in submission).
- [x] Subjects: Postfix doesn't log them by default. `deploy/dms/` adds a `header_checks`
      INFO rule; DMS applies `postfix-main.cf` only when the container is **recreated**.
- [x] Tail: `maillog::tail::read_new` remembers inode + offset in `log_cursors`, finishes
      `mail.log.1` after a rotation, restarts on truncation, reads at most the last 20 MB on
      its first run. `ReadMailLog` runs every minute (`without_overlapping`).
- [x] Last sign-in: successful Dovecot IMAP/POP3 logins set `mailboxes.last_login_at` and
      `last_client` ("IMAP from <ip>"; the log names no app). Radicale's IMAP checks count too,
      since they are the user's calendar app signing in.
- [x] Ingestion into `mail_messages` (one row per queue ID; refused-at-RCPT rows have none) +
      `mail_deliveries` (one per recipient, latest status, attempt count) + `failed_logins`,
      in one transaction with the cursor. Queue IDs match within 6 days (Postfix reuses them).
      `rspamd.log` is read after `mail.log`. `PruneMailLog` daily drops rows over 30 days.
- [x] Logs page (`/logs`): one row per recipient; search (address, subject, queue ID),
      Domain, Period (24 h / 7 d / 30 d), In/Out, status; filters live in the URL and bad values
      fall back to defaults. Expanded row: queue ID, server reply, attempts, received from,
      handed to, signed in as, SPF/DKIM/DMARC, spam score, size. Newest 200 on the page;
      `/logs/export` gives the same filters as CSV (formula-looking cells defused). Owners see
      only mail to or from their domains. Polls every 30 s; the footer says "every minute"
      (the design's "every 10 s" would be untrue with a per-minute job).
- [x] Overview (`/`): stat row (domains + DNS problems, mailboxes + suspended, storage
      allocated of domain plans, mail queue, sent/bounced last 24 h); domains with DNS problems
      (a required record missing, or any record wrong; optional ones pending don't count);
      failed sign-ins last 24 h grouped by account + IP with the outcome (signed in later /
      still failing / no such mailbox); deferred queue list; server facts for admins (host,
      IP, last applied change, failed changes). Owners see their domains only.
      Deviations: the queue is **deferred deliveries from the logs**, not spool files (no
      mail-state mount; mail in active delivery isn't counted). Not shown yet, because nothing
      measures them: disk use, TLS expiry, blocklists, reverse DNS, fail2ban "Blocked".

### Phase 6: sending

Screens 13–14.

- [x] Tables: `senders`, `sender_from_addresses` (`send_events` comes with the API).
- [x] New sender sheet: creates a send-only DMS account (receive restricted) + API key
      `msk_live_…` (SHA-256 stored, shown once, last 4 kept). Rotate / revoke dialogs.
      (2026-12-04) Login made from the name (`website-contact-form@domain`, numbered when
      taken, and refused for new mailboxes and aliases). SMTP password: 5 groups of 4 with no
      look-alike characters. Rotate replaces both the password and the key; revoke deletes
      the DMS account but keeps the row so Logs can still name the app. From addresses must
      be on the sender's domain (DKIM, DMARC alignment). Daily limit defaults to 10× hourly.
      Detail page: one-time credentials, connection facts, limits and From editor, last 20
      sends from Logs. Verified in the lab: allowed From 250, other From 553, mail to the
      login 554 "This address only sends mail", old password 535 after rotate and revoke.
- [x] `POST /api/v1/emails`: Bearer key → rate limit (per hour + per day) → From allowed →
      queue → `202 {"id":"em_…","status":"queued"}`. Job submits on 587 with the sender's login.
      (2026-12-04) Body: `from` (`Name <addr>` allowed), `to`, `cc`, `bcc`, `reply_to`,
      `subject`, `text` and/or `html`; at most 50 recipients and 1 MB per body; line breaks in
      the subject or name are refused. Order of checks: key 401, body 422, limits 429 (with
      Retry-After; a refused request doesn't count), From 422. Each email is a `send_events`
      row (queued → submitted with Postfix's queue ID, or retrying → failed); the Message-ID is
      `<em_…@domain>`. Submission uses `mail-send` (user approved the crate); 4xx and failed
      sign-ins retry (1, 5, 15, 30, 60 min), 5xx is final.
      **Deviation:** HANDOFF stores only hashes, but submitting as the sender needs the
      password, so `senders.smtp_password` keeps it encrypted with the app key (like DKIM
      private keys). The page now says so. Senders created before this have none until their
      keys are rotated. Verified in the lab: 202, Postfix logged `sasl_username` = the sender
      and the subject, wrong From 422, revoked key 401.
- [x] SMTP-side limits and From enforcement per S5: `SyncSenders` rewrites
      `stamba-sender-logins.cf` and `rspamd/override.d/ratelimit.conf` from the database when
      the job runs (rules are never queued, so an old job can't undo a newer change). Found in
      the lab: submitted mail skipped the Subject logging rule (DMS's `sender-cleanup` has its
      own `header_checks`); fixed with `deploy/dms/postfix-master.cf`.
- [x] Code sample tabs (Laravel `.env`, Nodemailer, smtplib, PHPMailer, curl) reading env vars
      (`STAMBA_SMTP_PASSWORD`, `STAMBA_API_KEY`). The curl sample was copied from the page and
      run against the lab as is.
- [x] Send test email (2026-12-04): submitted on the spot as the sender (15 s timeout,
      5 a minute), recorded as a `send_events` row with `via = test`; the page shows our
      server's reply and time, then polls until Logs has the delivery result and Rspamd's
      checks. Recent sends gain a Via column (SMTP / API / test, matched by queue ID).
      **Deviation:** the design's "DKIM pass · SPF pass · DMARC pass" is the *receiving*
      server's verdict, which we can't see; we show what our side knows (DKIM signed or not,
      delivery reply) and the domain's DNS health above. PTR warnings wait for the server
      checks (no PTR data yet).
- [x] Tests: wrong key 401, over limit 429, disallowed From 422, revoked key 401
      (`tests/send_api.rs`, plus the worker's retry and give-up paths).

### Phase 7: calendars and invites

Screen 15. Depends on S3, S4.

- [x] Radicale `auth type = imap` against DMS Dovecot: proven in the lab (`compose.lab.yml`,
      port 143 without TLS). Production config in `deploy/radicale/README.md` (2026-12-06):
      993 with TLS to the certificate's name, which a network alias points at the DMS
      container (Radicale's `ssl.create_default_context()` checks the host name, so
      `mailserver:993` would fail); exempt Radicale's subnet from DMS fail2ban, since every
      calendar login comes from Radicale's address. TLS itself is not lab-tested: the lab DMS
      has no certificate.
- [x] Rights reload (2026-12-05): `deploy/radicale/stamba_rights.py`, Radicale's `from_file`
      backend re-reading the file when its inode, mtime or size changes; a broken file is
      logged and the last good rules kept. Proven in the lab without restarts.
- [x] Calendars page, setup part (`/calendars`): pick a mailbox; server, username, CalDAV and
      CardDAV URLs with copy buttons; what they'll see (Personal, Contacts, or why they're
      missing: failed job, or a mailbox older than calendar setup); steps for iPhone/Mac,
      Thunderbird, Android (DAVx5), other apps. `.mobileconfig` (CalDAV + CardDAV, no password)
      from `/mailboxes/{mailbox}/calendar-profile`, and a 30-minute signed link
      `/calendar-profiles/{mailbox}` for the phone itself. Signing and the QR code came later
      (see Phase 7, device setup); "Email it to them" waits for Phase 6.
- [x] Sharing (2026-12-05, slice A): `shared_calendars` + `calendar_shares`; the
      `SyncCalendarSharing` job (on the `mailserver` queue, so one writer) creates the calendar
      folder in the owner's storage, links it into each person's folder as `shared-<id>`, and
      rewrites the rights file (share rules, then a rule shutting every other `shared-*` link,
      then owner-only). Spike in the lab: the link shows up in the person's app beside their
      own calendars; view is read-only, edit writes into the owner's calendar, sync works through
      the link, removal applies on the next request, and deleting the link from an app leaves the
      owner's events. "Stop sharing" keeps the calendar with its owner (never deletes events).
      Each add/change/remove is audited. Deviation: no "Export .ics" button yet. Radicale must
      run as the dashboard's user (`deploy/radicale/README.md`); `lc_username = True`.
- [x] Invite pipeline (2026-12-05, slice B): global Sieve → `stamba-invite` drops the message
      into `stamba-invites/` → `ReadInvites` every minute: Rspamd verdict and DKIM from
      `mail_messages` by our queue ID (a colleague signed in to this server counts as
      authenticated), recipient or one of its aliases/catch-alls must be an ATTENDEE, the
      organiser's own copy is skipped → writes the invitation (minus `METHOD`) into Personal
      under Radicale's storage lock; REQUEST with a higher SEQUENCE replaces the event wherever
      it is stored (an app may have saved it first), a repeat keeps the person's answer, CANCEL
      deletes; changing or cancelling an existing event needs the same organiser and a From on
      the organiser's domain. `invite_events` + `InviteAddedToCalendar` audit entry. Proven in
      the lab end to end (CalDAV shows the events, update and cancel apply).
      **Deviations:** a drop folder instead of `POST /internal/invites` (invites survive dashboard
      downtime; no endpoint or secret; up to a minute's delay). Changes to one occurrence of a
      series (RECURRENCE-ID only) are logged as not added. Invites wait up to 15 minutes for the
      mail log's verdict.
- [x] Replies (2026-12-05, slice C): each invite the pipeline adds is followed in
      `invite_answers` (attendee address, last answer the organiser heard). `SendAnswers` every
      minute reads those events from Personal; a new ACCEPTED / DECLINED / TENTATIVE goes to the
      organiser as an iMIP REPLY (`text/calendar; method=REPLY` plus one line of text), From the
      attendee's address, submitted on 587 signed in as the dashboard mailbox (D2), whose address
      is the envelope sender (so SPOOF_PROTECTION passes and bounces go there). Rspamd signs with
      the From domain. A refused answer is logged and not retried; a temporary failure is.
      Proven in the lab: Ben accepted over CalDAV, Ana's inbox got "Accepted: Stock count".
      **Deviations:** a file scan of followed events instead of a sync-token; only invites the
      dashboard added are followed (an app that sends its own replies, like Thunderbird, isn't
      sent twice); an event deleted in an app is no longer followed and sends nothing; an
      organiser on this server gets the answer by email but their own copy isn't updated.
      Config: `DASHBOARD_MAIL_LOGIN` / `DASHBOARD_MAIL_PASSWORD`; without them answers wait.
- [x] Device setup (2026-12-06): `.mobileconfig` signed (CMS, SHA-256, profile attached, full
      chain) with the Let's Encrypt certificate when `MOBILECONFIG_SIGNING_CERT` / `_KEY` are
      set (owner approved the `openssl` crate; the image needs `libssl3`). Files re-read per
      download, key checked against the certificate, expiry checked; on any problem the profile
      goes out unsigned and the Calendars page says why (admins see the reason). QR code of the
      30-minute phone link (`/mailboxes/{mailbox}/calendar-profile/qr`, `qrcode` was already a
      dependency). Thunderbird / DAVx5 steps were done in Phase 4.
      **Deviation:** the link is not single-use: iOS may fetch a profile more than once while
      installing, and a used-up link would fail half way. It expires after 30 minutes.
- [x] Tests (2026-12-05): inline `.ics`/`.eml` in `src/calendars/{ical,invites,answers}.rs`
      (Google invite, REQUEST / update / repeat / older / CANCEL, non-attendee, spam, failed
      DKIM, alias and catch-all, another organiser's UID, forged Received and recipient lines,
      REPLY building) and `tests/invites.rs` (job end to end, waiting for the mail log, answers
      through a fake SMTP server).

### Phase 8: export, settings, states, deployment

Screens 17, 20 and the remaining dialogs.

- [x] Export (2026-12-07): `BuildExport` reads the Maildir read-only (`src/exports/`) and builds
      mbox files in a zip, the Maildir as `.tar.gz` (the design's choice over a Maildir zip), or
      `.eml` files in a zip, plus the mailbox's own calendars (`.ics`) and contacts (`.vcf`) from
      Radicale's folder. Stores sha256 and size. The mailbox owner is emailed **before** anything
      is read; no notice, no export. Audited on start. Download once, by the maker or an admin,
      within 24 h (`exports.expire` hourly), then the file is deleted. Lab-checked against
      carol@lab.test (15 messages, notice delivered DKIM-signed, mbox parses). Not yet: custom
      date range (all time, 12 months and 30 days only); folder names in modified UTF-7 are
      shown undecoded; the picker was opened in a browser but no export started from it.
- [x] Settings: people and roles (invite, role change audited, domain assignment), exports list,
      server info. Invitations email a one-use link (7 days, SHA-256 stored) from the dashboard
      mailbox, or an admin copies a fresh link; accepting sets the password and signs them in.
      "Last active" is kept by middleware, at most every 5 minutes. Server tab probes each mount,
      Radicale and the mailserver worker on page load. Browser-checked: invite, copy link,
      remove, Server and Exports tabs, and the export picker. Not yet: the emailed invite against
      the lab mail server (tested against a fake SMTP server only); an invited admin still has to
      set up two-step sign-in on first login.
- [x] Every page: loading (skeleton after 300 ms), empty, error (message, cause, fix, request
      ID), inline form errors, toasts, per `States.dc.html`. Visits to another page show skeleton
      rows after 300 ms (same-page reloads and filters don't). Empty tables share one pattern
      with the action that fills them; filtered tables get "No … match" and Clear filters. Server
      failures render the Error page (when not in debug) with a cause and fix for database,
      refused-file and missing-file errors, the OS/connection error text (never query text, which
      can quote values) and the request ID. A mail-server change's toast follows its job run
      (polling `/job-runs/{id}`) and turns into "… ready" or "… not saved"; pages reload when it
      ends. Not yet: a live connection instead of polling; no "View job" link (there is no job
      page); job toasts not watched end to end against the lab (would change the lab's mail
      server config).
- [x] Command palette: real search over domains, mailboxes, aliases, senders. `/search?q=`
      (2+ characters, 5 per group) matches domain names with failing DNS flagged, mailbox
      addresses and names, aliases by address or destination, senders by name, login or From
      address; owners only ever get their own domains. Results open the domain, the sender, or
      Mailboxes/Aliases filtered by `?q=`; "New mailbox on X" opens the panel via `?new=`, and
      "Recheck DNS for X" runs the check. Browser-checked; recheck not clicked.
- [~] Dokploy (written 2026-12-07, image not built yet: base images not pulled; not deployed to
      mail.umbiro.com): `Dockerfile`, `deploy/dokploy/compose.yml` and README. Proxies on private
      networks are trusted so sign-in lockouts see the real visitor. Originally planned: Dockerfile (multi-stage, `npm run build` + `cargo build --release`), services
      `web`, `worker-default`, `worker-mailserver` (exactly one replica), `scheduler`
      (`schedule:work`, exactly one replica; it re-runs its own binary every minute, so
      replace the image, never the binary inside a running container), volume mounts per
      HANDOFF §2 (mail data, logs, state read-only), `migrate` on deploy. Backup of Postgres.
- [x] `mailserver:import` (2026-12-07): reads an existing server's accounts, aliases, quotas and
      DKIM keys (OpenDKIM's `KeyTable` or Stamba's Rspamd layout, PKCS#1 or PKCS#8) into the
      database only; shows new vs already-there and asks first; safe to re-run. Mailboxes with no
      quota show 5 GB until changed. Dry-run against mail.umbiro.com's backed-up config: 3
      domains, 10 mailboxes, 1 alias, 2 keys. Root-only key files need `docker exec -u 0`.
- [x] mail.umbiro.com (2026-12-07): Stamba at stamba.umbiro.com; DMS upgraded 15.1 -> 17.0.0
      with Rspamd DKIM (same keys) by `deploy/dms/upgrade-to-17.sh`, ~30 s down; Settings ›
      Server all green. Open: kgopelang.co.za has a DKIM key but no DNS record; dashboard
      mailbox not set; Postgres dumps not copied off the server.
- [x] Valkey on Dokploy (in `deploy/dokploy/compose.yml`): internal network only (no published port), `requirepass` set,
      **AOF on** (`appendonly yes`, `appendfsync everysec`) on a persistent volume so queued
      mail-server jobs survive a restart, `maxmemory-policy noeviction` so Valkey never drops
      queue keys under memory pressure. Its own instance for this app (the framework does not
      prefix queue keys).

## 3. Cross-cutting rules (checked in every review)

- Typed structs for every request/response/job payload; no `serde_json::Value`.
- `thiserror` error enums per module (`mailserver::Error`, `dns::Error`, …); friendly text only at
  the handler boundary.
- Secrets: `Password` for inputs, `#[serde(skip)]` on hashes, redacted `Debug`, never log job
  payloads with secrets.
- Blocking file I/O and hashing in `spawn_blocking`.
- Domain scoping in input `authorize` **and** in the query, with a 403 test per resource.
- Every bug fix gets a regression test.

## 4. Risks

| Risk | Mitigation |
|---|---|
| Laravel Rust is 0.x beta; APIs may change | Exact pin, read bundled docs, upgrade deliberately with `upgrading-laravel-rust` skill. |
| Two-factor crate has no releases | Pin commit, read source (S6), wrap it behind our own handlers so it can be swapped. |
| A spike answers "needs a restart" | Fall back to a documented manual step or drop the feature; never add the Docker socket. |
| Parser corrupts a DMS file | Byte-for-byte round-trip tests, atomic rename, keep the previous file as `*.bak` for one write. |
| No production broadcast server (D1) | Polling first; broadcasting is an upgrade, not a blocker. |
| Valkey restart loses queued jobs or sessions | AOF persistence + `noeviction`; `job_runs` in Postgres is the source of truth for what was asked, so a lost job shows as stuck and can be retried. |

## 5. Decisions log

| Date | Decision | Source |
|---|---|---|
| 2026-12-05 | Meeting invites reach the dashboard through a drop folder in DMS's config dir, not an HTTP endpoint: durable while the dashboard is down, nothing to secure. Trust comes from our own mail log (Rspamd verdict, DKIM, signed-in sender), never from message headers. | S4 lab run, Phase 7 slice B |
| 2026-12-05 | Shared calendars are written into Radicale's storage (folder + per-person `shared-<id>` link + rights rule); a rights plugin reloads the file on change. Radicale runs as the dashboard's user. | Phase 7 sharing spike |
| 2026-12-04 | Vendor `laravel-two-factor-rust` v0.2.0 with the framework bumped to 0.2.0, until upstream supports it. | S6 review |
| 2026-12-04 | Host on Dokploy. Queue, cache (rate limits, locks) and sessions on **Valkey** via the `redis` feature; drop `sqs`. Overrides HANDOFF §1 "database" drivers. | Owner; `redis.md`, `cache.md`, `queues.md` |
| 2026-12-04 | DMS 17.0.0. Apply signal = Postfix reload + Dovecot SIGHUP in `mail.log` after the write. Access files need a reload nudge (comment in `postfix-virtual.cf`). Suspend login = `nologin` attribute + send-access REJECT. DKIM keys: one file per domain/selector, group 114. | S1, S2, S8 lab runs |
| 2026-12-04 | Hash mailbox passwords in the web request, queue only the hash. SHA512-CRYPT salts are 16 characters. The dashboard container joins groups 114 (`_rspamd`, DKIM keys) and 4 (`adm`, rotated `mail.log` may be 0640). | Phase 2 lab test |
| 2026-12-04 | DKIM private keys live encrypted in the DB and are loaded by the worker, never queued. Production setup: `rspamd/` and `rspamd/dkim/` owned by the dashboard user, group 114, mode 2775. | Phase 3 slice 1 |
| 2026-12-04 | Radicale signs in through Dovecot (`auth type = imap`); new mailboxes get `personal` + `contacts` from a follow-up job holding the password sealed with the app key. Radicale's rights file is read only at start-up. | S3 lab run, Phase 4 slice D |
| 2026-12-04 | Plan written. Mail-server writes serialised by a dedicated `mailserver` queue with one worker at `--concurrency=1`. | `queues.md` worker options |
