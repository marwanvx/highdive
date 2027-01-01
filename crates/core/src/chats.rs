//! Saved chats (`save_chats`, on unless switched off): one JSON-lines file a conversation, in the
//! `chats` folder beside the debug log, readable by the user's account only. It holds words, tool
//! calls and results, never pictures, sound or keys. A thread of its own does the writing, so that
//! a slow or full disk costs lines and never holds up a task.

use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError, Sender, SyncSender},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// A conversation goes on in a new file here.
const FILE_BYTES: u64 = 5 * 1024 * 1024;
/// The oldest files go so that the folder stays under this.
const FOLDER_BYTES: u64 = 50 * 1024 * 1024;
/// What is written after this long without a line is another conversation.
const QUIET: Duration = Duration::from_secs(2 * 60 * 60);
/// A live model's words come in pieces: they are one line when no more come for this long.
const WORDS_WAIT: Duration = Duration::from_secs(2);
/// Lines that can wait for the disk; more are dropped.
const WAITING: usize = 1024;

/// What stands where something was left out.
pub const HIDDEN: &str = "[hidden]";
/// What stands for words that only went to the model as sound.
pub const SPOKEN: &str = "(spoken: the sound went to the AI and is not saved)";

enum Order {
    Line(Value),
    Words {
        ai: bool,
        text: String,
        model: String,
    },
    /// Text that must not be in any line from here on.
    Hide(String),
    NewConversation,
    Flush(SyncSender<()>),
}

static QUEUE: OnceLock<Sender<Order>> = OnceLock::new();
/// How many orders are in the queue.
static HELD: AtomicUsize = AtomicUsize::new(0);

/// Only Highdive's program calls this, so that a test of a library writes no chat.
pub fn enable() {
    QUEUE.get_or_init(|| {
        let (queue, orders) = mpsc::channel();
        let writing = move || Writer::default().run(orders);
        // Without the thread the orders have no reader, and are dropped.
        let _ = std::thread::Builder::new()
            .name("chats".into())
            .spawn(writing);
        queue
    });
}

fn order(order: Order) {
    // Only words and lines may be lost: a text to hide never is.
    let may_go = matches!(order, Order::Line(_) | Order::Words { .. });
    if let Some(queue) = QUEUE.get()
        && !(may_go && HELD.load(Ordering::Relaxed) >= WAITING)
    {
        HELD.fetch_add(1, Ordering::Relaxed);
        let _ = queue.send(order);
    }
}

/// One line: an object with an `event`.
pub fn record(mut line: Value) {
    if QUEUE.get().is_some() {
        line["time"] = time(SystemTime::now()).into();
        order(Order::Line(line));
    }
}

/// A piece of what the user or a live model said.
pub fn words(ai: bool, text: &str, model: &str) {
    order(Order::Words {
        ai,
        text: text.into(),
        model: model.into(),
    });
}

/// Keep `secret` out of every later line of this conversation, such as where the AI repeats it.
pub fn hide(secret: &str) {
    // Shorter would blank out letters all over.
    if secret.trim().chars().count() >= 4 {
        order(Order::Hide(secret.trim().into()));
    }
}

pub fn new_conversation() {
    order(Order::NewConversation);
}

/// Wait, briefly, for what was recorded to reach the disk: the program is about to end.
pub fn flush() {
    let (done, wait) = mpsc::sync_channel(1);
    order(Order::Flush(done));
    let _ = wait.recv_timeout(Duration::from_millis(500));
}

/// Where the files are, whether or not chats are saved.
pub fn folder() -> io::Result<PathBuf> {
    Ok(crate::debuglog::folder()?.join("chats"))
}

/// The folder, made if need be, so that it can be opened.
pub fn open_folder() -> io::Result<PathBuf> {
    let dir = folder()?;
    make(&dir)?;
    Ok(dir)
}

/// Every saved chat. Other files in the folder stay.
pub fn delete_all() -> io::Result<()> {
    for (path, _) in files(&folder()?)? {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn time(now: SystemTime) -> String {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let stamp = crate::debuglog::utc(since.as_secs());
    format!("{}.{:03}Z", &stamp[..19], since.subsec_millis())
}

fn make(dir: &Path) -> io::Result<()> {
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    folder.mode(0o700);
    folder.create(dir)
}

/// The chats of `dir` and their sizes, oldest first: a name is the time it began.
fn files(dir: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("chat-") && name.ends_with(".jsonl")
        })
        .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?.len())))
        .collect();
    files.sort();
    Ok(files)
}

#[derive(Default)]
struct Writer {
    /// The conversation's file and when it was last written.
    file: Option<(PathBuf, SystemTime)>,
    /// Words still coming in: whether the AI's, the words, the model.
    words: Option<(bool, String, String)>,
    hidden: Vec<String>,
}

impl Writer {
    fn run(mut self, orders: mpsc::Receiver<Order>) {
        loop {
            let next = match self.words {
                Some(_) => orders.recv_timeout(WORDS_WAIT),
                None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(order) => {
                    HELD.fetch_sub(1, Ordering::Relaxed);
                    self.take(order);
                }
                Err(RecvTimeoutError::Timeout) => self.say(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn take(&mut self, order: Order) {
        match order {
            Order::Line(line) => {
                self.say();
                self.save(line);
            }
            Order::Words { ai, text, model } => match &mut self.words {
                Some((who, words, _)) if *who == ai => words.push_str(&text),
                _ => {
                    self.say();
                    self.words = Some((ai, text, model));
                }
            },
            Order::Hide(secret) => self.hidden.push(secret),
            Order::NewConversation => {
                self.say();
                self.file = None;
                self.hidden.clear();
            }
            Order::Flush(done) => {
                self.say();
                let _ = done.send(());
            }
        }
    }

    /// The words gathered so far, as a line.
    fn say(&mut self) {
        if let Some((ai, text, model)) = self.words.take() {
            let event = if ai { "ai" } else { "user" };
            let now = time(SystemTime::now());
            self.save(json!({"time": now, "event": event, "text": text.trim(), "model": model}));
        }
    }

    fn save(&mut self, line: Value) {
        // Read each time, so that switching off stops the writing at once. A failure is ignored.
        if crate::config::save_chats_on()
            && let Ok(dir) = folder()
        {
            let _ = self.write_in(&dir, SystemTime::now(), &line);
        }
    }

    fn write_in(&mut self, dir: &Path, now: SystemTime, line: &Value) -> io::Result<()> {
        let mut line = line.to_string();
        for secret in &self.hidden {
            let quoted = Value::from(secret.as_str()).to_string();
            line = line.replace(&quoted[1..quoted.len() - 1], HIDDEN);
        }
        line.push('\n');
        let size = line.len() as u64;
        // One line larger than a whole file is left out.
        if size > FILE_BYTES {
            return Ok(());
        }
        make(dir)?;
        let goes_on = self.file.as_ref().filter(|(path, last)| {
            now.duration_since(*last).is_ok_and(|gap| gap < QUIET)
                && fs::metadata(path).map_or(0, |m| m.len()) + size <= FILE_BYTES
        });
        let path = match goes_on {
            Some((path, _)) => path.clone(),
            None => {
                let mut old = files(dir)?;
                let mut held: u64 = old.iter().map(|(_, size)| size).sum();
                old.reverse();
                while held > FOLDER_BYTES - FILE_BYTES
                    && let Some((path, size)) = old.pop()
                {
                    fs::remove_file(path)?;
                    held -= size;
                }
                // No colons: Windows takes none in a name.
                let name = time(now).replace([':', '.'], "-");
                dir.join(format!("chat-{name}.jsonl"))
            }
        };
        let mut options = fs::File::options();
        options.append(true).create(true);
        #[cfg(unix)]
        options.mode(0o600);
        options.open(&path)?.write_all(line.as_bytes())?;
        self.file = Some((path, now));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(dir: &Path) -> Vec<(String, String)> {
        files(dir)
            .unwrap()
            .into_iter()
            .map(|(path, _)| {
                let text = fs::read_to_string(&path).unwrap();
                (path.file_name().unwrap().to_string_lossy().into(), text)
            })
            .collect()
    }

    #[test]
    fn a_conversation_has_one_private_file_and_the_oldest_go_for_room() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("chats");
        let at = |seconds| UNIX_EPOCH + Duration::from_secs(seconds);
        let mut writer = Writer::default();
        let write = |writer: &mut Writer, seconds, text: &str| {
            writer
                .write_in(&dir, at(seconds), &json!({"text": text}))
                .unwrap();
        };
        write(&mut writer, 0, "one");
        write(&mut writer, 60, "two");
        writer.take(Order::Hide("pa\"ss word".into()));
        write(&mut writer, 61, "typed pa\"ss word there");
        write(&mut writer, 61 + QUIET.as_secs(), "later");
        let files = held(&dir);
        assert_eq!(files.len(), 2, "{files:?}");
        assert_eq!(files[0].0, "chat-1970-01-01T00-00-00-000Z.jsonl");
        assert_eq!(
            files[0].1,
            "{\"text\":\"one\"}\n{\"text\":\"two\"}\n{\"text\":\"typed [hidden] there\"}\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&dir.join(&files[0].0)), 0o600);
        }
        // Twelve full files are more than the folder may hold.
        fs::write(dir.join("notes.txt"), "kept").unwrap();
        for n in 0..12 {
            let old = fs::File::create(dir.join(format!("chat-1969-{n:02}.jsonl"))).unwrap();
            old.set_len(FILE_BYTES).unwrap();
        }
        writer.take(Order::NewConversation);
        write(&mut writer, 100_000, "newest");
        let total: u64 = super::files(&dir).unwrap().iter().map(|f| f.1).sum();
        assert!(total <= FOLDER_BYTES, "{total}");
        assert!(!dir.join("chat-1969-00.jsonl").exists());
        assert!(dir.join("chat-1969-11.jsonl").exists());
        assert!(dir.join("notes.txt").exists());
        // A full file is followed by another.
        let current = writer.file.clone().unwrap().0;
        let full = fs::File::options().write(true).open(&current).unwrap();
        full.set_len(FILE_BYTES).unwrap();
        write(&mut writer, 100_001, "more");
        assert_ne!(writer.file.clone().unwrap().0, current);
        // A folder that cannot be made is an error the writer drops, not a panic.
        let blocked = tmp.path().join("file");
        fs::write(&blocked, "").unwrap();
        assert!(
            writer
                .write_in(&blocked.join("chats"), at(0), &json!({}))
                .is_err()
        );
    }
}
