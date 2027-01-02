//! Answers that are kept, one file each, and questions that are on their way.
//! A file's name is a hash, so the folder's listing names nothing.

use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{watch, OnceCell};

/// Of all answers together; the oldest leave first.
const BOUND: u64 = 8 * 1024 * 1024;
const NAME: usize = 64;

pub(crate) fn key(question: &impl Serialize) -> String {
    let question = serde_json::to_vec(question).unwrap_or_default();
    Sha256::digest(question)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Serialize, Deserialize)]
struct Entry<T> {
    until: i64,
    value: T,
}

#[derive(Default)]
struct Held {
    /// Only without a folder: the answers themselves, oldest first.
    memory: Vec<(String, Vec<u8>)>,
    /// Bytes held, once counted.
    size: Option<u64>,
}

pub(crate) struct Kept {
    folder: Option<PathBuf>,
    bound: u64,
    held: Mutex<Held>,
}

impl Kept {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self::bounded(folder, BOUND)
    }

    pub fn bounded(folder: Option<PathBuf>, bound: u64) -> Self {
        Self {
            folder,
            bound,
            held: Mutex::default(),
        }
    }

    /// The answer, and whether it is still to be trusted.
    pub fn get<T: DeserializeOwned>(&self, key: &str, now: i64) -> Option<(T, bool)> {
        let bytes = match &self.folder {
            Some(folder) => std::fs::read(folder.join(key)).ok()?,
            None => {
                let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
                let (_, bytes) = held.memory.iter().find(|(known, _)| known == key)?;
                bytes.clone()
            }
        };
        let entry: Entry<T> = serde_json::from_slice(&bytes).ok()?;
        Some((entry.value, now < entry.until))
    }

    pub fn put<T: Serialize>(&self, key: &str, value: &T, until: i64) {
        let Ok(bytes) = serde_json::to_vec(&Entry { until, value }) else {
            return;
        };
        let length = bytes.len() as u64;
        if length > self.bound {
            return;
        }
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(folder) = &self.folder else {
            held.memory.retain(|(known, _)| known != key);
            held.memory.push((key.to_owned(), bytes));
            let mut size: u64 = held.memory.iter().map(|(_, b)| b.len() as u64).sum();
            while size > self.bound {
                size -= held.memory.remove(0).1.len() as u64;
            }
            return;
        };
        // What cannot be written is asked again next time.
        let part = folder.join(format!("{key}.part"));
        let _ = std::fs::create_dir_all(folder);
        if std::fs::write(&part, bytes).is_err() || std::fs::rename(part, folder.join(key)).is_err()
        {
            return;
        }
        // The count is a ceiling: a replaced file is counted twice until the
        // folder is read again.
        let size = held.size.map(|size| size + length);
        held.size = match size {
            Some(size) if size <= self.bound => Some(size),
            _ => Some(prune(folder, self.bound)),
        };
    }
}

/// Removes the oldest answers until they fit, and says how much is left.
fn prune(folder: &Path, bound: u64) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.len() >= NAME && name.bytes().take(NAME).all(|b| b.is_ascii_hexdigit())
        })
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    let mut size: u64 = files.iter().map(|(_, length, _)| length).sum();
    files.sort();
    // Below the bound, so that the next answer does not read the folder again.
    let target = bound - bound / 8;
    for (_, length, path) in files {
        if size <= target {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            size -= length;
        }
    }
    size
}

/// Questions on their way, for those who ask the same while they are.
pub(crate) struct Flights<T>(Mutex<HashMap<String, watch::Receiver<Option<T>>>>);

impl<T> Default for Flights<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

pub(crate) enum Join<'a, T> {
    /// Nobody is asking it: ask, and tell the answer.
    Mine(Flight<'a, T>),
    /// Somebody is: wait for theirs. It closes empty if they give up.
    Theirs(watch::Receiver<Option<T>>),
}

pub(crate) struct Flight<'a, T> {
    flights: &'a Flights<T>,
    pub key: &'a str,
    answer: watch::Sender<Option<T>>,
}

impl<T> Flights<T> {
    pub fn join<'a>(&'a self, key: &'a str) -> Join<'a, T> {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(other) = asked.get(key) {
            return Join::Theirs(other.clone());
        }
        let (answer, others) = watch::channel(None);
        asked.insert(key.to_owned(), others);
        Join::Mine(Flight {
            flights: self,
            key,
            answer,
        })
    }
}

impl<T> Flight<'_, T> {
    pub fn land(self, answer: T) {
        self.answer.send_replace(Some(answer));
    }
}

impl<T> Drop for Flight<'_, T> {
    fn drop(&mut self) {
        let mut asked = self
            .flights
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        asked.remove(self.key);
    }
}

/// The same question asked at the same time is asked once.
pub(crate) struct Once<T>(Mutex<HashMap<String, Arc<OnceCell<T>>>>);

impl<T> Default for Once<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Clone> Once<T> {
    pub async fn run(&self, key: &str, ask: impl Future<Output = T>) -> T {
        let cell = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key.to_owned())
            .or_default()
            .clone();
        let leave = Leave {
            once: self,
            key,
            cell,
        };
        leave.cell.get_or_init(|| ask).await.clone()
    }
}

/// The last one to leave, answered or given up, takes the question with it.
struct Leave<'a, T> {
    once: &'a Once<T>,
    key: &'a str,
    cell: Arc<OnceCell<T>>,
}

impl<T> Drop for Leave<'_, T> {
    fn drop(&mut self) {
        let mut asked = self.once.0.lock().unwrap_or_else(PoisonError::into_inner);
        // One hold is the map's and one is ours.
        if Arc::strong_count(&self.cell) == 2
            && asked
                .get(self.key)
                .is_some_and(|cell| Arc::ptr_eq(cell, &self.cell))
        {
            asked.remove(self.key);
        }
    }
}
