//! The `photos` field, on every entry of the test site (step 3.1).

mod common;

use std::path::{Path, PathBuf};

use esquisse::content::document::{Document, FrontMatterFormat};
use esquisse::content::photos::{self, Photo};

fn yaml_entries() -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.file_name().is_some_and(|n| n == "index.md") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&Path::new(common::FIXTURE).join("content"), &mut files);
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let raw = std::fs::read_to_string(&p).unwrap();
            (p, raw)
        })
        .filter(|(_, raw)| {
            Document::parse(raw.clone()).unwrap().format() == FrontMatterFormat::Yaml
        })
        .collect()
}

fn photo(src: &str, title: &str, caption: &str) -> Photo {
    let mut p = Photo::new(src);
    p.title = title.to_string();
    p.caption = caption.to_string();
    p
}

/// Lines of `b` that are not in `a`, and conversely (multiset difference).
fn diff(a: &str, b: &str) -> (Vec<String>, Vec<String>) {
    let la: Vec<&str> = a.split_inclusive('\n').collect();
    let lb: Vec<&str> = b.split_inclusive('\n').collect();
    let mut removed: Vec<String> = Vec::new();
    let mut added: Vec<&str> = lb.clone();
    for l in &la {
        if let Some(i) = added.iter().position(|x| x == l) {
            added.remove(i);
        } else {
            removed.push(l.to_string());
        }
    }
    (removed, added.into_iter().map(str::to_string).collect())
}

#[test]
fn adding_photos_touches_nothing_else() {
    let list = vec![
        photo("photo-01.jpg", "Premier rayon", ""),
        photo(
            "photo-02.jpg",
            "",
            "Une légende : avec « guillemets », # et l'apostrophe",
        ),
        photo("photo-03.jpg", "", ""),
    ];
    for (path, raw) in yaml_entries() {
        let mut doc = Document::parse(raw.clone()).unwrap();
        assert!(photos::read(&doc).unwrap().is_empty(), "{}", path.display());
        let cover = photos::read_cover(&doc);
        photos::write(&mut doc, &list, cover.as_deref()).unwrap();
        let (removed, added) = diff(&raw, doc.as_str());
        assert!(
            removed.is_empty(),
            "{} : lignes perdues {removed:?}",
            path.display()
        );
        assert_eq!(added[0], "photos:\n", "{}", path.display());
        let again = Document::parse(doc.as_str().to_string()).unwrap();
        assert_eq!(photos::read(&again).unwrap(), list, "{}", path.display());
        assert_eq!(photos::read_cover(&again), cover);
        assert_eq!(again.body(), Document::parse(raw).unwrap().body());

        // Unchanged rewrite: identical bytes.
        let before = doc.as_str().to_string();
        photos::write(&mut doc, &list, cover.as_deref()).unwrap();
        assert_eq!(doc.as_str(), before);

        // Reordering changes only lines of the photos block.
        let mut reordered = list.clone();
        reordered.reverse();
        photos::write(&mut doc, &reordered, cover.as_deref()).unwrap();
        let (removed, added) = diff(&before, doc.as_str());
        assert!(
            removed.iter().chain(&added).all(|l| l.starts_with("  ")),
            "{} : {removed:?} {added:?}",
            path.display()
        );
    }
}

#[test]
fn resources_fediverse_and_comments_are_intact() {
    let raw = std::fs::read_to_string(
        Path::new(common::FIXTURE).join("content/series/renards-a-l-aube/index.md"),
    )
    .unwrap();
    let mut doc = Document::parse(raw.clone()).unwrap();
    photos::write(
        &mut doc,
        &[photo("photo-03.jpg", "La renarde", "")],
        Some("photo-03.jpg"),
    )
    .unwrap();
    for line in [
        "  tootId: \"\"   # ID du pouet d'annonce : active les commentaires\n",
        "resources:\n",
        "      caption: \"Elle a observé l'affût une longue minute avant de repartir.\"\n",
        "cover: \"photo-03.jpg\"\n",
    ] {
        assert!(doc.as_str().contains(line), "{line:?}\n{}", doc.as_str());
    }
}

/// Small deterministic generator (no extra dependency).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn fuzz_titles_and_captions_round_trip() {
    let pieces = [
        "a", "É", " ", ":", ": ", "#", " #", "'", "\"", "\\", "- ", "[", "]", "{", "}", ",", "&",
        "*", "!", "|", ">", "%", "@", "`", "?", "\t", "true", "null", "~", "0", "1.5", "🦊", "---",
    ];
    let mut rng = Rng(0x9E3779B97F4A7C15);
    for _ in 0..2000 {
        let mut text = || {
            let n = (rng.next() % 5) as usize;
            (0..n)
                .map(|_| pieces[(rng.next() % pieces.len() as u64) as usize])
                .collect::<String>()
        };
        let list = vec![
            photo("a.jpg", &text(), &text()),
            photo("b.jpg", &text(), ""),
        ];
        let mut doc = Document::parse("---\ntitle: x\n---\n").unwrap();
        photos::write(&mut doc, &list, Some("b.jpg")).unwrap();
        let read = photos::read(&Document::parse(doc.as_str()).unwrap()).unwrap();
        let expected: Vec<Photo> = list
            .iter()
            .map(|p| photo(&p.src, p.title.trim(), p.caption.trim()))
            .collect();
        assert_eq!(read, expected, "{}", doc.as_str());
    }
}
