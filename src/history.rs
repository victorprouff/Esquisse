//! History of publications (step 6.1): read from the clone with `git log`,
//! each changed file attached to an entry of the theme contract. Nothing
//! Git-specific (ids, paths, diffs) is meant to reach the user: the web
//! layer shows who, when, and which entries changed.

use chrono::{DateTime, FixedOffset};

use crate::content::index::ENTRY_FILE;
use crate::content::photos::is_image_name;
use crate::contract::Contract;
use crate::repo::{Repo, RepoError};

/// Publications per page of the history.
pub const PAGE_SIZE: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub kind: ChangeKind,
    /// Path relative to the site root, `/` separators.
    pub path: String,
}

/// One commit, as `git log` gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    /// Commit id: internal (to check that the commit shown is still the
    /// last one), never displayed.
    pub id: String,
    /// More than one parent: a merge, made outside Esquisse.
    pub merge: bool,
    /// No parent: the first commit of the repository.
    pub root: bool,
    pub author: String,
    pub date: DateTime<FixedOffset>,
    pub subject: String,
    pub files: Vec<FileChange>,
}

/// What a file belongs to in the contract.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Owner {
    Entry { type_id: String, slug: String },
    Single { id: String },
}

/// The entry a file belongs to, or `None` for a file outside the folders
/// the contract declares (theme, configuration…). The most specific type
/// folder wins (`content/series/x/…` is a series even if pages live in
/// `content`).
pub fn owner_of(contract: &Contract, path: &str) -> Option<Owner> {
    if let Some(single) = contract.singles.iter().find(|s| s.file == path) {
        return Some(Owner::Single {
            id: single.id.clone(),
        });
    }
    contract
        .types
        .iter()
        .filter_map(|ct| {
            let rest = path.strip_prefix(&ct.folder)?.strip_prefix('/')?;
            let (slug, inner) = rest.split_once('/')?;
            if inner.is_empty() || !crate::content::index::is_entry_name(ct, slug) {
                return None;
            }
            Some((ct.folder.len(), ct.id.clone(), slug.to_string()))
        })
        .max_by_key(|(len, _, _)| *len)
        .map(|(_, type_id, slug)| Owner::Entry { type_id, slug })
}

/// What a publication did to one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryChange {
    pub owner: Owner,
    /// The entry's file appeared (new entry)…
    pub created: bool,
    /// …or disappeared (deleted entry).
    pub deleted: bool,
    /// Its text or fields changed.
    pub edited: bool,
    pub photos_added: usize,
    pub photos_removed: usize,
    pub photos_replaced: usize,
}

/// A commit with its changes attached to entries.
#[derive(Debug, Clone, PartialEq)]
pub struct Publication {
    pub commit: Commit,
    /// Entries touched, in the order of their first file.
    pub entries: Vec<EntryChange>,
    /// Touches files outside the contract's folders, or is a merge: made
    /// outside Esquisse, never undone from it.
    pub outside: bool,
    /// Committed here but not on the remote yet (push failed).
    pub pending: bool,
}

/// Attaches a commit's files to entries.
pub fn summarize(contract: &Contract, commit: Commit, pending: bool) -> Publication {
    let mut entries: Vec<EntryChange> = Vec::new();
    let mut outside = commit.merge || commit.root;
    for file in &commit.files {
        let Some(owner) = owner_of(contract, &file.path) else {
            outside = true;
            continue;
        };
        let main_file = match &owner {
            Owner::Single { .. } => true,
            Owner::Entry { .. } => file.path.rsplit('/').next() == Some(ENTRY_FILE),
        };
        let change = match entries.iter_mut().position(|e| e.owner == owner) {
            Some(i) => &mut entries[i],
            None => {
                entries.push(EntryChange {
                    owner,
                    created: false,
                    deleted: false,
                    edited: false,
                    photos_added: 0,
                    photos_removed: 0,
                    photos_replaced: 0,
                });
                let last = entries.len() - 1;
                &mut entries[last]
            }
        };
        if main_file {
            match file.kind {
                ChangeKind::Added => change.created = true,
                ChangeKind::Deleted => change.deleted = true,
                ChangeKind::Modified => change.edited = true,
            }
        } else if is_image_name(&file.path) {
            match file.kind {
                ChangeKind::Added => change.photos_added += 1,
                ChangeKind::Deleted => change.photos_removed += 1,
                ChangeKind::Modified => change.photos_replaced += 1,
            }
        }
    }
    Publication {
        commit,
        entries,
        outside,
        pending,
    }
}

/// Format given to `git log`: records start with `\x1e`, fields are
/// separated by `\x1f`; with `-z`, the header ends with a NUL and each
/// changed file is « status NUL path NUL ».
const FORMAT: &str = "--format=%x1e%H%x1f%P%x1f%an%x1f%aI%x1f%s";

/// Parses the output of `git log -z --name-status` with [`FORMAT`].
/// Records that cannot be read (unexpected date…) are skipped.
pub fn parse_log(out: &str) -> Vec<Commit> {
    out.split('\x1e')
        .filter(|r| !r.trim_matches(['\0', '\n']).is_empty())
        .filter_map(|record| {
            let (header, rest) = record.split_once('\0').unwrap_or((record, ""));
            let mut fields = header.split('\x1f');
            let id = fields.next()?.trim().to_string();
            let parents = fields.next()?.split_whitespace().count();
            let author = fields.next()?.to_string();
            let date = DateTime::parse_from_rfc3339(fields.next()?.trim()).ok()?;
            let subject = fields.next().unwrap_or("").trim_end().to_string();
            let mut parts = rest.trim_start_matches('\n').split('\0');
            let mut files = Vec::new();
            while let (Some(status), Some(path)) = (parts.next(), parts.next()) {
                let kind = match status.trim().chars().next() {
                    Some('A') => ChangeKind::Added,
                    Some('D') => ChangeKind::Deleted,
                    Some(_) => ChangeKind::Modified,
                    None => break,
                };
                files.push(FileChange {
                    kind,
                    path: path.to_string(),
                });
            }
            Some(Commit {
                id,
                merge: parents > 1,
                root: parents == 0,
                author,
                date,
                subject,
                files,
            })
        })
        .collect()
}

/// Which part of the history to read.
#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Publications to skip (pagination).
    pub skip: usize,
    /// Only the publications touching this file or folder (an entry).
    pub path: Option<String>,
}

/// A page of history.
#[derive(Debug, Clone)]
pub struct Page {
    pub publications: Vec<Publication>,
    /// More publications after this page.
    pub more: bool,
}

/// Title of an entry's main file as it was at `rev` (before a deletion,
/// say), if the file existed there and has one.
pub async fn title_at(repo: &Repo, rev: &str, file: &str) -> Option<String> {
    let raw = repo.git(&["show", &format!("{rev}:{file}")]).await.ok()?;
    crate::content::document::Document::parse(raw)
        .ok()?
        .summary()
        .title
        .filter(|t| !t.trim().is_empty())
}

/// Date of the last publication before `rev` that touched `path` (the
/// version an undo brings back).
pub async fn previous_change(repo: &Repo, rev: &str, path: &str) -> Option<DateTime<FixedOffset>> {
    let out = repo
        .git(&[
            "log",
            "-1",
            "--first-parent",
            "--format=%aI",
            &format!("{rev}^"),
            "--",
            path,
        ])
        .await
        .ok()?;
    DateTime::parse_from_rfc3339(out.trim()).ok()
}

/// Folder (entry) or file (single page) of an owner, relative to the site.
pub fn owner_path(contract: &Contract, owner: &Owner) -> Option<String> {
    match owner {
        Owner::Entry { type_id, slug } => {
            let ct = contract.content_type(type_id)?;
            Some(format!("{}/{slug}", ct.folder))
        }
        Owner::Single { id } => Some(contract.single(id)?.file.clone()),
    }
}

/// Main file of an owner (`…/index.md`, or the single page's file).
pub fn owner_file(contract: &Contract, owner: &Owner) -> Option<String> {
    match owner {
        Owner::Entry { .. } => Some(format!("{}/{ENTRY_FILE}", owner_path(contract, owner)?)),
        Owner::Single { .. } => owner_path(contract, owner),
    }
}

/// Lock key of an owner, as the forms use it (`serie/printemps`,
/// `single/accueil`).
pub fn lock_key(owner: &Owner) -> String {
    match owner {
        Owner::Entry { type_id, slug } => format!("{type_id}/{slug}"),
        Owner::Single { id } => format!("single/{id}"),
    }
}

/// The last publication of the branch, if any.
pub async fn latest(repo: &Repo, contract: &Contract) -> Result<Option<Publication>, RepoError> {
    Ok(read(repo, contract, &Query::default())
        .await?
        .publications
        .into_iter()
        .next())
}

/// Reads one page of history from the clone, most recent first. Follows the
/// branch's first parents: a merged branch shows as its merge.
pub async fn read(repo: &Repo, contract: &Contract, query: &Query) -> Result<Page, RepoError> {
    let count = format!("-n{}", PAGE_SIZE + 1);
    let skip = format!("--skip={}", query.skip);
    let mut args = vec![
        "log",
        "-z",
        "--no-renames",
        "--name-status",
        "--first-parent",
        FORMAT,
        &count,
        &skip,
        "HEAD",
        "--",
    ];
    if let Some(path) = &query.path {
        args.push(path);
    }
    let out = repo.git(&args).await?;
    let pending = repo.unpushed_ids().await?;
    let mut commits = parse_log(&out);
    let more = commits.len() > PAGE_SIZE;
    commits.truncate(PAGE_SIZE);
    let publications = commits
        .into_iter()
        .map(|c| {
            let is_pending = pending.contains(&c.id);
            summarize(contract, c, is_pending)
        })
        .collect();
    Ok(Page { publications, more })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract() -> Contract {
        let site = tempfile::tempdir().expect("dossier temporaire");
        std::fs::create_dir_all(site.path().join("content/series")).expect("dossiers");
        crate::contract::parse(
            r#"
version = 1

[[types]]
id = "serie"
label = "Série"
label_plural = "Séries"
folder = "content/series"
photos = true
body = true

[[types]]
id = "page"
label = "Page"
label_plural = "Pages"
folder = "content"
exclude = ["series"]
body = true

[[singles]]
id = "accueil"
label = "Accueil"
file = "content/_index.md"
body = true
"#,
            site.path(),
            std::path::Path::new("cms.toml"),
        )
        .expect("contrat de test")
        .contract
    }

    fn entry(t: &str, s: &str) -> Option<Owner> {
        Some(Owner::Entry {
            type_id: t.into(),
            slug: s.into(),
        })
    }

    #[test]
    fn files_belong_to_the_most_specific_entry() {
        let c = contract();
        assert_eq!(
            owner_of(&c, "content/series/printemps/index.md"),
            entry("serie", "printemps")
        );
        assert_eq!(
            owner_of(&c, "content/series/printemps/a.jpg"),
            entry("serie", "printemps")
        );
        assert_eq!(
            owner_of(&c, "content/carnet/index.md"),
            entry("page", "carnet")
        );
        assert_eq!(
            owner_of(&c, "content/_index.md"),
            Some(Owner::Single {
                id: "accueil".into()
            })
        );
        assert_eq!(
            owner_of(&c, "content/series/_index.md"),
            None,
            "liste des séries"
        );
        assert_eq!(
            owner_of(&c, "content/a-propos.md"),
            None,
            "fichier non déclaré"
        );
        assert_eq!(owner_of(&c, "themes/galerie/cms.toml"), None);
        assert_eq!(owner_of(&c, "contentx/a/index.md"), None, "préfixe exact");
        assert_eq!(owner_of(&c, "hugo.toml"), None);
    }

    #[test]
    fn parses_git_log_output() {
        let out = "\x1eaaa\x1fppp\x1fMichel Prouff\x1f2026-12-20T14:32:00+01:00\x1fMichel : nouvelle série « Printemps »\0\nA\0content/series/printemps/index.md\0A\0content/series/printemps/a b.jpg\0\
\x1ebbb\x1fp1 p2\x1fVictor\x1f2026-12-19T09:00:00+01:00\x1fMerge branch 'x'\0\
\x1eccc\x1f\x1fVictor\x1f2026-12-18T08:00:00Z\x1fInit\0\nM\0hugo.toml\0D\0content/vieux/index.md\0";
        let commits = parse_log(out);
        assert_eq!(commits.len(), 3);
        assert_eq!(commits[0].id, "aaa");
        assert_eq!(commits[0].author, "Michel Prouff");
        assert_eq!(commits[0].subject, "Michel : nouvelle série « Printemps »");
        assert_eq!(commits[0].date.to_rfc3339(), "2026-12-20T14:32:00+01:00");
        assert_eq!(
            commits[0].files,
            [
                FileChange {
                    kind: ChangeKind::Added,
                    path: "content/series/printemps/index.md".into()
                },
                FileChange {
                    kind: ChangeKind::Added,
                    path: "content/series/printemps/a b.jpg".into()
                },
            ]
        );
        assert!(!commits[0].merge);
        assert!(commits[1].merge);
        assert!(commits[1].files.is_empty());
        assert!(
            !commits[2].merge && commits[2].root,
            "premier commit sans parent"
        );
        assert!(!commits[0].root);
        assert_eq!(commits[2].files[1].kind, ChangeKind::Deleted);
        assert!(parse_log("").is_empty());
    }

    #[test]
    fn summarizes_changes_per_entry() {
        let c = contract();
        let commit = |files: &[(ChangeKind, &str)]| Commit {
            id: "x".into(),
            merge: false,
            root: false,
            author: "Michel".into(),
            date: DateTime::parse_from_rfc3339("2026-12-20T14:32:00+01:00").unwrap(),
            subject: "s".into(),
            files: files
                .iter()
                .map(|(kind, path)| FileChange {
                    kind: *kind,
                    path: (*path).into(),
                })
                .collect(),
        };
        use ChangeKind::*;
        let p = summarize(
            &c,
            commit(&[
                (Added, "content/series/printemps/index.md"),
                (Added, "content/series/printemps/a.jpg"),
                (Added, "content/series/printemps/b.JPEG"),
                (Modified, "content/_index.md"),
                (Deleted, "content/carnet/c.jpg"),
                (Modified, "content/carnet/d.jpg"),
                (Added, "content/carnet/notes.txt"),
            ]),
            false,
        );
        assert!(!p.outside);
        assert_eq!(p.entries.len(), 3);
        let s = &p.entries[0];
        assert_eq!(s.owner, entry("serie", "printemps").unwrap());
        assert!(s.created && !s.deleted && !s.edited);
        assert_eq!(s.photos_added, 2);
        assert!(p.entries[1].edited, "page unique modifiée");
        let page = &p.entries[2];
        assert!(!page.created && !page.edited);
        assert_eq!((page.photos_removed, page.photos_replaced), (1, 1));

        let deleted = summarize(
            &c,
            commit(&[
                (Deleted, "content/series/x/index.md"),
                (Deleted, "content/series/x/a.jpg"),
            ]),
            false,
        );
        assert!(deleted.entries[0].deleted);
        assert_eq!(deleted.entries[0].photos_removed, 1);

        let theme = summarize(
            &c,
            commit(&[
                (Modified, "content/carnet/index.md"),
                (Modified, "themes/galerie/layouts/a.html"),
            ]),
            false,
        );
        assert!(theme.outside, "fichier hors contrat");
        assert_eq!(theme.entries.len(), 1);

        let mut merge = commit(&[]);
        merge.merge = true;
        assert!(summarize(&c, merge, false).outside);
    }
}
