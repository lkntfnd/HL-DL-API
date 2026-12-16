//! Operator wallet labels from `HLDL_LABELS_FILE`.
//!
//! Format: one `0xaddress,label` per line. Blank lines and lines whose first
//! non-blank character is `#` are ignored. Unicode format characters
//! (invisible characters and bidirectional overrides) are removed from the
//! label, which is then trimmed and must be 1-64 characters with no control
//! characters. A repeated address keeps its last label. Errors name the line
//! number only, never its content. Only a regular file of at most 8 MiB is
//! read, and a read that does not finish within 10 s is abandoned.

use std::{
    collections::HashMap,
    fmt,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, SystemTime},
};

use hldl_core::{Address, Store};

/// Largest accepted labels file.
pub const MAX_LABELS_BYTES: u64 = 8 * 1024 * 1024;
/// Most labels one file may hold.
pub const MAX_LABELS: usize = 100_000;
/// Longest label, in characters.
pub const MAX_LABEL_CHARS: usize = 64;
/// Longest a labels file read may take (a hung mount must not hang the server).
pub const READ_TIMEOUT: Duration = Duration::from_secs(10);

pub type Labels = HashMap<Address, Arc<str>>;

/// Why a labels file was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelsError {
    /// 1-based line number of the first invalid line.
    Line(usize),
    TooMany,
    TooLarge,
    NotUtf8,
    /// A directory, FIFO, device or socket.
    NotRegular,
    TimedOut,
    Io(std::io::ErrorKind),
}

impl fmt::Display for LabelsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Line(n) => write!(
                f,
                "line {n} is not `0xaddress,label` with a label of 1-{MAX_LABEL_CHARS} printable characters"
            ),
            Self::TooMany => write!(f, "holds more than {MAX_LABELS} labels"),
            Self::TooLarge => write!(f, "is larger than {MAX_LABELS_BYTES} bytes"),
            Self::NotUtf8 => f.write_str("is not valid UTF-8"),
            Self::NotRegular => f.write_str("is not a regular file"),
            Self::TimedOut => write!(f, "could not be read within {} s", READ_TIMEOUT.as_secs()),
            Self::Io(kind) => write!(f, "could not be read: {kind}"),
        }
    }
}

impl std::error::Error for LabelsError {}

/// Unicode format characters (general category Cf): invisible characters
/// and bidirectional overrides that can make one text look like another,
/// such as U+202E reversing the rest of an address. Unicode 15.1.
#[must_use]
pub fn is_format_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// The label without format characters and surrounding whitespace, if it
/// is then 1-64 characters with no control characters.
fn clean_label(raw: &str) -> Option<String> {
    let stripped: String = raw.chars().filter(|c| !is_format_char(*c)).collect();
    let label = stripped.trim();
    let n = label.chars().count();
    ((1..=MAX_LABEL_CHARS).contains(&n) && !label.chars().any(char::is_control))
        .then(|| label.to_owned())
}

/// Parses the text of a labels file.
pub fn parse_labels(text: &str) -> Result<Labels, LabelsError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Labels::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || LabelsError::Line(i + 1);
        let (addr, label) = line.split_once(',').ok_or_else(bad)?;
        let addr: Address = addr.trim().parse().map_err(|_| bad())?;
        let label = clean_label(label).ok_or_else(bad)?;
        if out.len() >= MAX_LABELS && !out.contains_key(&addr) {
            return Err(LabelsError::TooMany);
        }
        out.insert(addr, Arc::from(label));
    }
    Ok(out)
}

/// Modification time and length of a file, to detect changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

pub fn stamp(path: &Path) -> Result<FileStamp, LabelsError> {
    let meta = std::fs::metadata(path).map_err(|e| LabelsError::Io(e.kind()))?;
    if !meta.is_file() {
        return Err(LabelsError::NotRegular);
    }
    Ok(FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

/// Reads and parses a labels file, with the stamp it had when read.
/// Blocking: may hang on a hung mount (see [`read_labels_bounded`]).
pub fn read_labels(path: &Path) -> Result<(Labels, FileStamp), LabelsError> {
    // Checked before opening: opening a FIFO blocks until a writer appears.
    let before = stamp(path)?;
    if before.len > MAX_LABELS_BYTES {
        return Err(LabelsError::TooLarge);
    }
    let file = File::open(path).map_err(|e| LabelsError::Io(e.kind()))?;
    let meta = file.metadata().map_err(|e| LabelsError::Io(e.kind()))?;
    if !meta.is_file() {
        return Err(LabelsError::NotRegular);
    }
    if meta.len() > MAX_LABELS_BYTES {
        return Err(LabelsError::TooLarge);
    }
    let st = FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    };
    let mut buf = Vec::new();
    file.take(MAX_LABELS_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| LabelsError::Io(e.kind()))?;
    if buf.len() as u64 > MAX_LABELS_BYTES {
        return Err(LabelsError::TooLarge);
    }
    let text = String::from_utf8(buf).map_err(|_| LabelsError::NotUtf8)?;
    Ok((parse_labels(&text)?, st))
}

/// A labels file loaded at startup.
#[derive(Clone, Debug)]
pub struct LabelsFile {
    pub path: PathBuf,
    pub labels: Labels,
    pub stamp: FileStamp,
}

/// [`read_labels`] on a helper thread, abandoned after `timeout`.
pub fn read_labels_bounded(
    path: &Path,
    timeout: Duration,
) -> Result<(Labels, FileStamp), LabelsError> {
    let (tx, rx) = mpsc::sync_channel(1);
    let owned = path.to_path_buf();
    std::thread::Builder::new()
        .name("hldl-labels-read".into())
        .spawn(move || {
            let _ = tx.send(read_labels(&owned));
        })
        .map_err(|e| LabelsError::Io(e.kind()))?;
    rx.recv_timeout(timeout)
        .unwrap_or(Err(LabelsError::TimedOut))
}

impl LabelsFile {
    /// Startup load, bounded by [`READ_TIMEOUT`].
    pub fn load(path: PathBuf) -> Result<Self, LabelsError> {
        let (labels, stamp) = read_labels_bounded(&path, READ_TIMEOUT)?;
        Ok(Self {
            path,
            labels,
            stamp,
        })
    }
}

/// Outcome of one [`LabelsWatcher::check`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reload {
    Unchanged,
    /// New labels are in the store.
    Reloaded(usize),
    /// The file changed but is invalid or unreadable; the old labels stay.
    Failed(LabelsError),
}

/// Reloads labels into the store when the file's modification time or
/// length changes. A bad file is reported once per change.
#[derive(Debug)]
pub struct LabelsWatcher {
    path: PathBuf,
    stamp: Option<FileStamp>,
}

impl LabelsWatcher {
    #[must_use]
    pub fn new(path: PathBuf, stamp: FileStamp) -> Self {
        Self {
            path,
            stamp: Some(stamp),
        }
    }

    /// Blocking file IO; run it off the async workers.
    pub fn check(&mut self, store: &Store) -> Reload {
        let now = match stamp(&self.path) {
            Ok(s) => s,
            Err(e) => {
                // Report a vanished file once, then stay quiet until it is back.
                return if self.stamp.take().is_some() {
                    Reload::Failed(e)
                } else {
                    Reload::Unchanged
                };
            }
        };
        if self.stamp == Some(now) {
            return Reload::Unchanged;
        }
        match read_labels(&self.path) {
            Ok((labels, st)) => {
                self.stamp = Some(st);
                let n = labels.len();
                store.set_labels(labels);
                Reload::Reloaded(n)
            }
            Err(e) => {
                self.stamp = Some(now);
                Reload::Failed(e)
            }
        }
    }
}

/// Checks the labels file every `every` on the blocking pool, in its own
/// task so a stalled file system never delays store housekeeping. A check
/// that takes longer than `timeout` is abandoned (and logged); no new check
/// starts while it is still stuck. Ends when `shutdown` becomes true.
pub async fn run_reloader(
    store: Arc<Store>,
    watcher: LabelsWatcher,
    every: Duration,
    timeout: Duration,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let watcher = Arc::new(parking_lot::Mutex::new(watcher));
    let mut tick = tokio::time::interval(every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await;
    let mut stuck: Option<tokio::task::JoinHandle<Reload>> = None;
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            res = shutdown.changed() => {
                if res.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        if stuck.as_ref().is_some_and(|h| !h.is_finished()) {
            tracing::warn!("HLDL_LABELS_FILE: the previous check is still blocked; skipping");
            continue;
        }
        stuck = None;
        let (w, st) = (Arc::clone(&watcher), Arc::clone(&store));
        let mut handle = tokio::task::spawn_blocking(move || w.lock().check(&st));
        match tokio::time::timeout(timeout, &mut handle).await {
            Ok(Ok(Reload::Unchanged)) => {}
            Ok(Ok(Reload::Reloaded(n))) => tracing::info!(labels = n, "wallet labels reloaded"),
            Ok(Ok(Reload::Failed(e))) => {
                tracing::warn!("HLDL_LABELS_FILE {e}; keeping the previous labels");
            }
            Ok(Err(e)) => tracing::error!(error = %e, "labels check failed"),
            Err(_) => {
                tracing::warn!(
                    "HLDL_LABELS_FILE check did not finish within {} s; keeping the previous labels",
                    timeout.as_secs()
                );
                stuck = Some(handle);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Duration;

    use hldl_core::StoreConfig;

    use super::*;

    const A: &str = "0x0123456789abcdef0123456789abcdef01234567";
    const B: &str = "0xABCDEFabcdef0123456789abcdef0123456789AB";

    #[test]
    fn parses_comments_blanks_and_trims() {
        let text = format!(
            "\u{feff}# wallets\n\n  {A} , Alpha Fund  \n{B},bob # not a comment\n{A},alpha again\n"
        );
        let l = parse_labels(&text).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(&*l[&A.parse().unwrap()], "alpha again");
        assert_eq!(&*l[&B.parse().unwrap()], "bob # not a comment");
        assert!(parse_labels("").unwrap().is_empty());
    }

    #[test]
    fn invalid_lines_name_the_line_only() {
        let long = "x".repeat(65);
        for (text, line) in [
            (format!("{A},ok\n0x12,short"), 2),
            (format!("# c\n{A}"), 2),
            (format!("{A},"), 1),
            (format!("{A},   "), 1),
            (format!("\n\n{A},{long}"), 3),
            (format!("{A},tab\there"), 1),
            (format!("{A},bell\u{7}"), 1),
            ("secret-looking-value".to_owned(), 1),
        ] {
            let e = parse_labels(&text).unwrap_err();
            assert_eq!(e, LabelsError::Line(line), "{text:?}");
            assert!(!e.to_string().contains("secret"));
        }
        assert!(parse_labels(&format!("{A},{}", "é".repeat(64))).is_ok());
    }

    #[test]
    fn format_characters_are_stripped() {
        // U+202E would render the rest of the label right to left.
        let text = format!("{A},\u{202e}Desk\u{200b} One\u{2066}\u{feff}\n{B},\u{200f}\u{2069}\n");
        assert_eq!(
            parse_labels(&text).unwrap_err(),
            LabelsError::Line(2),
            "nothing left"
        );
        let l = parse_labels(&format!("{A}, \u{202e}Desk\u{200b} One\u{2066}\u{feff} \n")).unwrap();
        assert_eq!(&*l[&A.parse().unwrap()], "Desk One");
        for c in [
            '\u{ad}',
            '\u{61c}',
            '\u{200e}',
            '\u{2064}',
            '\u{fffb}',
            '\u{e0041}',
        ] {
            assert!(is_format_char(c), "{c:?}");
        }
        for c in ['a', '\u{e9}', '\u{200a}', '\u{2070}', '\u{1f600}'] {
            assert!(!is_format_char(c), "{c:?}");
        }
    }

    #[test]
    fn only_regular_files_are_read() {
        let dir = std::env::temp_dir().join(format!("hldl-labels-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read_labels(&dir).unwrap_err(), LabelsError::NotRegular);
        assert_eq!(
            LabelsFile::load(dir.clone()).unwrap_err(),
            LabelsError::NotRegular
        );
        let big = dir.join("big.csv");
        let f = File::create(&big).unwrap();
        f.set_len(MAX_LABELS_BYTES + 1).unwrap();
        assert_eq!(read_labels(&big).unwrap_err(), LabelsError::TooLarge);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn fifo_is_rejected_without_blocking() {
        let dir = std::env::temp_dir().join(format!("hldl-labels-fifo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("labels.fifo");
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if made.is_ok_and(|s| s.success()) {
            let start = std::time::Instant::now();
            assert_eq!(
                read_labels_bounded(&fifo, Duration::from_secs(5)).unwrap_err(),
                LabelsError::NotRegular
            );
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn reloader_task_picks_up_changes() {
        let dir = std::env::temp_dir().join(format!("hldl-labels-task-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("labels.csv");
        std::fs::write(&path, format!("{A},one\n")).unwrap();
        let loaded = LabelsFile::load(path.clone()).unwrap();
        let store = Arc::new(Store::new(StoreConfig::default()));
        store.set_labels(loaded.labels);
        let (tx, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(run_reloader(
            Arc::clone(&store),
            LabelsWatcher::new(path.clone(), loaded.stamp),
            Duration::from_millis(50),
            Duration::from_secs(5),
            rx,
        ));
        std::fs::write(&path, format!("{A},two\n{B},b\n")).unwrap();
        let a: Address = A.parse().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while store.label(&a).as_deref() != Some("two") {
            assert!(std::time::Instant::now() < deadline, "not reloaded");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn too_many_labels() {
        let mut text = String::new();
        for i in 0..=MAX_LABELS {
            text.push_str(&format!("0x{i:040x},w\n"));
        }
        assert_eq!(parse_labels(&text).unwrap_err(), LabelsError::TooMany);
    }

    #[test]
    fn watcher_reloads_on_change_and_keeps_old_labels_on_error() {
        let dir = std::env::temp_dir().join(format!("hldl-labels-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("labels.csv");
        let set_mtime = |secs: u64| {
            let f = File::options().write(true).open(&path).unwrap();
            f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
                .unwrap();
        };
        std::fs::write(&path, format!("{A},first\n")).unwrap();
        set_mtime(1_000);
        let loaded = LabelsFile::load(path.clone()).unwrap();
        let store = Store::new(StoreConfig::default());
        store.set_labels(loaded.labels.clone());
        let mut w = LabelsWatcher::new(path.clone(), loaded.stamp);
        let a: Address = A.parse().unwrap();

        assert_eq!(w.check(&store), Reload::Unchanged);

        std::fs::write(&path, format!("{A},second\n{B},b\n")).unwrap();
        set_mtime(2_000);
        assert_eq!(w.check(&store), Reload::Reloaded(2));
        assert_eq!(store.label(&a).as_deref(), Some("second"));
        assert_eq!(w.check(&store), Reload::Unchanged);

        std::fs::write(&path, format!("{A},third\nbroken line\n")).unwrap();
        set_mtime(3_000);
        assert_eq!(w.check(&store), Reload::Failed(LabelsError::Line(2)));
        assert_eq!(
            store.label(&a).as_deref(),
            Some("second"),
            "old labels kept"
        );
        assert_eq!(w.check(&store), Reload::Unchanged, "reported once");

        std::fs::remove_file(&path).unwrap();
        assert!(matches!(
            w.check(&store),
            Reload::Failed(LabelsError::Io(_))
        ));
        assert_eq!(w.check(&store), Reload::Unchanged);
        std::fs::write(&path, format!("{A},back\n")).unwrap();
        assert_eq!(w.check(&store), Reload::Reloaded(1));
        assert_eq!(store.label(&a).as_deref(), Some("back"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
