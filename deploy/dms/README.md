# Files for docker-mailserver's config folder

Copy these into the folder mounted at `/tmp/docker-mailserver` (DMS's `docker-data/dms/config`),
then **recreate** the container (`docker compose up -d --force-recreate mailserver`): DMS applies
`postfix-main.cf` only when a container is created, not on a restart.

- `postfix-main.cf` and `postfix-subject-log.pcre`: Postfix logs each message's Subject, so the
  Logs page can show it. Without them the Subject column stays empty.

The dashboard also needs read access to `mail.log` and `rspamd.log` (mode 0640, group `adm`):
run it with group `adm`, or mount the log folder read-only into its container.
