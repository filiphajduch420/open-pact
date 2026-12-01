//! A lock for a settings file. Two copies of an app, or an app and a background save, change one
//! file. Each change reads the file, edits one key and writes it back, so the whole change runs
//! under this lock and no copy writes a value it read before another copy wrote.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long a lock file may stand before it counts as left by a crashed copy.
const STALE: Duration = Duration::from_secs(10);
const TRIES: u32 = 150;
const WAIT: Duration = Duration::from_millis(20);

/// Holds the lock until it is dropped.
#[derive(Debug)]
pub struct Guard(PathBuf);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The lock file of `settings`: the same name with `.lock` added.
fn lock_path(settings: &Path) -> PathBuf {
    let mut name = settings.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// Waits for the lock of `settings` and takes it. `create_new` fails when the file exists, so only
/// one copy holds it. A lock file older than ten seconds is left by a crashed copy and is removed.
pub fn lock(settings: &Path) -> Result<Guard, String> {
    let path = lock_path(settings);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    for _ in 0..TRIES {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(Guard(path)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = std::fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|modified| SystemTime::now().duration_since(modified).ok())
                    .is_some_and(|age| age > STALE);
                if stale {
                    let _ = std::fs::remove_file(&path);
                } else {
                    std::thread::sleep(WAIT);
                }
            }
            // On Windows a file that another copy is deleting reports access denied for a moment.
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied && path.exists() => {
                std::thread::sleep(WAIT);
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    Err(format!("{} is in use by another copy", settings.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_lock_waits_for_the_first_and_a_dropped_lock_frees_the_file() {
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
        assert!(
            !lock_path(&settings).exists(),
            "the last drop removes the file"
        );
    }

    #[test]
    fn a_lock_left_by_a_crashed_copy_is_taken_over() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        let file = std::fs::File::create(lock_path(&settings)).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        drop(file);
        assert!(lock(&settings).is_ok());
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
