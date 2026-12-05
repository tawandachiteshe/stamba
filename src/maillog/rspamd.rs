//! Rspamd's one line per scanned message (`rspamd_task_write_log`), joined to Postfix's by queue ID.

#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    pub queue_id: String,
    /// `no action`, `add header`, `rewrite subject`, `greylist`, `soft reject` or `reject`.
    pub action: String,
    pub score: f64,
    pub threshold: f64,
    pub symbols: Vec<String>,
}

impl Scan {
    /// What the receiving checks found, in words: `SPF pass, DKIM pass, DMARC pass`. Outgoing
    /// mail has none of these, only `DKIM signed`.
    #[must_use]
    pub fn checks(&self) -> String {
        let has = |name: &str| self.symbols.iter().any(|symbol| symbol == name);
        let pick = |options: &[(&str, &'static str)]| options.iter().find(|(name, _)| has(name)).map(|(_, word)| *word);
        let mut parts = Vec::new();
        if let Some(spf) = pick(&[
            ("R_SPF_ALLOW", "pass"),
            ("R_SPF_FAIL", "fail"),
            ("R_SPF_SOFTFAIL", "softfail"),
            ("R_SPF_NEUTRAL", "neutral"),
            ("R_SPF_NA", "none"),
            ("R_SPF_DNSFAIL", "DNS error"),
        ]) {
            parts.push(format!("SPF {spf}"));
        }
        if let Some(dkim) = pick(&[
            ("R_DKIM_ALLOW", "pass"),
            ("R_DKIM_REJECT", "fail"),
            ("R_DKIM_TEMPFAIL", "DNS error"),
            ("R_DKIM_NA", "none"),
        ]) {
            parts.push(format!("DKIM {dkim}"));
        } else if has("DKIM_SIGNED") {
            parts.push("DKIM signed".to_owned());
        }
        if let Some(dmarc) = pick(&[
            ("DMARC_POLICY_ALLOW", "pass"),
            ("DMARC_POLICY_REJECT", "fail"),
            ("DMARC_POLICY_QUARANTINE", "fail"),
            ("DMARC_POLICY_SOFTFAIL", "fail"),
            ("DMARC_NA", "none"),
        ]) {
            parts.push(format!("DMARC {dmarc}"));
        }
        parts.join(", ")
    }

    /// `Spam score 3.9 of 11`.
    #[must_use]
    pub fn verdict(&self) -> String {
        format!(
            "{}, spam score {} of {}",
            self.action,
            trim(self.score),
            trim(self.threshold)
        )
    }
}

/// Actions after which mail is spam: filed in Junk, subject rewritten, or refused.
const SPAM_ACTIONS: [&str; 4] = ["add header", "rewrite subject", "soft reject", "reject"];

/// Reads back [`Scan::verdict`] as stored: whether Rspamd took the message for spam.
#[must_use]
pub fn is_spam(verdict: &str) -> bool {
    let action = verdict.split_once(',').map_or(verdict, |(action, _)| action);
    SPAM_ACTIONS.contains(&action)
}

/// Reads back [`Scan::checks`] as stored: whether a DKIM signature verified.
#[must_use]
pub fn dkim_passed(checks: &str) -> bool {
    checks.split(", ").any(|check| check == "DKIM pass")
}

fn trim(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[must_use]
pub fn scan(line: &str) -> Option<Scan> {
    let (_, rest) = line.split_once("rspamd_task_write_log: ")?;
    let queue_id = between(rest, "qid: <", ">")?.to_owned();
    if queue_id == "undef" {
        return None;
    }
    // `(default: F (no action): [3.90/11.00] [SYM(0.00){...},SYM2(...)]),`
    let verdict = rest.split_once("(default: ")?.1;
    let action = between(verdict, "(", ")")?.to_owned();
    let (score, threshold) = between(verdict, ": [", "]")?.split_once('/')?;
    let symbols = between(verdict, "] [", "]),")
        .unwrap_or_default()
        .split("},")
        .filter_map(|symbol| symbol.split('(').next())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();

    Some(Scan {
        queue_id,
        action,
        score: score.parse().ok()?,
        threshold: threshold.parse().ok()?,
        symbols,
    })
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = text.find(start)? + start.len();
    let to = text[from..].find(end)? + from;
    Some(&text[from..to])
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/rspamd.log");

    #[test]
    fn reads_the_verdict_of_each_scanned_message() {
        let scans: Vec<Scan> = FIXTURE.lines().filter_map(scan).collect();
        let delivered = scans.iter().find(|s| s.queue_id == "CFBCD2C788D7").unwrap();
        let rejected = scans.iter().find(|s| s.queue_id == "A8EF92C788E4").unwrap();
        let outgoing = scans.iter().find(|s| s.queue_id == "12A382C6CCBE").unwrap();

        assert_eq!(delivered.verdict(), "no action, spam score 3.9 of 11");
        assert!(delivered.symbols.contains(&"MISSING_MID".to_owned()));
        assert_eq!(rejected.verdict(), "reject, spam score 11 of 11");
        assert_eq!(outgoing.checks(), "DKIM signed");
    }

    #[test]
    fn names_the_authentication_results() {
        let scan = Scan {
            queue_id: "ABC123".into(),
            action: "no action".into(),
            score: -0.5,
            threshold: 11.0,
            symbols: ["R_SPF_ALLOW", "R_DKIM_ALLOW", "DMARC_POLICY_ALLOW"]
                .map(String::from)
                .to_vec(),
        };

        assert_eq!(scan.checks(), "SPF pass, DKIM pass, DMARC pass");
    }

    #[test]
    fn what_was_stored_reads_back() {
        let scans: Vec<Scan> = FIXTURE.lines().filter_map(scan).collect();
        let delivered = scans.iter().find(|s| s.queue_id == "CFBCD2C788D7").unwrap();
        let rejected = scans.iter().find(|s| s.queue_id == "A8EF92C788E4").unwrap();
        assert!(!is_spam(&delivered.verdict()));
        assert!(is_spam(&rejected.verdict()));
        assert!(dkim_passed("SPF pass, DKIM pass, DMARC fail"));
        assert!(!dkim_passed("SPF pass, DKIM fail"));
        assert!(!dkim_passed("DKIM signed"), "our own signature on outgoing mail");
    }
}
