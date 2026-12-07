//! Builds the export file from a plan: mbox files or `.eml` files in a zip, or the Maildir
//! itself in a `.tar.gz`, with calendars and contacts if asked. Written to a `.part` file and
//! renamed when complete, so a half-built file is never offered for download.

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::dav::{self, Collection};
use super::maildir::{self, Folder, Message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// One mbox file per folder, in a zip.
    Mbox,
    /// The Maildir folders as they are, flags in the file names, in a `.tar.gz`.
    Maildir,
    /// One `.eml` file per message, in a zip.
    Eml,
}

impl Format {
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mbox | Self::Eml => "zip",
            Self::Maildir => "tar.gz",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("couldn't write the zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the mailbox has no folder `{0}`")]
    UnknownFolder(String),
    #[error("no folders were picked")]
    NoFolders,
}

/// What to put in the file.
#[derive(Debug, Clone)]
pub struct Plan {
    pub format: Format,
    /// The mailbox folder (its Inbox).
    pub maildir: PathBuf,
    /// Folder ids as [`maildir::Folder::id`] gives them.
    pub folders: Vec<String>,
    /// Only mail delivered at or after this, in Unix seconds.
    pub since: Option<i64>,
    /// The mailbox's folder in Radicale, when calendars or contacts are wanted.
    pub dav: Option<PathBuf>,
    pub calendars: bool,
    pub contacts: bool,
    /// The folder everything sits in inside the archive, such as `farai_at_x-2026-12-07`.
    pub top: String,
    pub out: PathBuf,
}

/// The finished file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub bytes: u64,
    pub sha256: String,
    pub messages: u64,
    /// Messages Dovecot deleted while the export ran.
    pub skipped: u64,
    pub calendars: u32,
    pub address_books: u32,
}

/// How far the build is, for the dialog's progress bar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub percent: u8,
    pub step: String,
}

/// The share of the bar for packing; hashing the file takes the rest.
const PACKING_PERCENT: u64 = 95;

struct Reporter<'a> {
    total: u64,
    done: u64,
    last: Progress,
    report: &'a mut dyn FnMut(Progress),
}

impl Reporter<'_> {
    fn step(&mut self, step: String) {
        self.send(step, self.percent());
    }

    fn advance(&mut self) {
        self.done += 1;
        let percent = self.percent();
        if percent != self.last.percent {
            self.send(self.last.step.clone(), percent);
        }
    }

    fn percent(&self) -> u8 {
        let percent = (self.done * PACKING_PERCENT).checked_div(self.total).unwrap_or(0);
        u8::try_from(percent.min(100)).unwrap_or(100)
    }

    fn send(&mut self, step: String, percent: u8) {
        self.last = Progress { percent, step };
        (self.report)(self.last.clone());
    }
}

/// Builds the file. `report` is called whenever the percentage or the step changes.
pub fn build(plan: &Plan, report: &mut dyn FnMut(Progress)) -> Result<Built, ExportError> {
    let part = plan.out.with_extension("part");
    let result = write(plan, &part, report).and_then(|built| {
        std::fs::rename(&part, &plan.out)?;
        Ok(built)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn write(plan: &Plan, part: &Path, report: &mut dyn FnMut(Progress)) -> Result<Built, ExportError> {
    if plan.folders.is_empty() {
        return Err(ExportError::NoFolders);
    }
    let all = maildir::folders(&plan.maildir)?;
    let mut picked = Vec::new();
    for id in &plan.folders {
        let folder = all
            .iter()
            .find(|folder| folder.id == *id)
            .ok_or_else(|| ExportError::UnknownFolder(id.clone()))?;
        picked.push((folder.clone(), folder.messages(plan.since)?));
    }
    let collections: Vec<Collection> = match &plan.dav {
        Some(user) => dav::collections(user)?
            .into_iter()
            .filter(|collection| match collection.kind {
                dav::Kind::Calendar => plan.calendars,
                dav::Kind::AddressBook => plan.contacts,
            })
            .collect(),
        None => Vec::new(),
    };

    let total = picked.iter().map(|(_, messages)| messages.len() as u64).sum::<u64>() + collections.len() as u64;
    let mut reporter = Reporter {
        total,
        done: 0,
        last: Progress::default(),
        report,
    };
    if let Some(parent) = part.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = BufWriter::new(File::create(part)?);
    let counts = match plan.format {
        Format::Mbox | Format::Eml => write_zip(plan, file, &picked, &collections, &mut reporter)?,
        Format::Maildir => write_tar(plan, file, &picked, &collections, &mut reporter)?,
    };

    reporter.step("Checking the file".to_owned());
    let (bytes, sha256) = digest(part)?;
    reporter.send(reporter.last.step.clone(), 100);
    Ok(Built {
        bytes,
        sha256,
        messages: counts.messages,
        skipped: counts.skipped,
        calendars: u32::try_from(
            collections
                .iter()
                .filter(|collection| collection.kind == dav::Kind::Calendar)
                .count(),
        )
        .unwrap_or(u32::MAX),
        address_books: u32::try_from(
            collections
                .iter()
                .filter(|collection| collection.kind == dav::Kind::AddressBook)
                .count(),
        )
        .unwrap_or(u32::MAX),
    })
}

#[derive(Default)]
struct Counts {
    messages: u64,
    skipped: u64,
}

fn write_zip(
    plan: &Plan,
    file: BufWriter<File>,
    picked: &[(Folder, Vec<Message>)],
    collections: &[Collection],
    reporter: &mut Reporter<'_>,
) -> Result<Counts, ExportError> {
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true)
        .unix_permissions(0o644);
    let mut counts = Counts::default();
    for (folder, messages) in picked {
        reporter.step(format!("Packing {}", folder.name));
        if plan.format == Format::Mbox {
            zip.start_file(format!("{}/{}.mbox", plan.top, folder.file_name()), options)?;
        }
        for message in messages {
            let Some(body) = read(folder, message)? else {
                counts.skipped += 1;
                reporter.advance();
                continue;
            };
            if plan.format == Format::Mbox {
                write_mbox_entry(&mut zip, message, &body)?;
            } else {
                let name = format!("{}/{}/{}.eml", plan.top, folder.file_name(), message.unique());
                zip.start_file(name, options)?;
                zip.write_all(&body)?;
            }
            counts.messages += 1;
            reporter.advance();
        }
    }
    if !collections.is_empty() {
        reporter.step("Adding calendars and contacts".to_owned());
    }
    for collection in collections {
        zip.start_file(format!("{}/{}", plan.top, collection.path_in_archive()), options)?;
        zip.write_all(collection.export()?.as_bytes())?;
        reporter.advance();
    }
    zip.finish()?
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
        .sync_all()?;
    Ok(counts)
}

fn write_tar(
    plan: &Plan,
    file: BufWriter<File>,
    picked: &[(Folder, Vec<Message>)],
    collections: &[Collection],
    reporter: &mut Reporter<'_>,
) -> Result<Counts, ExportError> {
    let mut tar = tar::Builder::new(GzEncoder::new(file, Compression::default()));
    let mut counts = Counts::default();
    for (folder, messages) in picked {
        reporter.step(format!("Packing {}", folder.name));
        let dir = if folder.id == maildir::INBOX {
            format!("{}/Maildir", plan.top)
        } else {
            format!("{}/Maildir/{}", plan.top, folder.id)
        };
        for sub in ["cur", "new", "tmp"] {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o700);
            header.set_size(0);
            tar.append_data(&mut header, format!("{dir}/{sub}/"), io::empty())?;
        }
        for message in messages {
            let Some(body) = read(folder, message)? else {
                counts.skipped += 1;
                reporter.advance();
                continue;
            };
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o600);
            header.set_mtime(u64::try_from(message.delivered).unwrap_or(0));
            tar.append_data(
                &mut header,
                format!("{dir}/{}/{}", message.sub, message.name),
                body.as_slice(),
            )?;
            counts.messages += 1;
            reporter.advance();
        }
    }
    if !collections.is_empty() {
        reporter.step("Adding calendars and contacts".to_owned());
    }
    for collection in collections {
        let text = collection.export()?;
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        tar.append_data(
            &mut header,
            format!("{}/{}", plan.top, collection.path_in_archive()),
            text.as_bytes(),
        )?;
        reporter.advance();
    }
    tar.into_inner()?
        .finish()?
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
        .sync_all()?;
    Ok(counts)
}

/// The message's bytes, or `None` if Dovecot deleted it meanwhile. A flag change renames the
/// file (and may move it from `new` to `cur`), so a missing one is looked for by its unique part.
fn read(folder: &Folder, message: &Message) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(&message.path) {
        Ok(body) => return Ok(Some(body)),
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        Err(_) => {}
    }
    let moved = folder
        .messages(None)?
        .into_iter()
        .find(|other| other.unique() == message.unique());
    match moved.map(|other| std::fs::read(other.path)) {
        Some(Ok(body)) => Ok(Some(body)),
        Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(None),
    }
}

/// One message in mboxrd form: a `From ` line, the message with every line that starts with
/// `>*From ` given one more `>`, then a blank line.
fn write_mbox_entry(out: &mut impl Write, message: &Message, body: &[u8]) -> io::Result<()> {
    let sender = return_path(body).unwrap_or_else(|| "MAILER-DAEMON".to_owned());
    let date = laravel::time::Timestamp::from_second(message.delivered)
        .unwrap_or(laravel::time::Timestamp::UNIX_EPOCH)
        .strftime("%a %b %e %H:%M:%S %Y");
    writeln!(out, "From {sender} {date}")?;
    for line in body.split_inclusive(|&byte| byte == b'\n') {
        if line
            .iter()
            .skip_while(|&&byte| byte == b'>')
            .take(5)
            .eq(b"From ".iter())
        {
            out.write_all(b">")?;
        }
        out.write_all(line)?;
    }
    if !body.ends_with(b"\n") {
        out.write_all(b"\n")?;
    }
    out.write_all(b"\n")
}

/// The envelope sender DMS records in `Return-Path`, for the mbox `From ` line.
fn return_path(body: &[u8]) -> Option<String> {
    let headers = body
        .split(|&byte| byte == b'\n')
        .take_while(|line| !line.trim_ascii().is_empty());
    for line in headers {
        let line = String::from_utf8_lossy(line);
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("return-path") {
            let address = value.trim().trim_start_matches('<').trim_end_matches('>');
            if !address.is_empty() && !address.contains(char::is_whitespace) {
                return Some(address.to_owned());
            }
        }
    }
    None
}

fn digest(path: &Path) -> io::Result<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    let mut bytes = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        bytes += read as u64;
    }
    Ok((bytes, hex::encode(hasher.finalize())))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn plan(root: &Path, format: Format) -> Plan {
        super::super::maildir::tests::mailbox(&root.join("mail"));
        super::super::dav::tests::user_folder(&root.join("dav"));
        Plan {
            format,
            maildir: root.join("mail"),
            folders: vec![maildir::INBOX.to_owned(), ".Sent".to_owned()],
            since: None,
            dav: Some(root.join("dav")),
            calendars: true,
            contacts: false,
            top: "farai_at_x-2026-12-07".to_owned(),
            out: root.join("out").join(format!("export.{}", format.extension())),
        }
    }

    fn unzip(path: &Path) -> BTreeMap<String, String> {
        let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
        (0..archive.len())
            .map(|at| {
                let mut entry = archive.by_index(at).unwrap();
                let mut text = String::new();
                entry.read_to_string(&mut text).unwrap();
                (entry.name().to_owned(), text)
            })
            .collect()
    }

    #[test]
    fn mbox_has_one_file_per_folder_with_from_lines_escaped() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan(dir.path(), Format::Mbox);
        let mut steps = Vec::new();
        let built = build(&plan, &mut |progress| steps.push(progress)).unwrap();

        assert_eq!((built.messages, built.calendars, built.address_books), (3, 1, 0));
        assert_eq!(built.bytes, std::fs::metadata(&plan.out).unwrap().len());
        assert_eq!(built.sha256, digest(&plan.out).unwrap().1);
        assert!(!plan.out.with_extension("part").exists());
        assert_eq!(steps.last().unwrap().percent, 100);
        assert!(steps.iter().any(|step| step.step == "Packing Sent"));

        let files = unzip(&plan.out);
        assert_eq!(
            files.keys().collect::<Vec<_>>(),
            [
                "farai_at_x-2026-12-07/Inbox.mbox",
                "farai_at_x-2026-12-07/Sent.mbox",
                "farai_at_x-2026-12-07/calendars/personal.ics"
            ]
        );
        let inbox = &files["farai_at_x-2026-12-07/Inbox.mbox"];
        assert!(inbox.starts_with("From MAILER-DAEMON Mon Nov 30 "), "{inbox}");
        assert!(
            inbox.contains("\n>From the top: figures.\n"),
            "a body line starting From is escaped"
        );
        assert_eq!(inbox.matches("\nFrom ").count(), 1, "the second message's From line");
    }

    #[test]
    fn eml_has_one_file_per_message() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan(dir.path(), Format::Eml);
        plan.since = Some(1_796_040_000);
        let built = build(&plan, &mut |_| {}).unwrap();
        assert_eq!(built.messages, 2, "the old Inbox message is left out");
        let files = unzip(&plan.out);
        assert!(files.contains_key("farai_at_x-2026-12-07/Inbox/1796100000.M2P1.mail,S=40.eml"));
        assert!(files.contains_key("farai_at_x-2026-12-07/Sent/1796050000.M3P1.mail.eml"));
    }

    #[test]
    fn maildir_keeps_folders_and_flags() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan(dir.path(), Format::Maildir);
        build(&plan, &mut |_| {}).unwrap();
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(File::open(&plan.out).unwrap()));
        let names: Vec<String> = archive
            .entries()
            .unwrap()
            .map(|entry| entry.unwrap().path().unwrap().display().to_string())
            .collect();
        assert!(names.contains(&"farai_at_x-2026-12-07/Maildir/cur/1796000000.M1P1.mail,S=60:2,S".to_owned()));
        assert!(names.contains(&"farai_at_x-2026-12-07/Maildir/.Sent/cur/1796050000.M3P1.mail:2,S".to_owned()));
        assert!(names.contains(&"farai_at_x-2026-12-07/Maildir/.Sent/tmp/".to_owned()));
        assert!(!names.iter().any(|name| name.contains("Junk")), "only picked folders");
    }

    #[test]
    fn an_unknown_folder_fails_and_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan(dir.path(), Format::Mbox);
        plan.folders.push("../../etc".to_owned());
        assert!(matches!(build(&plan, &mut |_| {}), Err(ExportError::UnknownFolder(_))));
        assert!(!plan.out.exists());
        assert!(!plan.out.with_extension("part").exists());
    }

    #[test]
    fn a_message_renamed_by_a_flag_change_is_still_found() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan(dir.path(), Format::Eml);
        let inbox = maildir::folders(&plan.maildir).unwrap().remove(0);
        let message = inbox.messages(None).unwrap().remove(1);
        let renamed = plan.maildir.join("cur").join(format!("{}:2,S", message.unique()));
        std::fs::rename(&message.path, renamed).unwrap();
        assert!(read(&inbox, &message).unwrap().is_some());
        std::fs::remove_file(plan.maildir.join("cur").join(format!("{}:2,S", message.unique()))).unwrap();
        assert!(read(&inbox, &message).unwrap().is_none(), "deleted: skipped");
    }

    #[test]
    fn finds_the_envelope_sender() {
        assert_eq!(
            return_path(b"Return-Path: <cfo@zimfin.co.zw>\nFrom: x\n\nReturn-Path: <no>\n").as_deref(),
            Some("cfo@zimfin.co.zw")
        );
        assert_eq!(return_path(b"Subject: x\n\nReturn-Path: <body@x>\n"), None);
    }
}
