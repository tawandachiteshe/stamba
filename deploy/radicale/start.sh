#!/bin/sh
# Radicale won't start without its rights file. Until Stamba writes it (`calendars:set-up`, or
# any sharing change), each person may open only their own calendars: the rules Stamba writes
# when nothing is shared.
set -eu
if [ ! -e /data/rights ]; then
    mkdir -p /data/collections
    cat > /data/rights <<'RULES'
[root]
user: .+
collection:
permissions: R

[principal]
user: .+
collection: {user}
permissions: RW

[unshared-links]
user: .+
collection: {user}/shared-[^/]+
permissions:

[calendars]
user: .+
collection: {user}/[^/]+
permissions: rw
RULES
fi
exec radicale "$@"
