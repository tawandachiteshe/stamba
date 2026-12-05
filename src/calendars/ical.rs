//! Just enough iCalendar (RFC 5545) to route meeting invites (iMIP, RFC 6047): the method, and
//! the event's UID, sequence, organiser and attendees. The object we store is the invitation as
//! sent, minus its `METHOD` line, so nothing the organiser's app wrote is lost or rewritten.
//! Answers go back as a `METHOD:REPLY` (RFC 5546 §3.2.3) built from the stored event.

use std::fmt;

use laravel::time::civil;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    Request,
    Cancel,
    /// `REPLY`, `COUNTER`, `PUBLISH`, …: not an invitation to put in a calendar.
    Other(String),
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Request => f.write_str("REQUEST"),
            Self::Cancel => f.write_str("CANCEL"),
            Self::Other(method) => f.write_str(method),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IcalError {
    #[error("no VCALENDAR")]
    NotACalendar,
    #[error("no VEVENT")]
    NoEvent,
    #[error("the event has no UID")]
    NoUid,
    #[error("the events have different UIDs")]
    MixedUids,
}

/// One invitation, as far as routing it needs.
#[derive(Debug, Clone)]
pub struct Invite {
    pub method: Method,
    pub uid: String,
    pub sequence: i64,
    pub summary: Option<String>,
    /// `Tue 8 Dec 2026, 14:00 Africa/Harare`: as the organiser wrote it, for people to read.
    pub starts: Option<String>,
    /// Lower-case address from `ORGANIZER:mailto:`.
    pub organizer: Option<String>,
    /// Lower-case addresses from each `ATTENDEE:mailto:`.
    pub attendees: Vec<String>,
    /// Every VEVENT has a RECURRENCE-ID: the message changes some occurrences, not the series.
    pub only_occurrences: bool,
    raw: String,
}

impl Invite {
    pub fn parse(text: &str) -> Result<Self, IcalError> {
        let lines = unfold(text);
        let mut depth: Vec<String> = Vec::new();
        let mut method = None;
        let mut events = 0;
        let mut masters = 0;
        let mut uid: Option<String> = None;
        let mut first = EventFields::default();
        let mut current = EventFields::default();
        let mut saw_calendar = false;

        for line in &lines {
            let Some(prop) = Property::parse(line) else {
                continue;
            };
            match prop.name.as_str() {
                "BEGIN" => {
                    let component = prop.value.to_ascii_uppercase();
                    saw_calendar |= component == "VCALENDAR";
                    if component == "VEVENT" && depth.last().is_some_and(|c| c == "VCALENDAR") {
                        current = EventFields::default();
                    }
                    depth.push(component);
                    continue;
                }
                "END" => {
                    if depth.pop().as_deref() == Some("VEVENT") && depth.last().is_some_and(|c| c == "VCALENDAR") {
                        events += 1;
                        if !current.recurrence {
                            masters += 1;
                        }
                        match (&uid, &current.uid) {
                            (_, None) => return Err(IcalError::NoUid),
                            (None, Some(new)) => uid = Some(new.clone()),
                            (Some(seen), Some(new)) if seen != new => return Err(IcalError::MixedUids),
                            _ => {}
                        }
                        // The series (no RECURRENCE-ID) describes the invite best.
                        if events == 1 || (masters == 1 && !current.recurrence) {
                            first = std::mem::take(&mut current);
                        }
                    }
                    continue;
                }
                _ => {}
            }
            match depth.as_slice() {
                [calendar] if calendar == "VCALENDAR" && prop.name == "METHOD" => {
                    method = Some(prop.value.trim().to_ascii_uppercase());
                }
                [calendar, event] if calendar == "VCALENDAR" && event == "VEVENT" => current.take(&prop),
                _ => {}
            }
        }

        if !saw_calendar {
            return Err(IcalError::NotACalendar);
        }
        if events == 0 {
            return Err(IcalError::NoEvent);
        }
        Ok(Self {
            method: match method.as_deref() {
                Some("REQUEST") => Method::Request,
                Some("CANCEL") => Method::Cancel,
                other => Method::Other(other.unwrap_or("none").to_owned()),
            },
            uid: uid.ok_or(IcalError::NoUid)?,
            sequence: first.sequence,
            summary: first.summary,
            starts: first.starts,
            organizer: first.organizer,
            attendees: first.attendees,
            only_occurrences: masters == 0,
            raw: text.to_owned(),
        })
    }

    /// The calendar object to store: the invitation without `METHOD`, which only belongs in
    /// a message (RFC 4791 §4.1), with CRLF line ends.
    #[must_use]
    pub fn stored(&self) -> String {
        let mut out = String::with_capacity(self.raw.len());
        let mut skipping = false;
        for line in self.raw.lines() {
            let line = line.trim_end_matches('\r');
            if line.starts_with([' ', '\t']) {
                if !skipping {
                    out.push_str(line);
                    out.push_str("\r\n");
                }
                continue;
            }
            skipping = line.len() >= 7 && line[..7].eq_ignore_ascii_case("METHOD:");
            if !skipping && !line.is_empty() {
                out.push_str(line);
                out.push_str("\r\n");
            }
        }
        out
    }
}

/// The organiser of a stored object, to check that an update comes from the same person.
#[must_use]
pub fn organizer_of(stored: &str) -> Option<String> {
    Invite::parse(stored).ok().and_then(|invite| invite.organizer)
}

/// The sequence of a stored object; an older update must not replace a newer one.
#[must_use]
pub fn sequence_of(stored: &str) -> Option<i64> {
    Invite::parse(stored).ok().map(|invite| invite.sequence)
}

/// Whether a stored object is the event with this UID, without parsing all of it.
#[must_use]
pub fn has_uid(stored: &str, uid: &str) -> bool {
    unfold(stored)
        .iter()
        .any(|line| Property::parse(line).is_some_and(|prop| prop.name == "UID" && prop.value.trim() == uid))
}

/// An attendee's answer (RFC 5545 `PARTSTAT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Partstat {
    NeedsAction,
    Accepted,
    Declined,
    Tentative,
    /// `DELEGATED` and the like, which apps rarely write and we don't send on.
    Other(String),
}

impl Partstat {
    fn parse(value: &str) -> Self {
        match value.to_ascii_uppercase().as_str() {
            "NEEDS-ACTION" => Self::NeedsAction,
            "ACCEPTED" => Self::Accepted,
            "DECLINED" => Self::Declined,
            "TENTATIVE" => Self::Tentative,
            other => Self::Other(other.to_owned()),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::NeedsAction => "NEEDS-ACTION",
            Self::Accepted => "ACCEPTED",
            Self::Declined => "DECLINED",
            Self::Tentative => "TENTATIVE",
            Self::Other(other) => other,
        }
    }

    /// An answer worth telling the organiser.
    #[must_use]
    pub fn is_answer(&self) -> bool {
        matches!(self, Self::Accepted | Self::Declined | Self::Tentative)
    }

    /// As a mail subject starts: `Accepted: Q1 budget review`.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Accepted => "Accepted",
            Self::Declined => "Declined",
            Self::Tentative => "Maybe",
            Self::NeedsAction => "No answer",
            Self::Other(other) => other,
        }
    }
}

impl From<&str> for Partstat {
    fn from(value: &str) -> Self {
        Self::parse(value)
    }
}

/// The series' properties (the first VEVENT without RECURRENCE-ID), unfolded.
fn master(stored: &str) -> Vec<String> {
    let mut depth: Vec<String> = Vec::new();
    let mut event: Vec<String> = Vec::new();
    for line in unfold(stored) {
        let Some(prop) = Property::parse(&line) else {
            continue;
        };
        match prop.name.as_str() {
            "BEGIN" => depth.push(prop.value.trim().to_ascii_uppercase()),
            "END" => {
                let at_event = depth.len() == 2 && depth[1] == "VEVENT";
                depth.pop();
                if at_event {
                    let recurrence = event
                        .iter()
                        .any(|line| Property::parse(line).is_some_and(|p| p.name == "RECURRENCE-ID"));
                    if !recurrence {
                        return event;
                    }
                    event.clear();
                }
            }
            _ if depth.len() == 2 && depth[0] == "VCALENDAR" && depth[1] == "VEVENT" => event.push(line),
            _ => {}
        }
    }
    Vec::new()
}

/// The answer of the first of `addresses` listed as an attendee of the series, with that address.
#[must_use]
pub fn answer_of(stored: &str, addresses: &[String]) -> Option<(String, Partstat)> {
    master(stored).iter().find_map(|line| {
        let prop = Property::parse(line).filter(|prop| prop.name == "ATTENDEE")?;
        let address = mailto(prop.value).filter(|address| addresses.contains(address))?;
        let partstat = prop.param("PARTSTAT").map_or(Partstat::NeedsAction, Partstat::parse);
        Some((address, partstat))
    })
}

/// The `METHOD:REPLY` telling the organiser `attendee`'s answer, or `None` if the stored object
/// has no series, UID or organiser. `stamp` is now, as `20261205T070000Z`.
#[must_use]
pub fn reply(stored: &str, attendee: &str, partstat: &Partstat, stamp: &str) -> Option<String> {
    let event = master(stored);
    let property = |name: &str| {
        event
            .iter()
            .find(|line| Property::parse(line).is_some_and(|prop| prop.name == name))
    };
    let uid = property("UID")?;
    let organizer = property("ORGANIZER")?;
    let name = event.iter().find_map(|line| {
        let prop = Property::parse(line).filter(|prop| prop.name == "ATTENDEE")?;
        (mailto(prop.value).as_deref() == Some(attendee))
            .then(|| prop.param("CN"))
            .flatten()
            .filter(|name| !name.contains(['"', ';', ':', ',']))
            .map(str::to_owned)
    });

    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".to_owned(),
        "PRODID:-//Stamba//Mail dashboard//EN".to_owned(),
        "METHOD:REPLY".to_owned(),
        "BEGIN:VEVENT".to_owned(),
        uid.clone(),
    ];
    lines.extend(property("SEQUENCE").cloned());
    lines.push(format!("DTSTAMP:{stamp}"));
    lines.push(organizer.clone());
    lines.push(match name {
        Some(name) => format!("ATTENDEE;CN={name};PARTSTAT={}:mailto:{attendee}", partstat.as_str()),
        None => format!("ATTENDEE;PARTSTAT={}:mailto:{attendee}", partstat.as_str()),
    });
    lines.extend(property("SUMMARY").cloned());
    lines.extend(["END:VEVENT".to_owned(), "END:VCALENDAR".to_owned()]);

    let mut out = String::new();
    for line in &lines {
        fold(line, &mut out);
    }
    Some(out)
}

/// Writes one content line folded at 75 octets (RFC 5545 §3.1), never inside a character.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out.push_str("\r\n");
}

#[derive(Debug, Default)]
struct EventFields {
    uid: Option<String>,
    sequence: i64,
    summary: Option<String>,
    starts: Option<String>,
    organizer: Option<String>,
    attendees: Vec<String>,
    recurrence: bool,
}

impl EventFields {
    fn take(&mut self, prop: &Property<'_>) {
        match prop.name.as_str() {
            "UID" => self.uid = Some(prop.value.trim().to_owned()),
            "SEQUENCE" => self.sequence = prop.value.trim().parse().unwrap_or(0),
            "SUMMARY" => self.summary = Some(unescape(prop.value)).filter(|s| !s.is_empty()),
            "DTSTART" => self.starts = readable_start(prop),
            "ORGANIZER" => self.organizer = mailto(prop.value),
            "ATTENDEE" => self.attendees.extend(mailto(prop.value)),
            "RECURRENCE-ID" => self.recurrence = true,
            _ => {}
        }
    }
}

/// One content line: `NAME;PARAM=x;PARAM="y:z":value`.
struct Property<'a> {
    name: String,
    params: &'a str,
    value: &'a str,
}

impl<'a> Property<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let mut quoted = false;
        let mut name_end = None;
        for (i, c) in line.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ';' if name_end.is_none() => name_end = Some(i),
                ':' if !quoted => {
                    let name_end = name_end.unwrap_or(i);
                    return Some(Self {
                        name: line[..name_end].trim().to_ascii_uppercase(),
                        params: line.get(name_end + 1..i).unwrap_or(""),
                        value: &line[i + 1..],
                    });
                }
                _ => {}
            }
        }
        None
    }

    fn param(&self, wanted: &str) -> Option<&'a str> {
        self.params.split(';').find_map(|param| {
            let (key, value) = param.split_once('=')?;
            key.trim()
                .eq_ignore_ascii_case(wanted)
                .then(|| value.trim().trim_matches('"'))
        })
    }
}

/// Joins folded lines: a line starting with a space or tab continues the previous one.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

fn mailto(value: &str) -> Option<String> {
    let value = value.trim();
    let address = value
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("mailto:"))
        .map(|_| &value[7..])?;
    let address = address.trim().to_lowercase();
    address.contains('@').then_some(address)
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_owned()
}

/// `Tue 8 Dec 2026, 14:00 Africa/Harare`, `… 12:00 UTC`, or `Tue 8 Dec 2026, all day`. The zone
/// is named, not converted: the dashboard can't know where the reader is.
fn readable_start(prop: &Property<'_>) -> Option<String> {
    let value = prop.value.trim();
    if value.len() == 8 {
        let date = civil::Date::strptime("%Y%m%d", value).ok()?;
        return Some(format!("{}, all day", date.strftime("%a %-d %b %Y")));
    }
    let (local, utc) = match value.strip_suffix(['Z', 'z']) {
        Some(local) => (local, true),
        None => (value, false),
    };
    let at = civil::DateTime::strptime("%Y%m%dT%H%M%S", local).ok()?;
    let zone = if utc { Some("UTC") } else { prop.param("TZID") };
    let text = at.strftime("%a %-d %b %Y, %H:%M").to_string();
    Some(match zone {
        Some(zone) => format!("{text} {zone}"),
        None => text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOGLE: &str = "BEGIN:VCALENDAR\r\nPRODID:-//Google Inc//Google Calendar 70.9054//EN\r\nVERSION:2.0\r\nCALSCALE:GREGORIAN\r\nMETHOD:REQUEST\r\nBEGIN:VTIMEZONE\r\nTZID:Africa/Harare\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0200\r\nTZNAME:CAT\r\nDTSTART:19700101T000000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nDTSTART;TZID=Africa/Harare:20261208T140000\r\nDTEND;TZID=Africa/Harare:20261208T150000\r\nDTSTAMP:20261205T070000Z\r\nORGANIZER;CN=Chipo Moyo:mailto:Chipo@Zimfin.co.zw\r\nUID:7kukuqrfedlm2f9t6bh6rt3dr4@google.com\r\nATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=\r\n TRUE;CN=farai@nyamhunga-consulting.com;X-NUM-GUESTS=0:mailto:farai@nyamhung\r\n a-consulting.com\r\nATTENDEE;CN=\"Moyo, Chipo\";PARTSTAT=ACCEPTED:mailto:chipo@zimfin.co.zw\r\nSEQUENCE:0\r\nSTATUS:CONFIRMED\r\nSUMMARY:Q1 budget review\\, with numbers\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:This is an event reminder\r\nTRIGGER:-P0DT0H10M0S\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_an_answer_and_writes_the_reply() {
        let farai = ["farai@nyamhunga-consulting.com".to_owned()];
        let stored = Invite::parse(GOOGLE).unwrap().stored();
        assert_eq!(
            answer_of(&stored, &farai),
            Some((farai[0].clone(), Partstat::NeedsAction))
        );

        let accepted = stored.replace("PARTSTAT=NEEDS-ACTION", "PARTSTAT=ACCEPTED");
        let (address, answer) = answer_of(&accepted, &farai).unwrap();
        assert_eq!(answer, Partstat::Accepted);

        let reply = reply(&accepted, &address, &answer, "20261205T080000Z").unwrap();
        let parsed = Invite::parse(&reply).unwrap();
        assert_eq!(parsed.method, Method::Other("REPLY".into()));
        assert_eq!(parsed.uid, "7kukuqrfedlm2f9t6bh6rt3dr4@google.com");
        assert_eq!(parsed.organizer.as_deref(), Some("chipo@zimfin.co.zw"));
        assert_eq!(parsed.attendees, farai, "only the one answering");
        assert_eq!(
            answer_of(&reply, &farai).map(|(_, answer)| answer),
            Some(Partstat::Accepted)
        );
        assert!(reply.contains("CN=farai@nyamhunga-consulting.com;PARTSTAT=ACCEPTED"));
        assert!(reply.lines().all(|line| line.len() <= 76), "folded");
        assert!(!reply.contains("VALARM"), "the person's reminders stay private");
    }

    #[test]
    fn reads_a_google_invitation() {
        let invite = Invite::parse(GOOGLE).unwrap();
        assert_eq!(invite.method, Method::Request);
        assert_eq!(invite.uid, "7kukuqrfedlm2f9t6bh6rt3dr4@google.com");
        assert_eq!(invite.summary.as_deref(), Some("Q1 budget review, with numbers"));
        assert_eq!(invite.organizer.as_deref(), Some("chipo@zimfin.co.zw"));
        assert_eq!(
            invite.attendees,
            ["farai@nyamhunga-consulting.com", "chipo@zimfin.co.zw"]
        );
        assert_eq!(invite.starts.as_deref(), Some("Tue 8 Dec 2026, 14:00 Africa/Harare"));
        assert!(!invite.only_occurrences);
    }

    #[test]
    fn the_stored_object_drops_only_the_method() {
        let stored = Invite::parse(GOOGLE).unwrap().stored();
        assert!(!stored.contains("METHOD"));
        assert!(stored.contains("BEGIN:VALARM"), "the organiser's reminder stays");
        assert!(stored.contains("RSVP=\r\n TRUE"), "folded lines are kept as sent");
        assert_eq!(GOOGLE.len() - stored.len(), "METHOD:REQUEST\r\n".len());
        assert!(has_uid(&stored, "7kukuqrfedlm2f9t6bh6rt3dr4@google.com"));
        assert_eq!(organizer_of(&stored).as_deref(), Some("chipo@zimfin.co.zw"));
    }

    #[test]
    fn reads_a_cancellation_and_its_sequence() {
        let cancel = GOOGLE
            .replace("METHOD:REQUEST", "METHOD:CANCEL")
            .replace("SEQUENCE:0", "SEQUENCE:2");
        let invite = Invite::parse(&cancel).unwrap();
        assert_eq!(invite.method, Method::Cancel);
        assert_eq!(invite.sequence, 2);
    }

    #[test]
    fn an_occurrence_change_is_told_apart_from_the_series() {
        let one = GOOGLE.replace(
            "SEQUENCE:0",
            "RECURRENCE-ID;TZID=Africa/Harare:20261215T140000\r\nSEQUENCE:1",
        );
        assert!(Invite::parse(&one).unwrap().only_occurrences);
    }

    #[test]
    fn utc_all_day_and_reply_invitations() {
        let utc =
            "BEGIN:VCALENDAR\nMETHOD:REPLY\nBEGIN:VEVENT\nUID:a\nDTSTART:20261208T120000Z\nEND:VEVENT\nEND:VCALENDAR\n";
        let invite = Invite::parse(utc).unwrap();
        assert_eq!(invite.method, Method::Other("REPLY".into()));
        assert_eq!(invite.starts.as_deref(), Some("Tue 8 Dec 2026, 12:00 UTC"));
        let all_day = utc.replace("DTSTART:20261208T120000Z", "DTSTART;VALUE=DATE:20261208");
        assert_eq!(
            Invite::parse(&all_day).unwrap().starts.as_deref(),
            Some("Tue 8 Dec 2026, all day")
        );
    }

    #[test]
    fn refuses_what_is_not_one_event() {
        assert_eq!(Invite::parse("hello").unwrap_err(), IcalError::NotACalendar);
        assert_eq!(
            Invite::parse("BEGIN:VCALENDAR\nMETHOD:REQUEST\nEND:VCALENDAR\n").unwrap_err(),
            IcalError::NoEvent
        );
        let two = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nEND:VEVENT\nEND:VCALENDAR\n";
        assert_eq!(Invite::parse(two).unwrap_err(), IcalError::MixedUids);
    }
}
