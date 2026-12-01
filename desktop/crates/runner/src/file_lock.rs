//! A lock for a settings file. Two copies of an app, or an app and a background save, change one
//! file. Each change reads the file, edits one key and writes it back, so the whole change runs
//! under this lock and no copy writes a value it read before another copy wrote.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many times `lock` tries, and how long it waits between tries: about three seconds in all.
const TRIES: u32 = 150;
const WAIT: Duration = Duration::from_millis(20);

/// Holds the lock until it is dropped. The OS frees the lock when the file closes, also when the
/// copy that holds it crashes, so no lock stays behind and the file itself is never deleted.
#[derive(Debug)]
pub struct Guard {
    _file: File,
}

/// The lock file of `settings`: the same name with `.lock` added.
fn lock_path(settings: &Path) -> PathBuf {
    let mut name = settings.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// Waits for the lock of `settings` and takes it: an advisory OS lock on the lock file (`flock` on
/// Unix, `LockFileEx` on Windows). Only one copy holds it at a time.
pub fn lock(settings: &Path) -> Result<Guard, String> {
    let path = lock_path(settings);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| error.to_string())?;
    for _ in 0..TRIES {
        match file.try_lock() {
            Ok(()) => return Ok(Guard { _file: file }),
            Err(TryLockError::WouldBlock) => std::thread::sleep(WAIT),
            Err(TryLockError::Error(error)) => return Err(error.to_string()),
        }
    }
    Err(format!("{} is in use by another copy", settings.display()))
}

/// Orders the saves of one setting that a window starts in the background. Each choice takes a
/// number; only the save of the newest number writes, so a slow older save never lands after a
/// newer one.
#[derive(Clone, Default, Debug)]
pub struct Latest(std::sync::Arc<std::sync::atomic::AtomicU64>);

/// One background save at a time inside this process, so that the number is checked and the file
/// written with no other save of this process in between.
static ORDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Latest {
    /// The number of a choice that is made now.
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    /// Whether no newer choice was made after `number`.
    pub fn is_latest(&self, number: u64) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst) == number
    }

    /// Runs `save` when `number` is still the newest; else it does nothing and gives `None`.
    pub fn run<T>(&self, number: u64, save: impl FnOnce() -> T) -> Option<T> {
        let _order = ORDER.lock().unwrap_or_else(|e| e.into_inner());
        self.is_latest(number).then(save)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_save_of_the_newest_choice_runs() {
        let latest = Latest::default();
        let first = latest.next();
        let second = latest.next();
        assert_eq!(latest.run(first, || "old"), None);
        assert_eq!(latest.run(second, || "new"), Some("new"));
        assert!(latest.is_latest(second) && !latest.is_latest(first));
    }

    #[test]
    fn a_second_lock_waits_for_the_first_and_a_dropped_lock_frees_it() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        let first = lock(&settings).unwrap();
        let waiting = std::thread::spawn({
            let settings = settings.clone();
            move || lock(&settings).map(drop)
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!waiting.is_finished(), "the second lock waits");
        drop(first);
        waiting.join().unwrap().unwrap();
    }

    #[test]
    fn a_lock_file_left_behind_does_not_hold_the_lock() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        std::fs::File::create(lock_path(&settings)).unwrap();
        assert!(lock(&settings).is_ok(), "only an open lock holds the lock");
    }

    #[test]
    fn concurrent_changes_of_two_keys_both_survive() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        std::fs::write(&settings, "0,0").unwrap();
        let change = |key: usize| {
            let settings = settings.clone();
            std::thread::spawn(move || {
                for _ in 0..20 {
                    let _guard = lock(&settings).unwrap();
                    let text = std::fs::read_to_string(&settings).unwrap();
                    let mut keys: Vec<u32> = text.split(',').map(|n| n.parse().unwrap()).collect();
                    keys[key] += 1;
                    let text: Vec<String> = keys.iter().map(u32::to_string).collect();
                    std::fs::write(&settings, text.join(",")).unwrap();
                }
            })
        };
        let (a, b) = (change(0), change(1));
        a.join().unwrap();
        b.join().unwrap();
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), "20,20");
    }
}
