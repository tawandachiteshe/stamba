#!/bin/sh
# schedule:work starts `schedule:run` from its own binary every minute. In dev, the server and
# queue workers relink target/debug/stamba on every change, which deletes the file the scheduler
# is running from, and its next spawn fails with "No such file or directory". So it runs from a
# copy only this script replaces (by rename, so a running copy is never written to).
set -e
cargo build --quiet
cp target/debug/stamba target/debug/stamba-schedule.tmp
mv -f target/debug/stamba-schedule.tmp target/debug/stamba-schedule
exec target/debug/stamba-schedule schedule:work
