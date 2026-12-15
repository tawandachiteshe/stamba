#!/bin/sh
# Prepares a docker-mailserver config folder that ran DMS 15 with OpenDKIM for DMS 17 with
# Rspamd and Stamba. Run as root with DMS STOPPED, then start DMS 17.0.0 with the settings in
# deploy/dms/README.md › "Upgrading from DMS 15". Rehearsed on a copy of mail.example.org.
#
#   sudo sh deploy/dms/upgrade-to-17.sh /home/deploy/mail-server/docker-data/dms deploy/dms
#
# Safe to run twice. It never deletes: the OpenDKIM keys stay where they are.
set -eu

DMS=${1:?usage: upgrade-to-17.sh <dms data folder> <stamba deploy/dms folder>}
FILES=${2:?usage: upgrade-to-17.sh <dms data folder> <stamba deploy/dms folder>}
# Stamba's container user; Rspamd's group in DMS 17 (reads DKIM keys); Dovecot's mail user.
STAMBA=1000
RSPAMD=114
DOVECOT=5000
C=$DMS/config

[ "$(id -u)" = 0 ] || { echo "run it as root (sudo)"; exit 1; }
[ -f "$C/postfix-accounts.cf" ] || { echo "$C/postfix-accounts.cf not found: wrong folder?"; exit 1; }

echo "1/5 DKIM keys: OpenDKIM -> Rspamd"
mkdir -p "$C/rspamd/dkim" "$C/rspamd/override.d"
touch "$C/rspamd/dkim_selectors.map"
if [ -f "$C/opendkim/KeyTable" ]; then
    # mail._domainkey.example.com example.com:mail:/etc/opendkim/keys/example.com/mail.private
    while read -r _ value; do
        [ -n "$value" ] || continue
        domain=${value%%:*}
        rest=${value#*:}
        selector=${rest%%:*}
        key=$C/opendkim/${rest#*:/etc/opendkim/}
        target=$C/rspamd/dkim/$domain-$selector.private
        [ -f "$target" ] || cp "$key" "$target"
        grep -q "^$domain " "$C/rspamd/dkim_selectors.map" || echo "$domain $selector" >> "$C/rspamd/dkim_selectors.map"
        echo "    $domain ($selector)"
    done < "$C/opendkim/KeyTable"
fi
cp "$FILES/rspamd/override.d/dkim_signing.conf" "$FILES/rspamd/override.d/settings.conf" "$C/rspamd/override.d/"
chown -R "$STAMBA:$RSPAMD" "$C/rspamd"
find "$C/rspamd" -type d -exec chmod 2775 {} +
find "$C/rspamd/dkim" -type f -exec chmod 640 {} +

echo "2/5 Stamba's Postfix and Sieve files"
for f in postfix-main.cf postfix-master.cf; do
    if [ -f "$C/$f" ] && ! cmp -s "$FILES/$f" "$C/$f"; then
        echo "    $C/$f exists and differs from Stamba's: merge it by hand, then run again"; exit 1
    fi
    cp "$FILES/$f" "$C/$f"
done
cp "$FILES/postfix-subject-log.pcre" "$FILES/before.dovecot.sieve" "$C/"
mkdir -p "$C/sieve-pipe" && cp "$FILES/sieve-pipe/stamba-invite" "$C/sieve-pipe/" && chmod 755 "$C/sieve-pipe/stamba-invite"
mkdir -p "$C/stamba-invites" && chown "$DOVECOT:$STAMBA" "$C/stamba-invites" && chmod 2770 "$C/stamba-invites"

echo "3/5 Files Stamba edits (created empty if missing)"
for f in postfix-accounts.cf postfix-virtual.cf dovecot-quotas.cf postfix-send-access.cf postfix-receive-access.cf stamba-sender-logins.cf; do
    [ -f "$C/$f" ] || : > "$C/$f"
    chgrp "$STAMBA" "$C/$f" && chmod 664 "$C/$f"
done

echo "4/5 Config folder writable by Stamba's group (it replaces files by renaming)"
chgrp "$STAMBA" "$C" && chmod 2775 "$C"

echo "5/5 Logs readable by group adm (Stamba runs with it), on every start"
if [ -f "$C/user-patches.sh" ] && ! grep -q "Stamba reads mail.log" "$C/user-patches.sh"; then
    echo "    $C/user-patches.sh exists: add Stamba's lines to it by hand, then run again"; exit 1
fi
cat > "$C/user-patches.sh" <<'PATCH'
#!/bin/bash
# Stamba reads mail.log through group adm; DMS leaves it root:root 0640.
chgrp adm /var/log/mail/*.log
# DMS may recreate this as root; Stamba writes ratelimit.conf into it.
chown 1000:114 /tmp/docker-mailserver/rspamd/override.d
chmod 2775 /tmp/docker-mailserver/rspamd/override.d
PATCH
chmod 755 "$C/user-patches.sh"

echo "Done. Start DMS 17.0.0 with ENABLE_RSPAMD=1 ENABLE_OPENDKIM=0 ENABLE_OPENDMARC=0 ENABLE_POLICYD_SPF=0."
