use laravel::http::Download;
use laravel::prelude::*;

use super::{LogFilters, LogLine, LogRow, Reach, matching};
use crate::models::{Direction, User};

/// 30 days of a small server fit easily; this only stops a runaway export.
const EXPORT_ROWS: u64 = 100_000;

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<LogFilters>,
) -> laravel::Result<Download> {
    let reach = Reach::of(&user).await?;
    let lines = matching(&filters, &reach).limit(EXPORT_ROWS).get::<LogLine>().await?;

    let mut csv = String::from(
        "time,direction,from,to,subject,status,queue_id,server_reply,attempts,received_from,delivered_to,signed_in_as,checks,spam_filter,size_bytes\r\n",
    );
    for row in lines.into_iter().map(LogRow::from) {
        let cells = [
            row.at.to_string(),
            match row.direction {
                Direction::Incoming => "in".to_owned(),
                Direction::Outgoing => "out".to_owned(),
            },
            row.from.unwrap_or_default(),
            row.to.unwrap_or_default(),
            row.subject.unwrap_or_default(),
            row.status.to_owned(),
            row.queue_id.unwrap_or_default(),
            row.reply.unwrap_or_default(),
            row.attempts.map_or_default(|n| n.to_string()),
            row.received_from.unwrap_or_default(),
            row.delivered_to.unwrap_or_default(),
            row.signed_in_as.unwrap_or_default(),
            row.checks.unwrap_or_default(),
            row.spam.unwrap_or_default(),
            row.size.map_or_default(|n| n.to_string()),
        ];
        let line: Vec<String> = cells.iter().map(|cell| cell_text(cell)).collect();
        csv.push_str(&line.join(","));
        csv.push_str("\r\n");
    }

    Ok(Download::new("mail-log.csv", csv))
}

/// Quotes a CSV cell. Subjects and addresses come from strangers' mail, so a leading `=`, `+`,
/// `-` or `@` is defused with `'`: a spreadsheet would otherwise run it as a formula.
fn cell_text(value: &str) -> String {
    let defused = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if defused.contains([',', '"', '\n', '\r']) || defused != value {
        format!("\"{}\"", defused.replace('"', "\"\""))
    } else {
        defused
    }
}

#[cfg(test)]
mod tests {
    use super::cell_text;

    #[test]
    fn cells_are_quoted_and_formulas_defused() {
        assert_eq!(cell_text("plain"), "plain");
        assert_eq!(cell_text("Hello, \"Rudo\""), "\"Hello, \"\"Rudo\"\"\"");
        assert_eq!(cell_text("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(cell_text("@SUM(A1)"), "\"'@SUM(A1)\"");
    }
}
