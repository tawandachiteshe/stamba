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
