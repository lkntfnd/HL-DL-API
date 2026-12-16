//! State snapshots on disk: restore at startup, write periodically and once
//! more at shutdown, so a restart or deploy keeps history.
//!
//! File: `<dir>/state.json.gz`, gzip of
//! `{"format":"hldl-state","version":1,"created":<ms>,"state":{...}}` where
//! `state` is [`StateV1`]. A write goes to `state.json.gz.tmp` (mode 0600),
//! is synced, the current file becomes `state.json.gz.prev`, the temporary
//! file is renamed into place and the directory is synced. A file of an
//! unknown format, a newer version or over a size limit is renamed to
//! `state.json.gz.rejected-<ms>`; an unreadable one to
//! `state.json.gz.corrupt-<ms>`; anything that is not a regular file is
//! moved aside as rejected without being opened. The server then restores
//! `state.json.gz.prev` if that is usable, else starts empty. Nothing about
//! the state file stops the server.
//!
//! A state file that could not be read (permissions, I/O error) and was not
//! moved aside is never replaced: [`RestoreOutcome::write_guard`] returns
//! `None` and [`start`] leaves snapshots off for the run. The writer itself
//! also replaces only a state file this process read or wrote ([`WriteGuard`]).

use std::{
    cell::{Cell, RefCell},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use hldl_core::{ImportReport, Millis, StateV1, Store, now_ms};
use parking_lot::Mutex;
use serde::{
    Deserializer, Serialize,
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor},
};
use tokio::{sync::watch, task::JoinHandle};

/// Name of the state file inside [`PersistConfig::dir`].
pub const STATE_FILE: &str = "state.json.gz";
/// Value of the `format` field.
pub const FORMAT: &str = "hldl-state";
/// Newest `version` this build reads and the one it writes.
pub const VERSION: u64 = 1;
/// Default time between snapshots.
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(60);
/// Shortest accepted interval.
pub const MIN_INTERVAL: Duration = Duration::from_millis(100);
/// Default bound on the snapshot written at shutdown.
pub const DEFAULT_FINAL_TIMEOUT: Duration = Duration::from_secs(20);
/// Default largest state file read (compressed bytes).
pub const DEFAULT_MAX_COMPRESSED: u64 = 512 << 20;
/// Default largest decompressed JSON read.
pub const DEFAULT_MAX_DECOMPRESSED: u64 = 1 << 30;
/// gzip level: snapshot time matters more than a few percent of file size.
const COMPRESSION: u32 = 1;
const IO_BUFFER: usize = 256 << 10;

/// Where and how often to snapshot. Build with [`PersistConfig::new`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistConfig {
    /// Directory holding the state file; created with mode 0700 when missing.
    pub dir: PathBuf,
    /// Time between periodic snapshots (at least [`MIN_INTERVAL`]).
    pub interval: Duration,
    /// Bound on the shutdown snapshot.
    pub final_timeout: Duration,
    /// Larger state files are rejected unread.
    pub max_compressed_bytes: u64,
    /// Files that decompress to more than this are rejected.
    pub max_decompressed_bytes: u64,
}

impl PersistConfig {
    /// Defaults: 60 s interval, 20 s shutdown bound, 512 MiB / 1 GiB read limits.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            interval: DEFAULT_INTERVAL,
            final_timeout: DEFAULT_FINAL_TIMEOUT,
            max_compressed_bytes: DEFAULT_MAX_COMPRESSED,
            max_decompressed_bytes: DEFAULT_MAX_DECOMPRESSED,
        }
    }
    /// `<dir>/state.json.gz`.
    #[must_use]
    pub fn state_path(&self) -> PathBuf {
        self.dir.join(STATE_FILE)
    }
    /// `<dir>/state.json.gz.prev`, the snapshot before the current one.
    #[must_use]
    pub fn prev_path(&self) -> PathBuf {
        self.dir.join(format!("{STATE_FILE}.prev"))
    }
    fn tmp_path(&self) -> PathBuf {
        self.dir.join(format!("{STATE_FILE}.tmp"))
    }
}

/// Identity of a file on disk: device, inode, size and modification time.
/// A file replaced or rewritten by anyone else gets a different stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: Option<SystemTime>,
}

impl FileStamp {
    fn of(m: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let (dev, ino) = {
            use std::os::unix::fs::MetadataExt;
            (m.dev(), m.ino())
        };
        #[cfg(not(unix))]
        let (dev, ino) = (0, 0);
        Self {
            dev,
            ino,
            len: m.len(),
            mtime: m.modified().ok(),
        }
    }
}

/// Which state file the writer may rotate to `.prev`: only one this process
/// read at startup or wrote since. Get it from [`RestoreOutcome::write_guard`]
/// (or [`WriteGuard::empty_dir`] for a directory known to hold no state file).
#[derive(Debug, PartialEq, Eq)]
pub struct WriteGuard {
    /// `None`: no state file is expected at the main path.
    expect: Option<FileStamp>,
}

impl WriteGuard {
    /// For a directory with no state file: the writer refuses to replace any
    /// state file that appears there.
    #[must_use]
    pub fn empty_dir() -> Self {
        Self { expect: None }
    }
}

/// Result of [`restore`]. Every variant leaves a usable store.
// Made once at startup; boxing the large variant would buy nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// No state file: first start.
    Missing,
    Restored {
        /// The file that was read: the state file, or `.prev`.
        path: PathBuf,
        /// Identity of `state.json.gz` when that is the file read, else `None`.
        main_file: Option<FileStamp>,
        /// When `.prev` was used because the state file was rejected or
        /// corrupt: why, and where that file was moved.
        fallback: Option<Fallback>,
        /// `created` of the file, epoch ms.
        created: Millis,
        /// Compressed size.
        bytes: u64,
        duration_ms: u64,
        report: ImportReport,
    },
    /// Unknown format, newer version, over a size limit or not a regular
    /// file. Moved aside to `moved_to` (None when the rename failed); the
    /// store stays empty.
    Rejected {
        reason: String,
        moved_to: Option<PathBuf>,
    },
    /// Not valid gzip or JSON. Moved aside like `Rejected`.
    Corrupt {
        reason: String,
        moved_to: Option<PathBuf>,
    },
    /// The directory or a state file could not be read; left in place.
    /// Snapshots must not run, or they would replace that file.
    Unavailable { reason: String },
}

impl RestoreOutcome {
    /// The guard for the snapshot writer, or `None` when a state file was
    /// left in place unread (unreadable, or a failed move aside): writing
    /// would rotate it to `.prev` and then overwrite it.
    #[must_use]
    pub fn write_guard(&self) -> Option<WriteGuard> {
        match self {
            Self::Missing => Some(WriteGuard::empty_dir()),
            Self::Restored {
                main_file,
                fallback,
                ..
            } => {
                if fallback.as_ref().is_some_and(|f| f.moved_to.is_none()) {
                    None
                } else {
                    Some(WriteGuard { expect: *main_file })
                }
            }
            Self::Rejected { moved_to, .. } | Self::Corrupt { moved_to, .. } => {
                moved_to.as_ref().map(|_| WriteGuard::empty_dir())
            }
            Self::Unavailable { .. } => None,
        }
    }

    /// A state file was left in place without being read.
    fn left_unread(&self) -> bool {
        match self {
            Self::Missing | Self::Restored { .. } => false,
            Self::Rejected { moved_to, .. } | Self::Corrupt { moved_to, .. } => moved_to.is_none(),
            Self::Unavailable { .. } => true,
        }
    }
}

/// Why the state file was set aside before `.prev` was restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fallback {
    pub reason: String,
    pub moved_to: Option<PathBuf>,
}

/// One completed snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SnapshotInfo {
    /// `created` written in the file, epoch ms.
    pub time: Millis,
    /// Compressed file size.
    pub bytes: u64,
    /// Export, serialization, compression and write.
    pub duration_ms: u64,
    /// Time spent copying the store (sum of all lock holds).
    pub export_ms: u64,
    /// Records written (see [`StateV1::item_count`]).
    pub items: usize,
}

/// Counters of the snapshot task, shared with whoever reports them.
#[derive(Clone, Debug, Default)]
pub struct PersistStatus {
    inner: Arc<Mutex<StatusInner>>,
}

#[derive(Debug, Default)]
struct StatusInner {
    /// Snapshots are off for this run (the state file could not be read).
    disabled: bool,
    last: Option<SnapshotInfo>,
    snapshots: u64,
    failures: u64,
    last_error: Option<String>,
}

/// Serializable view of [`PersistStatus`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PersistReport {
    pub last_snapshot: Option<SnapshotInfo>,
    pub snapshots: u64,
    pub failures: u64,
    pub last_error: Option<String>,
}

impl PersistStatus {
    /// Status of a run whose snapshots are off; `reason` is reported as
    /// `last_error` and should be short (no paths).
    #[must_use]
    pub fn disabled(reason: &str) -> Self {
        let s = Self::default();
        {
            let mut i = s.inner.lock();
            i.disabled = true;
            i.last_error = Some(reason.to_owned());
        }
        s
    }
    /// False when snapshots are off for this run.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        !self.inner.lock().disabled
    }
    #[must_use]
    pub fn last_snapshot(&self) -> Option<SnapshotInfo> {
        self.inner.lock().last
    }
    #[must_use]
    pub fn failures(&self) -> u64 {
        self.inner.lock().failures
    }
    #[must_use]
    pub fn report(&self) -> PersistReport {
        let s = self.inner.lock();
        PersistReport {
            last_snapshot: s.last,
            snapshots: s.snapshots,
            failures: s.failures,
            last_error: s.last_error.clone(),
        }
    }
    fn record(&self, result: &io::Result<SnapshotInfo>) {
        let mut s = self.inner.lock();
        match result {
            Ok(info) => {
                s.last = Some(*info);
                s.snapshots = s.snapshots.saturating_add(1);
            }
            Err(e) => {
                s.failures = s.failures.saturating_add(1);
                s.last_error = Some(short_reason(e));
            }
        }
    }
}

/// Text for `last_error`: the error kind or one of this module's own
/// messages, never a path.
fn short_reason(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::Other | io::ErrorKind::TimedOut | io::ErrorKind::AlreadyExists => {
            e.to_string()
        }
        kind => kind.to_string(),
    }
}

/// The running snapshot task and its counters.
#[derive(Debug)]
pub struct PersistHandle {
    /// Ends after the shutdown snapshot (bounded by `final_timeout`).
    pub task: JoinHandle<()>,
    pub status: PersistStatus,
}

/// Load the state file into `store`. Call at startup before the feeds run.
/// Reads `state.json.gz`, or `state.json.gz.prev` when only that exists (a
/// crash between the two renames of a write). Logs the outcome.
pub fn restore(store: &Store, cfg: &PersistConfig) -> RestoreOutcome {
    let start = Instant::now();
    let outcome = restore_inner(store, cfg, start);
    match &outcome {
        RestoreOutcome::Missing => {
            tracing::info!(dir = %cfg.dir.display(), "no state file; starting empty");
        }
        RestoreOutcome::Restored {
            path,
            fallback,
            created,
            bytes,
            duration_ms,
            report,
            ..
        } => tracing::info!(
            path = %path.display(),
            fell_back = fallback.is_some(),
            created,
            age_s = now_ms().saturating_sub(*created) / 1_000,
            bytes,
            duration_ms,
            items = report.total(),
            skipped = report.skipped,
            counts = ?report,
            "state restored"
        ),
        RestoreOutcome::Rejected { reason, moved_to } => tracing::error!(
            reason,
            moved_to = ?moved_to,
            "state file rejected; starting empty"
        ),
        RestoreOutcome::Corrupt { reason, moved_to } => tracing::error!(
            reason,
            moved_to = ?moved_to,
            "state file is corrupt; starting empty"
        ),
        RestoreOutcome::Unavailable { reason } => {
            tracing::error!(
                reason,
                "state file could not be read; starting empty and leaving it in place"
            );
        }
    }
    outcome
}

fn restore_inner(store: &Store, cfg: &PersistConfig, start: Instant) -> RestoreOutcome {
    match fs::metadata(&cfg.dir) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => {
            return RestoreOutcome::Unavailable {
                reason: format!("{} is not a directory", cfg.dir.display()),
            };
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return RestoreOutcome::Missing,
        Err(e) => {
            return RestoreOutcome::Unavailable {
                reason: format!("{}: {e}", cfg.dir.display()),
            };
        }
    }
    let main = cfg.state_path();
    let prev = cfg.prev_path();
    if exists(&main) {
        let first = restore_file(store, cfg, main, start);
        let (reason, moved_to) = match &first {
            RestoreOutcome::Rejected { reason, moved_to }
            | RestoreOutcome::Corrupt { reason, moved_to } => (reason.clone(), moved_to.clone()),
            _ => return first,
        };
        // A main file that could not be moved aside still lets `.prev` be
        // restored; `write_guard` then keeps snapshots off.
        if !exists(&prev) {
            return first;
        }
        tracing::warn!(
            reason,
            moved_to = ?moved_to,
            path = %prev.display(),
            "state file set aside; trying the previous snapshot"
        );
        // A failed read imports nothing, so the store is still empty here.
        return match restore_file(store, cfg, prev, start) {
            RestoreOutcome::Restored {
                path,
                created,
                bytes,
                duration_ms,
                report,
                ..
            } => RestoreOutcome::Restored {
                path,
                main_file: None,
                fallback: Some(Fallback { reason, moved_to }),
                created,
                bytes,
                duration_ms,
                report,
            },
            // `.prev` is still there unread: a later rotation would overwrite it.
            other if other.left_unread() => {
                tracing::error!(outcome = ?other, "the previous snapshot could not be read either");
                RestoreOutcome::Unavailable {
                    reason: format!(
                        "state file set aside ({reason}); previous snapshot: {other:?}"
                    ),
                }
            }
            other => {
                tracing::error!(outcome = ?other, "the previous snapshot is not usable either");
                first
            }
        };
    }
    if exists(&prev) {
        tracing::warn!(path = %prev.display(), "state file missing; restoring the previous snapshot");
        return match restore_file(store, cfg, prev, start) {
            RestoreOutcome::Restored {
                path,
                fallback,
                created,
                bytes,
                duration_ms,
                report,
                ..
            } => RestoreOutcome::Restored {
                path,
                main_file: None,
                fallback,
                created,
                bytes,
                duration_ms,
                report,
            },
            other => other,
        };
    }
    RestoreOutcome::Missing
}

/// Reads one state file into `store`; moves it aside when rejected or corrupt.
/// `main_file` of a `Restored` result is the stamp of the file read.
fn restore_file(
    store: &Store,
    cfg: &PersistConfig,
    path: PathBuf,
    start: Instant,
) -> RestoreOutcome {
    // Check before opening: opening a FIFO would block startup. A symlink,
    // directory, socket or device is not a state file this server wrote.
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() => {}
        Ok(_) => {
            return RestoreOutcome::Rejected {
                reason: "not a regular file".to_owned(),
                moved_to: move_aside(&path, "rejected"),
            };
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return RestoreOutcome::Missing,
        Err(e) => {
            return RestoreOutcome::Unavailable {
                reason: format!("{}: {e}", path.display()),
            };
        }
    }
    let file = match File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return RestoreOutcome::Missing,
        Err(e) => {
            return RestoreOutcome::Unavailable {
                reason: format!("{}: {e}", path.display()),
            };
        }
    };
    // Re-check on the handle in case the path was swapped after the first check.
    let (bytes, stamp) = match file.metadata() {
        Ok(m) if m.is_file() => (m.len(), FileStamp::of(&m)),
        Ok(_) => {
            return RestoreOutcome::Unavailable {
                reason: format!("{} is not a regular file", path.display()),
            };
        }
        Err(e) => {
            return RestoreOutcome::Unavailable {
                reason: format!("{}: {e}", path.display()),
            };
        }
    };
    if bytes > cfg.max_compressed_bytes {
        let reason = format!(
            "file is {bytes} bytes, over the {} byte limit",
            cfg.max_compressed_bytes
        );
        return RestoreOutcome::Rejected {
            reason,
            moved_to: move_aside(&path, "rejected"),
        };
    }
    match read_state(file, cfg) {
        Ok(env) => {
            let report = store.import_state(env.state, now_ms());
            RestoreOutcome::Restored {
                path,
                main_file: Some(stamp),
                fallback: None,
                created: env.created,
                bytes,
                duration_ms: elapsed_ms(start),
                report,
            }
        }
        Err(ReadError::Rejected(reason)) => RestoreOutcome::Rejected {
            reason,
            moved_to: move_aside(&path, "rejected"),
        },
        Err(ReadError::Corrupt(reason)) => RestoreOutcome::Corrupt {
            reason,
            moved_to: move_aside(&path, "corrupt"),
        },
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Rename `path` to `<path>.<kind>-<ms>`; `None` (logged) when that fails.
fn move_aside(path: &Path, kind: &str) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy();
    let target = path.with_file_name(format!("{name}.{kind}-{}", now_ms()));
    match fs::rename(path, &target) {
        Ok(()) => Some(target),
        Err(e) => {
            tracing::error!(path = %path.display(), error = %e, "could not move the state file aside");
            None
        }
    }
}

struct Envelope {
    created: Millis,
    state: StateV1,
}

enum ReadError {
    Rejected(String),
    Corrupt(String),
}

fn read_state(file: File, cfg: &PersistConfig) -> Result<Envelope, ReadError> {
    let over_limit = Cell::new(None);
    let compressed = Limited::new(file, cfg.max_compressed_bytes, "compressed", &over_limit);
    let json = Limited::new(
        GzDecoder::new(compressed),
        cfg.max_decompressed_bytes,
        "decompressed",
        &over_limit,
    );
    let reject = RefCell::new(None);
    let mut de = serde_json::Deserializer::from_reader(BufReader::with_capacity(IO_BUFFER, json));
    let parsed = EnvelopeSeed { reject: &reject }
        .deserialize(&mut de)
        .and_then(|env| de.end().map(|()| env));
    match parsed {
        Ok(env) => Ok(env),
        Err(e) => {
            if let Some(what) = over_limit.get() {
                let limit = if what == "compressed" {
                    cfg.max_compressed_bytes
                } else {
                    cfg.max_decompressed_bytes
                };
                Err(ReadError::Rejected(format!(
                    "{what} size is over the {limit} byte limit"
                )))
            } else if let Some(reason) = reject.into_inner() {
                Err(ReadError::Rejected(reason))
            } else {
                Err(ReadError::Corrupt(e.to_string()))
            }
        }
    }
}

/// Reads at most `limit` bytes; one more byte available sets `over` and fails.
struct Limited<'a, R> {
    inner: R,
    remaining: u64,
    what: &'static str,
    over: &'a Cell<Option<&'static str>>,
}

impl<'a, R> Limited<'a, R> {
    fn new(inner: R, limit: u64, what: &'static str, over: &'a Cell<Option<&'static str>>) -> Self {
        Self {
            inner,
            remaining: limit,
            what,
            over,
        }
    }
}

impl<R: Read> Read for Limited<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            let mut probe = [0u8; 1];
            return match self.inner.read(&mut probe)? {
                0 => Ok(0),
                _ => {
                    self.over.set(Some(self.what));
                    Err(io::Error::other("size limit exceeded"))
                }
            };
        }
        let max = usize::try_from(self.remaining).map_or(buf.len(), |r| r.min(buf.len()));
        let n = self.inner.read(&mut buf[..max])?;
        self.remaining = self.remaining.saturating_sub(n as u64);
        Ok(n)
    }
}

/// Checks `format` and `version` as soon as they are read, before the state
/// (which a newer version may shape differently) is parsed.
struct EnvelopeSeed<'a> {
    reject: &'a RefCell<Option<String>>,
}

impl EnvelopeSeed<'_> {
    fn reject<E: de::Error>(&self, reason: String) -> E {
        let err = E::custom(&reason);
        *self.reject.borrow_mut() = Some(reason);
        err
    }
}

impl<'de> DeserializeSeed<'de> for EnvelopeSeed<'_> {
    type Value = Envelope;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Envelope, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for EnvelopeSeed<'_> {
    type Value = Envelope;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an HL-DL-API state object")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Envelope, A::Error> {
        let (mut format, mut version) = (false, false);
        let mut created = None;
        let mut state = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "format" => {
                    let f: String = map.next_value()?;
                    if f != FORMAT {
                        let shown: String = f.chars().take(64).collect();
                        return Err(self.reject(format!("unknown format {shown:?}")));
                    }
                    format = true;
                }
                "version" => {
                    let v: u64 = map.next_value()?;
                    if v == 0 || v > VERSION {
                        return Err(self.reject(format!(
                            "version {v} is not supported (this build reads 1 to {VERSION})"
                        )));
                    }
                    version = true;
                }
                "created" => created = Some(map.next_value::<Millis>()?),
                "state" => {
                    if !(format && version) {
                        return Err(self.reject("state precedes format and version".into()));
                    }
                    state = Some(map.next_value::<StateV1>()?);
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        if !(format && version) {
            return Err(self.reject("format or version missing".into()));
        }
        let state = state.ok_or_else(|| de::Error::missing_field("state"))?;
        Ok(Envelope {
            created: created.unwrap_or(0),
            state,
        })
    }
}

#[derive(Serialize)]
struct EnvelopeOut<'a> {
    format: &'static str,
    version: u64,
    created: Millis,
    state: &'a StateV1,
}

/// Export the store and write it atomically. Blocking: call from a blocking
/// thread (the task in [`spawn`] does). The current state file is rotated to
/// `.prev` only when `guard` knows it (this process read or wrote it);
/// `guard` then records the new file.
///
/// # Errors
/// The directory cannot be created, is not a directory, a write, sync or
/// rename fails, or the state file there is not the one `guard` expects. The
/// existing state file is then left in place.
pub fn snapshot(
    store: &Store,
    cfg: &PersistConfig,
    guard: &mut WriteGuard,
) -> io::Result<SnapshotInfo> {
    let start = Instant::now();
    let state = store.export_state();
    let export_ms = elapsed_ms(start);
    let items = state.item_count();
    let created = now_ms();
    let bytes = write_state(cfg, &state, created, guard)?;
    drop(state);
    Ok(SnapshotInfo {
        time: created,
        bytes,
        duration_ms: elapsed_ms(start),
        export_ms,
        items,
    })
}

fn write_state(
    cfg: &PersistConfig,
    state: &StateV1,
    created: Millis,
    guard: &mut WriteGuard,
) -> io::Result<u64> {
    ensure_dir(&cfg.dir)?;
    let tmp = cfg.tmp_path();
    remove_if_present(&tmp)?;
    let result = write_tmp(&tmp, state, created).and_then(|(bytes, written)| {
        let main = cfg.state_path();
        match fs::symlink_metadata(&main) {
            Ok(m) => {
                if guard.expect != Some(FileStamp::of(&m)) {
                    return Err(io::Error::other(
                        "the state file on disk was not read or written by this process; \
                         left in place",
                    ));
                }
                fs::rename(&main, cfg.prev_path())?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        fs::rename(&tmp, &main)?;
        // A rename keeps device, inode, size and modification time.
        guard.expect = Some(written);
        sync_dir(&cfg.dir);
        Ok(bytes)
    });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_tmp(tmp: &Path, state: &StateV1, created: Millis) -> io::Result<(u64, FileStamp)> {
    let mut opts = OpenOptions::new();
    // `create_new` refuses an existing file or symlink at the path.
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(tmp)?;
    let gz = GzEncoder::new(file, Compression::new(COMPRESSION));
    let mut out = BufWriter::with_capacity(IO_BUFFER, gz);
    let env = EnvelopeOut {
        format: FORMAT,
        version: VERSION,
        created,
        state,
    };
    serde_json::to_writer(&mut out, &env).map_err(io::Error::from)?;
    out.flush()?;
    let gz = out.into_inner().map_err(io::IntoInnerError::into_error)?;
    let file = gz.finish()?;
    file.sync_all()?;
    let meta = file.metadata()?;
    Ok((meta.len(), FileStamp::of(&meta)))
}

fn ensure_dir(dir: &Path) -> io::Result<()> {
    match fs::metadata(dir) {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the data directory path exists and is not a directory",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut b = fs::DirBuilder::new();
            b.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(0o700);
            }
            b.create(dir)
        }
        Err(e) => Err(e),
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Make the renames durable. Best effort: not every platform syncs directories.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Err(e) = File::open(dir).and_then(|d| d.sync_all()) {
        tracing::debug!(error = %e, "could not sync the state directory");
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Reason reported as `last_error` when snapshots are off for the run.
pub const DISABLED_REASON: &str =
    "state file could not be read at startup; snapshots are off so it is not replaced";

/// Start snapshots after [`restore`]. `restored` is `None` when the restore
/// did not complete (its task panicked). Snapshots run only when the restore
/// left no state file unread ([`RestoreOutcome::write_guard`]); otherwise the
/// returned status reports them off and nothing is ever written.
#[must_use]
pub fn start(
    store: Arc<Store>,
    cfg: PersistConfig,
    restored: Option<&RestoreOutcome>,
    shutdown: watch::Receiver<bool>,
) -> PersistHandle {
    match restored.and_then(RestoreOutcome::write_guard) {
        Some(guard) => spawn(store, cfg, guard, shutdown),
        None => {
            tracing::error!(
                "state snapshots are off for this run: the state file could not be read and \
                 is left in place; fix its permissions or move it, then restart"
            );
            PersistHandle {
                task: tokio::spawn(async {}),
                status: PersistStatus::disabled(DISABLED_REASON),
            }
        }
    }
}

/// Snapshot every `cfg.interval` (first one after one interval) and once more
/// when `shutdown` turns true or its sender is dropped; the last one is
/// bounded by `cfg.final_timeout`. Work runs on the blocking pool.
#[must_use]
pub fn spawn(
    store: Arc<Store>,
    cfg: PersistConfig,
    guard: WriteGuard,
    shutdown: watch::Receiver<bool>,
) -> PersistHandle {
    let status = PersistStatus::default();
    let task = tokio::spawn(run(store, cfg, guard, shutdown, status.clone()));
    PersistHandle { task, status }
}

async fn run(
    store: Arc<Store>,
    cfg: PersistConfig,
    guard: WriteGuard,
    mut shutdown: watch::Receiver<bool>,
    status: PersistStatus,
) {
    let guard = Arc::new(Mutex::new(guard));
    let period = cfg.interval.max(MIN_INTERVAL);
    let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        if *shutdown.borrow() {
            break;
        }
        tokio::select! {
            res = shutdown.changed() => {
                if res.is_err() || *shutdown.borrow() {
                    break;
                }
            }
            _ = tick.tick() => {
                let result = snapshot_blocking(&store, &cfg, &guard).await;
                match &result {
                    Ok(info) => tracing::debug!(
                        bytes = info.bytes,
                        duration_ms = info.duration_ms,
                        export_ms = info.export_ms,
                        items = info.items,
                        "state snapshot written"
                    ),
                    Err(e) => tracing::warn!(error = %e, dir = %cfg.dir.display(), "state snapshot failed"),
                }
                status.record(&result);
            }
        }
    }
    let result = match tokio::time::timeout(
        cfg.final_timeout,
        snapshot_blocking(&store, &cfg, &guard),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!(
                "shutdown snapshot did not finish within {} s",
                cfg.final_timeout.as_secs()
            ),
        )),
    };
    match &result {
        Ok(info) => tracing::info!(
            bytes = info.bytes,
            duration_ms = info.duration_ms,
            items = info.items,
            "state snapshot written at shutdown"
        ),
        Err(e) => {
            tracing::error!(error = %e, dir = %cfg.dir.display(), "shutdown state snapshot failed")
        }
    }
    status.record(&result);
}

async fn snapshot_blocking(
    store: &Arc<Store>,
    cfg: &PersistConfig,
    guard: &Arc<Mutex<WriteGuard>>,
) -> io::Result<SnapshotInfo> {
    let store = Arc::clone(store);
    let cfg = cfg.clone();
    let guard = Arc::clone(guard);
    tokio::task::spawn_blocking(move || snapshot(&store, &cfg, &mut guard.lock()))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "snapshot task failed");
            io::Error::other("snapshot task failed")
        })?
}
