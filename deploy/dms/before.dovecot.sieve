# Stamba: hand a copy of every meeting invite to the dashboard (HANDOFF §4), then deliver as
# usual. Runs once per mailbox, after aliases are expanded, so an invite sent to an alias is
# handed over once for each mailbox behind it.
require ["vnd.dovecot.pipe", "copy", "body", "envelope", "variables"];

if body :content "text/calendar" :contains "BEGIN:VCALENDAR" {
    if envelope :matches "to" "*" {
        set "recipient" "${1}";
    }
    # :try: if the hand-over fails, the message is still delivered.
    pipe :copy :try "stamba-invite" ["${recipient}"];
}
