//! Incremental copy of the site working copy into a preview workspace.
//!
//! The copy is made to look exactly like the source: files that differ
//! (size or modification time) are copied again, files that disappeared are
//! removed. Copied files get the source's modification time, so an unchanged
//! file is never read twice, and a file changed in the workspace (the
//! overlay of an unsaved entry) is copied back on the next run.

use std::fs;
use std::io;
use std::path::Path;

/// What a mirror run did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MirrorStats {
    pub copied: usize,
    pub removed: usize,
}

/// Makes `dst` an exact copy of `src`, skipping `.git` (directories and
/// submodule files) and symbolic links.
pub fn mirror(src: &Path, dst: &Path) -> io::Result<MirrorStats> {
    let mut stats = MirrorStats::default();
    fs::create_dir_all(dst)?;
    mirror_dir(src, dst, &mut stats)?;
    Ok(stats)
}

fn mirror_dir(src: &Path, dst: &Path, stats: &mut MirrorStats) -> io::Result<()> {
    let mut kept = std::collections::HashSet::new();
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(&name);
        if ty.is_dir() {
            if to.exists() && !to.is_dir() {
                fs::remove_file(&to)?;
                stats.removed += 1;
            }
            fs::create_dir_all(&to)?;
            mirror_dir(&from, &to, stats)?;
            kept.insert(name);
        } else if ty.is_file() {
            if to.is_dir() {
                fs::remove_dir_all(&to)?;
                stats.removed += 1;
            }
            let meta = entry.metadata()?;
            if !same_file(&meta, &to) {
                copy_file(&from, &to, &meta)?;
                stats.copied += 1;
            }
            kept.insert(name);
        } else {
            tracing::debug!(path = %from.display(), "lien symbolique ignoré dans l'aperçu");
        }
    }
    for entry in fs::read_dir(dst)? {
        let entry = entry?;
        if kept.contains(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
        stats.removed += 1;
    }
    Ok(())
}

/// Whether `to` has the same size and modification time as the source.
fn same_file(src: &fs::Metadata, to: &Path) -> bool {
    let Ok(dst) = fs::metadata(to) else {
        return false;
    };
    dst.is_file()
        && dst.len() == src.len()
        && matches!((dst.modified(), src.modified()), (Ok(a), Ok(b)) if a == b)
}

fn copy_file(from: &Path, to: &Path, meta: &fs::Metadata) -> io::Result<()> {
    // Removing first: a file written by the overlay may be read-only or a
    // hard link in some setups; a fresh file is always safe.
    if to.exists() {
        fs::remove_file(to)?;
    }
    fs::copy(from, to)?;
    if let Ok(modified) = meta.modified() {
        fs::File::options()
            .write(true)
            .open(to)?
            .set_modified(modified)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn copies_then_only_changes() {
        let t = tmp();
        let (src, dst) = (t.path().join("src"), t.path().join("dst"));
        fs::create_dir_all(src.join("a/b")).unwrap();
        fs::create_dir_all(src.join(".git")).unwrap();
        fs::write(src.join(".git/HEAD"), "x").unwrap();
        fs::write(src.join("a/b/f.txt"), "un").unwrap();
        fs::write(src.join("g.txt"), "deux").unwrap();

        let s = mirror(&src, &dst).unwrap();
        assert_eq!(s.copied, 2);
        assert!(!dst.join(".git").exists());
        assert_eq!(fs::read_to_string(dst.join("a/b/f.txt")).unwrap(), "un");

        // Nothing changed: nothing copied.
        assert_eq!(mirror(&src, &dst).unwrap(), MirrorStats::default());

        // The workspace is modified (overlay): put back on the next run.
        fs::write(dst.join("g.txt"), "modifié").unwrap();
        fs::write(dst.join("extra.txt"), "en trop").unwrap();
        fs::create_dir_all(dst.join("dossier-en-trop")).unwrap();
        let s = mirror(&src, &dst).unwrap();
        assert_eq!(s.copied, 1);
        assert_eq!(s.removed, 2);
        assert_eq!(fs::read_to_string(dst.join("g.txt")).unwrap(), "deux");
        assert!(!dst.join("extra.txt").exists());

        // A file removed from the source disappears; a file became a folder.
        fs::remove_file(src.join("g.txt")).unwrap();
        fs::create_dir_all(src.join("g.txt")).unwrap();
        fs::remove_dir_all(src.join("a")).unwrap();
        mirror(&src, &dst).unwrap();
        assert!(dst.join("g.txt").is_dir());
        assert!(!dst.join("a").exists());
    }
}
