# Radicale for Stamba

Calendars and address books (HANDOFF §4). Radicale signs people in against DMS's Dovecot, so
calendar logins are mailbox logins. The dashboard shares calendars by writing Radicale's own
files, so a few settings must match.

## Config

```ini
[auth]
type = imap
imap_host = mailserver:993
imap_security = tls
# Stamba's addresses are lower-case; "Ben@x" typed in an app must reach the same folder.
lc_username = True

[rights]
# stamba_rights.py (this folder) is Radicale's `from_file` backend, re-reading the file when
# it changes. Plain `from_file` reads it only at start-up, so sharing would need a restart.
type = stamba_rights
file = /data/rights

[storage]
filesystem_folder = /data/collections
```

Put `stamba_rights.py` on Radicale's `PYTHONPATH` (mount this folder read-only and set
`PYTHONPATH=/stamba`). A rights file that doesn't parse is logged and ignored; the last good
rules stay in force.

## Shared folder

Mount Radicale's `/data` into the dashboard at the path in `RADICALE_DIR`, read-write. The
dashboard writes `rights` and, under `collections/collection-root/`:

- each shared calendar, as a folder under its owner (`/tawanda@x/team/`), created once;
- a link per person, `/<person>/shared-<id>` → `../<owner>/<calendar>`, so the calendar appears
  in their app beside their own.

Run Radicale **as the same user as the dashboard** (`user:` in compose), so each can write
what the other created. Before the first start, give that user the folder:
`chown -R <uid>:<gid> /srv/radicale`.

## How sharing behaves

- A link with no rule in the rights file opens for nobody, so a stale link never leaks.
- "Can view" is read-only; "Can edit" can add, change and delete events.
- Someone with "Can edit" who deletes the shared calendar in their app removes only their
  link; the owner keeps everything. The next sharing change puts the link back.
- Stopping sharing never deletes the calendar or its events; the owner deletes it in their
  app if it's no longer needed.
