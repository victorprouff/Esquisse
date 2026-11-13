//! Photos uploaded but not yet saved: `DATA_DIR/pending/<type>/<slug>/<user>/`.
//!
//! Nothing is committed until « Enregistrer » or « Publier ». Each folder
//! holds the processed JPEG files and `order.txt` (upload order). Cancelling
//! clears it; leftovers older than a day are removed at startup.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use super::unique_name;

const ORDER_FILE: &str = "order.txt";

/// Whose pending photos, for which entry. Every part has been validated
/// (type id from the contract, existing entry folder name, configured user).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingKey {
    pub type_id: String,
    pub slug: String,
    pub user: String,
}

/// Pending photos of all entries and users.
pub struct PendingStore {
    root: PathBuf,
    /// Serialises changes to `order.txt` (uploads may arrive in parallel).
    lock: Mutex<()>,
}

impl PendingStore {
    pub fn new(root: PathBuf) -> PendingStore {
        PendingStore {
            root,
            lock: Mutex::new(()),
        }
    }

    fn dir(&self, key: &PendingKey) -> PathBuf {
        self.root.join(&key.type_id).join(&key.slug).join(&key.user)
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Names of the pending photos, in upload order.
    pub fn list(&self, key: &PendingKey) -> Vec<String> {
        let dir = self.dir(key);
        std::fs::read_to_string(dir.join(ORDER_FILE))
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|n| crate::content::photos::is_safe_src(n) && dir.join(n).is_file())
            .map(str::to_string)
            .collect()
    }

    /// Path of a pending photo, if it exists.
    pub fn path(&self, key: &PendingKey, name: &str) -> Option<PathBuf> {
        if !crate::content::photos::is_safe_src(name) {
            return None;
        }
        let p = self.dir(key).join(name);
        p.is_file().then_some(p)
    }

    /// Stores a processed photo under a name derived from `wanted`, unique
    /// among the pending photos and the files of the entry folder
    /// (`taken_in_entry`). Returns the name used.
    pub fn add(
        &self,
        key: &PendingKey,
        wanted: &str,
        jpeg: &[u8],
        taken_in_entry: impl Fn(&str) -> bool,
    ) -> std::io::Result<String> {
        let _guard = self.guard();
        let dir = self.dir(key);
        std::fs::create_dir_all(&dir)?;
        let pending = self.list(key);
        let name = unique_name(wanted, |n| {
            taken_in_entry(n) || pending.iter().any(|p| p == n) || dir.join(n).exists()
        });
        crate::content::write::write_bytes_atomic(&dir.join(&name), jpeg)
            .map_err(std::io::Error::other)?;
        let mut order = pending;
        order.push(name.clone());
        crate::content::write::write_atomic(&dir.join(ORDER_FILE), &(order.join("\n") + "\n"))
            .map_err(std::io::Error::other)?;
        Ok(name)
    }

    /// Removes one pending photo.
    pub fn remove(&self, key: &PendingKey, name: &str) {
        let _guard = self.guard();
        let Some(path) = self.path(key, name) else {
            return;
        };
        let _ = std::fs::remove_file(path);
        let order: Vec<String> = self.list(key);
        let _ = crate::content::write::write_atomic(
            &self.dir(key).join(ORDER_FILE),
            &(order.join("\n") + "\n"),
        );
    }

    /// Removes every pending photo of the key.
    pub fn clear(&self, key: &PendingKey) {
        let _guard = self.guard();
        let _ = std::fs::remove_dir_all(self.dir(key));
    }

    /// Removes the pending photos of every user for an entry (deleted entry).
    pub fn clear_entry(&self, type_id: &str, slug: &str) {
        let _guard = self.guard();
        let _ = std::fs::remove_dir_all(self.root.join(type_id).join(slug));
    }

    /// Removes pending folders not touched for `older_than`. Returns how
    /// many were removed.
    pub fn cleanup(&self, older_than: Duration) -> usize {
        let _guard = self.guard();
        let now = SystemTime::now();
        let mut removed = 0;
        for user_dir in dirs_at_depth(&self.root, 3) {
            let old = std::fs::metadata(user_dir.join(ORDER_FILE))
                .or_else(|_| std::fs::metadata(&user_dir))
                .and_then(|m| m.modified())
                .map(|t| now.duration_since(t).unwrap_or_default() >= older_than)
                .unwrap_or(false);
            if old && std::fs::remove_dir_all(&user_dir).is_ok() {
                removed += 1;
            }
        }
        removed
    }
}

fn dirs_at_depth(root: &Path, depth: usize) -> Vec<PathBuf> {
    let mut current = vec![root.to_path_buf()];
    for _ in 0..depth {
        current = current
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> PendingKey {
        PendingKey {
            type_id: "serie".into(),
            slug: "printemps".into(),
            user: "michel".into(),
        }
    }

    #[test]
    fn add_list_remove_clear() {
        let tmp = tempfile::tempdir().unwrap();
        let store = PendingStore::new(tmp.path().to_path_buf());
        assert!(store.list(&key()).is_empty());
        let a = store.add(&key(), "photo.jpg", b"a", |_| false).unwrap();
        let b = store.add(&key(), "photo.jpg", b"b", |_| false).unwrap();
        let c = store
            .add(&key(), "existe.jpg", b"c", |n| n == "existe.jpg")
            .unwrap();
        assert_eq!(
            (a.as_str(), b.as_str(), c.as_str()),
            ("photo.jpg", "photo-2.jpg", "existe-2.jpg")
        );
        assert_eq!(
            store.list(&key()),
            ["photo.jpg", "photo-2.jpg", "existe-2.jpg"]
        );
        store.remove(&key(), "photo.jpg");
        assert_eq!(store.list(&key()), ["photo-2.jpg", "existe-2.jpg"]);
        assert!(store.path(&key(), "../order.txt").is_none());
        let other = PendingKey {
            user: "victor".into(),
            ..key()
        };
        assert!(store.list(&other).is_empty());
        store.clear(&key());
        assert!(store.list(&key()).is_empty());
    }

    #[test]
    fn cleanup_removes_old_folders_only() {
        let tmp = tempfile::tempdir().unwrap();
        let store = PendingStore::new(tmp.path().to_path_buf());
        store.add(&key(), "a.jpg", b"a", |_| false).unwrap();
        assert_eq!(store.cleanup(Duration::from_secs(3600)), 0);
        assert_eq!(store.cleanup(Duration::ZERO), 1);
        assert!(store.list(&key()).is_empty());
    }
}
