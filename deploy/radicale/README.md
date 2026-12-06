# Radicale for Stamba

Calendars and address books (HANDOFF §4). Radicale signs people in against DMS's Dovecot, so
calendar logins are mailbox logins. The dashboard shares calendars by writing Radicale's own
files, so a few settings must match.

## Config

```ini
[auth]
type = imap
# The name on DMS's certificate, not the compose service name: Radicale checks that the
# certificate matches the host it connects to (see "Signing in" below).
imap_host = mail.chiteshe.co.zw:993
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

## Signing in

Radicale checks each login by signing in to Dovecot over IMAP (port 993, TLS). It verifies
the certificate the normal way, so `imap_host` must be the name on it (`MAILSERVER_HOSTNAME`).
Make that name lead to the DMS container inside the Docker network instead of out through the
public address, with a network alias on the mail server service:

```yaml
services:
    mailserver:
        networks:
            default:
                aliases:
                    - mail.chiteshe.co.zw
```

`imap_security = none` (plain port 143) is only for the lab, where DMS has no certificate:
passwords would cross the network in clear.

Every calendar login reaches Dovecot from Radicale's address, not the phone's. If DMS runs
fail2ban (`ENABLE_FAIL2BAN=1`), one phone with an old password can get Radicale banned, and then
nobody can sync calendars. Exempt Radicale's network in DMS's config folder, in
`fail2ban-jail.cf`:

```ini
[DEFAULT]
# The Docker network Radicale and the dashboard share with DMS.
ignoreip = 127.0.0.1/8 172.20.0.0/16
```

Give that network a fixed subnet in compose (`networks: default: ipam: config: - subnet:
172.20.0.0/16`) so the rule keeps matching. Radicale itself has no lockout: wrong passwords are
only slowed down (`delay` in `[auth]`, one second by default).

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
