# Files for docker-mailserver's config folder

Copy these into the folder mounted at `/tmp/docker-mailserver` (DMS's `docker-data/dms/config`),
then **recreate** the container (`docker compose up -d --force-recreate mailserver`): DMS applies
`postfix-main.cf` and `postfix-master.cf` only when a container is created, not on a restart.

- `postfix-main.cf` and `postfix-subject-log.pcre`: Postfix logs each message's Subject, so the
  Logs page can show it. Without them the Subject column stays empty.
- `postfix-master.cf`: the same for mail sent from apps and mail clients (port 587/465), which
  DMS passes through its own `sender-cleanup` service with its own header checks.

- `postfix-main.cf` also lets each sender (app) send as the From addresses listed for it in
  `stamba-sender-logins.cf`, which the dashboard writes. Start with the empty file from here.
- `rspamd/override.d/settings.conf`: count signed-in senders against their limits (DMS turns
  every check off for them except DKIM). The limits themselves go in
  `rspamd/override.d/ratelimit.conf`, written by the dashboard.

`rspamd/override.d/` is created by root; make it writable by the dashboard's user or group,
like `rspamd/dkim/` (for example `chgrp <dashboard gid> override.d && chmod 2775 override.d`).

The dashboard also needs read access to `mail.log` and `rspamd.log` (mode 0640, group `adm`):
run it with group `adm`, or mount the log folder read-only into its container.

The send-email API submits each message on port 587 signed in as its sender. Set
`MAILSERVER_SUBMISSION_HOST` (default `MAILSERVER_HOSTNAME`) to where the dashboard reaches DMS.
Inside one Docker network that is the service name: set
`MAILSERVER_SUBMISSION_ALLOW_INVALID_CERTS=true`, because the certificate names the public host.
Leave `MAILSERVER_SUBMISSION_TLS=true` unless DMS has no certificate at all (the lab).

## Upgrading from DMS 15 (OpenDKIM) to 17 (Rspamd)

`upgrade-to-17.sh` moves a DMS 15 config folder over: OpenDKIM's keys become Rspamd's (same
keys and selector, so DNS doesn't change), Stamba's files above go in, and the folder becomes
writable by Stamba's group with `mail.log` readable through `adm`. It never deletes anything.
Rehearsed on a copy of mail.example.org (2026-12-07): about 30 s without mail, every account,
password and message kept, and `R_DKIM_ALLOW` against the live DNS record afterwards.

1. Back up the whole data folder (`docker exec mailserver tar -czf - -C / tmp/docker-mailserver
   var/mail var/mail-state var/log/mail > backup.tar.gz`).
2. In the compose file: image `ghcr.io/docker-mailserver/docker-mailserver:17.0.0` (pinned, never
   `latest`), and add `ENABLE_RSPAMD=1`, `ENABLE_OPENDKIM=0`, `ENABLE_OPENDMARC=0`,
   `ENABLE_POLICYD_SPF=0`; `LOG_LEVEL=info`. Then `docker compose pull mailserver` (before the
   downtime starts).
3. `docker compose stop mailserver`
4. `sudo sh upgrade-to-17.sh <data folder> <this folder>`, where the data folder holds `config/`.
5. `docker compose up -d --force-recreate mailserver`

Rspamd signs mail from signed-in senders only (`sign_local = false`). Before switching, check that
every outgoing message arrives on 587/465 signed in; mail relayed unauthenticated over port 25
from other containers would go out unsigned. Rspamd also starts scoring incoming mail: spam goes
to Junk.

Rollback: stop DMS, restore the backup over the data folder, start the old image.

## Staying off blacklists

- **No sending without a login:** set `PERMIT_DOCKER=none`. With `network` or `connected-networks`
  DMS trusts Docker's addresses, and Docker shows every IPv6 visitor as its own gateway when the
  mail network is IPv4-only. Anyone could then send mail through the server over IPv6.
- **IPv4 ports only**, for the same reason: `"0.0.0.0:25:25"` and so on, unless the mail network
  has IPv6. Otherwise IPv6 visitors can't be told apart, or blocked.
- **Block password guessing:** copy `fail2ban-jail.cf` into the config folder, set
  `ENABLE_FAIL2BAN=1` and add the `NET_ADMIN` capability. See who is blocked with
  `docker exec mailserver fail2ban-client banned`; let someone back in with
  `docker exec mailserver fail2ban-client unban <address>`.

All of these apply when the container is created.

- **Sending limits:** the dashboard also limits every mailbox to 100 recipients an hour and 500 a
  day, so a stolen password can't send a flood of spam. Over the limit, mail is refused for now
  (`4.7.1`) and goes through later. An app that needs more should be a sender (Sending page),
  which has its own limits. This one needs no restart.

## Meeting invites

- `before.dovecot.sieve`: a global Sieve script. For every message with a calendar part it hands
  a copy to `stamba-invite`, then delivers as usual (`:try`, so a failed hand-over never stops
  delivery). It runs once per mailbox after aliases are expanded.
- `sieve-pipe/stamba-invite`: drops that copy, with the mailbox as an extra first line, into
  `stamba-invites/` in the config folder. Keep its execute bit (`chmod 755`); DMS copies the
  folder as is.
- Create `stamba-invites/` before starting DMS. Dovecot's delivery user (uid 5000 in DMS 17)
  writes it and the dashboard reads and deletes from it:
  `mkdir stamba-invites && chown 5000:<dashboard gid> stamba-invites && chmod 2770 stamba-invites`.
  DMS doesn't watch it, so nothing reloads when it changes.

The dashboard empties the folder every minute (`ReadInvites`). An invite waits there while the
dashboard is down. Both files apply only when the container is created.

Answers to invites are sent through the dashboard's own send-only mailbox. Create it once
(`setup email add dashboard@<your domain>`), then give the dashboard `DASHBOARD_MAIL_LOGIN` and
`DASHBOARD_MAIL_PASSWORD`. Each answer has the person's address in From and this mailbox on the
envelope, so it passes DMS's spoof protection and bounces come back here.

## Signed calendar profiles (Let's Encrypt)

The iPhone/Mac profile on the Calendars page is signed with the mail server's Let's Encrypt
certificate, so iOS shows it as verified with the server's name. Give the dashboard read-only
access to the same `fullchain.pem` and `privkey.pem` DMS uses, and set
`MOBILECONFIG_SIGNING_CERT` and `MOBILECONFIG_SIGNING_KEY` to their paths. The files are read on
every download, so renewals need no restart. The Calendars page says whether signing works,
and why not if it doesn't; profiles still download unsigned meanwhile.

- **certbot on the host** (`/etc/letsencrypt`): mount the whole folder read-only (the files in
  `live/` are links into `archive/`). The private key is root-only, so either run the dashboard
  with a group that may read it (`chgrp <gid> archive/<host>/privkey*.pem; chmod 640`, redone by
  a certbot deploy hook), or have the hook copy both files somewhere the dashboard can read.
- **Traefik (Dokploy)**: the certificates live in Traefik's `acme.json`, not as files. Extract
  them as DMS's docs describe (`traefik-certs-dumper` into a shared volume) and point both DMS
  and the dashboard at the dumped `.pem` files.

The key never leaves the dashboard; only the signature and the public certificate are in the
profile.


## Mail export

Exports read each mailbox's Maildir straight from DMS's mail volume and never write to it.

- **Mail data, read-only:** mount the same host folder DMS uses for `/var/mail` into the
  dashboard's worker and web containers, read-only, and set `MAIL_DATA_DIR` to it. Dovecot
  stores each mailbox at `<domain>/<local part>/` as user 5000 (`docker`). In the lab the files
  are world-readable (644). If yours aren't, run the dashboard with group 5000
  (`group_add: ["5000"]`) rather than loosening the files.
- **Finished files:** `EXPORTS_DIR` (default `storage/app/exports`) must be one volume shared by
  the web process, which serves the download, and the default-queue workers, which build the
  file. Each file is deleted after its one download, or by the hourly `exports.expire` job
  24 hours after it was built, so the volume only holds exports in flight. Size it for the
  biggest mailbox you expect to export.
- **The owner is always told:** before reading anything, the job emails the exported mailbox
  from the dashboard's own mailbox (`DASHBOARD_MAIL_LOGIN`). If that mail can't be sent, the
  export fails and nothing is read. Without the dashboard mailbox, the export dialog says
  exports aren't set up.
- **Long builds:** an export runs on the default queue for up to two hours. A big mailbox ties
  up one default worker for that long, so run at least two default workers.

## Inviting people to the dashboard

Settings › People and roles invites admins and domain owners by email. The link points at
`APP_URL`, so set it to the address people open the dashboard at (`https://dash.example.com`).
The email comes from the dashboard's own mailbox (`DASHBOARD_MAIL_LOGIN`); without it, the
person is still added and an admin copies a link from their row and sends it themselves. A
link works once, for 7 days, and only its SHA-256 is stored.

Settings › Server checks each mount above (the DMS config folder writable, mail data and logs
readable, Radicale's folder and `EXPORTS_DIR` writable), whether Radicale answers, and whether
the `mailserver` queue worker is taking jobs. Open it after a deploy.
