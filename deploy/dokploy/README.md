# Deploying Stamba on Dokploy

Stamba runs next to docker-mailserver (DMS) on the same server. It changes DMS by editing DMS's
config files, never through the Docker socket. So both must see the same host folders.

`compose.yml` in this folder is the whole app: one image, built from the repository's
`Dockerfile`, runs as five services, alongside Postgres, its nightly backup and Valkey.

| Service | Runs | Replicas |
|---|---|---|
| `migrate` | `migrate --force`, then exits. Everything else waits for it. | one, per deploy |
| `web` | the dashboard, port 8000, reached through Dokploy's Traefik | one |
| `worker-default` | DNS checks, exports, invitation and reset emails, log reading | one or more |
| `worker-mailserver` | every change to DMS, strictly one at a time | **exactly one** |
| `scheduler` | DNS rechecks every 15 minutes and other timed work | **exactly one** |
| `postgres`, `postgres-backup`, `valkey` | data, nightly dump, queue and sessions | one each |

Nothing publishes a port. Postgres and Valkey are reachable only inside the app's own network.

## 1. Prepare the host (once)

These are the folders DMS already mounts. Use your real paths, and set the matching variables
below if they differ from these defaults.

| Variable | Default | Stamba gets it |
|---|---|---|
| `DMS_CONFIG_PATH` | `/srv/dms/config` | read-write |
| `DMS_MAIL_DATA_PATH` | `/srv/dms/mail-data` | read-only (mail export) |
| `DMS_MAIL_LOGS_PATH` | `/srv/dms/mail-logs` | read-only |
| `RADICALE_DATA_PATH` | `/srv/radicale` | read-write (calendar sharing) |
| `CERTS_PATH` | `/srv/dms/certs` | read-only (signed calendar profiles) |
| `BACKUP_PATH` | `/srv/stamba/backups` | database dumps |

Stamba runs as uid 1000, gid 1000, with extra groups 114 (Rspamd, for DKIM keys), 4 (`adm`, for
logs) and 5000 (DMS's mail owner). Give that user write access to the config folder without
loosening anything else; `deploy/dms/README.md` lists each folder (`rspamd/dkim`,
`rspamd/override.d`, `stamba-invites`) and the exact `chgrp`/`chmod`. Radicale must run as the
same uid (see `deploy/radicale/README.md`).

## 2. Create the app in Dokploy

1. **Create a Compose app** from this repository. Set the compose path to
   `deploy/dokploy/compose.yml`.
2. **Environment tab**: paste the variables below, with your own values.
3. **Domains tab**: add the dashboard's domain on service `web`, port `8000`, with HTTPS.
4. **Deploy.** Dokploy builds the image, runs `migrate`, then starts everything else.

```ini
APP_URL=https://stamba.example.org
# Generate once and keep: changing it signs everyone out and breaks stored secrets.
APP_KEY=
POSTGRES_PASSWORD=
VALKEY_PASSWORD=

MAILSERVER_HOSTNAME=mail.example.org
MAILSERVER_PUBLIC_IP=
MAILSERVER_PROVIDER=
MAILSERVER_SUBMISSION_HOST=mail.example.org

# The mailbox the dashboard sends invitations and password resets from. Without it, admins
# copy invite and reset links by hand from Settings › People.
DASHBOARD_MAIL_LOGIN=
DASHBOARD_MAIL_PASSWORD=

# Calendars: the `radicale` service. RADICALE_URL and RADICALE_DIR have working defaults.
MAILSERVER_DAV_HOSTNAME=dav.example.com

# Signed iPhone/Mac calendar profiles: paths inside the container, under /srv/certs.
MOBILECONFIG_SIGNING_CERT=
MOBILECONFIG_SIGNING_KEY=
```

Generate `APP_KEY`, `POSTGRES_PASSWORD` and `VALKEY_PASSWORD` yourself, for example with
`openssl rand -base64 32` (prefix the key with `base64:`). The passwords must be URL-safe, since
they sit inside `DATABASE_URL` and `REDIS_URL`: `openssl rand -hex 32` avoids the problem.

## 3. The first admin

There is no sign-up page. On the server, create the first admin from the web container; it asks
for the password twice and never shows it:

```shell
docker exec -it <web container> /app/stamba users:create you@example.org "Your Name" --admin
```

Sign in, scan the QR code to turn on two-step sign-in, and invite everyone else from
Settings › People.

## 4. Check it

Open **Settings › Server**. Every line should be green: the config folder writable, mail data
and logs readable, Radicale reachable, the mail-server worker running. Anything red names the
folder and the fix.

## Calendars and contacts

The `radicale` service serves calendars and address books; people sign in with their mailbox
address and password. To turn it on:

1. **DNS**: `dav.<your domain>` pointing to this server, and `MAILSERVER_DAV_HOSTNAME` set to it.
2. **Dokploy › Domains**: add it, service `radicale`, port `5232`, HTTPS.
3. **Once, after the first deploy with Radicale**, give the mailboxes Stamba imported (whose
   passwords it never had) their Personal calendar and Contacts:

   ```sh
   docker exec <project>-web-1 /app/stamba calendars:set-up
   ```

   Mailboxes made in Stamba get theirs when they're created. Running it again changes nothing.

## Mail app setup for each domain

Mail apps fill in the server, ports and username (the full address) themselves when a domain's
`autoconfig` and `autodiscover` names reach Stamba. For each domain:

1. **DNS** (the domain's DNS records page in Stamba lists them): `autoconfig` and `autodiscover`
   CNAME to the mail server's name. Leave them unproxied (grey cloud on Cloudflare) so the
   certificate can be issued.
2. **Dokploy › the Stamba app › Domains**: add `autoconfig.<domain>` and
   `autodiscover.<domain>`, service `web`, port `8000`, HTTPS with Let's Encrypt. Outlook only
   asks over HTTPS.

Stamba answers only for domains it manages; any other name gets a 404, and the dashboard itself
still answers only at `APP_URL`'s host.

## Webmail

People read their mail in the browser at an address of its own, signing in with their email
address and mailbox password.

1. **DNS**: `webmail` as an A record to the server. Under `example.org` it must be proxied (orange
   cloud): Dokploy holds a Cloudflare origin certificate for `*.example.org`.
2. **Dokploy › the Stamba app › Domains**: add `webmail.example.org`, service `web`, port `8000`,
   HTTPS.
3. **Environment**: `WEBMAIL_HOST=webmail.example.org`, then redeploy.

Fail2ban never blocks Stamba's address, so webmail limits guessing itself: 5 wrong passwords a
minute per mailbox and visitor, 100 an hour per mailbox. Mail apps are not affected by those.

## Updating

Redeploy. Dokploy rebuilds the image and replaces every container; `migrate` runs first.
Never copy a new binary into a running container: the scheduler starts its own binary every
minute and would run a mix of versions.

## Backups

Two layers:

- `postgres-backup` writes `stamba-YYYYMMDD-HHMM.dump` to `BACKUP_PATH` once a day and keeps 14
  days. Same disk: it protects against mistakes, not a lost server.
- `backup` copies mail, DMS's config folder (accounts, aliases, DKIM keys), Radicale's folder
  and those dumps to an S3 bucket with [restic](https://restic.net), encrypted on this server
  before upload. It runs when it starts and then right after each new dump, keeping 7 daily,
  4 weekly and 12 monthly versions.

### Turning on the S3 copy

1. Create a private bucket and an access key limited to it (Backblaze B2, Cloudflare R2 or
   Hetzner Object Storage all speak S3).
2. In the app's Environment tab:

   ```sh
   # s3:<endpoint>/<bucket>, for example
   #   Backblaze B2: s3:https://s3.eu-central-003.backblazeb2.com/stamba-backups
   #   Cloudflare R2: s3:https://<account id>.r2.cloudflarestorage.com/stamba-backups
   #   Hetzner:      s3:https://fsn1.your-objectstorage.com/stamba-backups
   BACKUP_S3_REPOSITORY=
   BACKUP_S3_ACCESS_KEY_ID=
   BACKUP_S3_SECRET_ACCESS_KEY=
   # Hetzner wants its location (fsn1, nbg1, hel1); B2 and R2 work with the default, auto.
   BACKUP_S3_REGION=auto
   # The encryption password: openssl rand -base64 32. Without it the backups can't be read,
   # by anyone. Keep a copy somewhere other than this server, such as a password manager.
   BACKUP_PASSWORD=
   ```

3. Redeploy, then check: `docker logs <project>-backup-1` ends with `Backup done: …`.
   After `BACKUP FAILED` it tries again in an hour; the lines above it say why.

### Restoring

From any machine with restic and the five values above exported as `RESTIC_REPOSITORY`,
`RESTIC_PASSWORD`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_DEFAULT_REGION`:

```shell
restic snapshots                                   # what there is
restic restore latest --target ./restore           # everything, under ./restore/data/
restic restore latest --target ./restore --include /data/mail/example.org/nigel   # one mailbox
```

`data/mail-config`, `data/mail` and `data/calendars` go back to the host folders DMS and Radicale
use (stop them first, keep the owners: mail is uid 5000). The database:

```shell
pg_restore --clean --if-exists -h <host> -U stamba -d stamba stamba-YYYYMMDD-HHMM.dump
```

Valkey keeps queued jobs on its volume (append-only file), so a restart doesn't lose them.
