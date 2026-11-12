//! Text helpers: accent folding for sorting and slugs.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Lowercase, without accents (`Forêt` → `foret`, `Œuvre` → `oeuvre`).
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfd() {
        if is_combining_mark(c) {
            continue;
        }
        match c {
            'œ' | 'Œ' => out.push_str("oe"),
            'æ' | 'Æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Maximum length of a slug.
pub const SLUG_MAX: usize = 60;

/// Slug derived from a title: lowercase, accents removed, every character
/// outside `[a-z0-9]` replaced by `-`, dashes merged and trimmed, at most
/// 60 characters (cut on a dash when possible). Empty if nothing is left.
pub fn slugify(title: &str) -> String {
    let mut slug = String::new();
    for c in fold(title).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let mut slug = slug.trim_end_matches('-').to_string();
    if slug.len() > SLUG_MAX {
        let cut = &slug[..SLUG_MAX];
        // Prefer not to cut a word in half.
        slug = match cut.rfind('-') {
            Some(i) if i >= SLUG_MAX / 2 => cut[..i].to_string(),
            _ => cut.trim_end_matches('-').to_string(),
        };
    }
    slug
}

/// First free slug: `base`, then `base-2`, `base-3`… `taken` says whether a
/// candidate is already used. The suffix never pushes the slug beyond 60
/// characters.
pub fn unique_slug(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    for n in 2.. {
        let suffix = format!("-{n}");
        let room = SLUG_MAX.saturating_sub(suffix.len());
        let stem = if base.len() > room {
            base[..room].trim_end_matches('-')
        } else {
            base
        };
        let candidate = format!("{stem}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    unreachable!("an infinite range always yields a free slug")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Renards à l'aube"), "renards-a-l-aube");
        assert_eq!(slugify("Forêt de brume"), "foret-de-brume");
        assert_eq!(slugify("  Œuvres d'été — 2026 !  "), "oeuvres-d-ete-2026");
        assert_eq!(slugify("C'est ça : « Noël » / Ü"), "c-est-ca-noel-u");
        assert_eq!(slugify("../../etc/passwd"), "etc-passwd");
        assert_eq!(slugify("🦊🦊"), "");
        assert_eq!(slugify("---"), "");
        let long =
            "Une très longue promenade matinale dans la brume épaisse de la forêt de Rambouillet";
        let s = slugify(long);
        assert!(s.len() <= SLUG_MAX, "{s}");
        assert_eq!(
            s,
            "une-tres-longue-promenade-matinale-dans-la-brume-epaisse-de"
        );
        assert_eq!(slugify(&"a".repeat(100)).len(), SLUG_MAX);
    }

    #[test]
    fn unique_slugs() {
        let taken = ["serie", "serie-2"];
        assert_eq!(unique_slug("autre", |s| taken.contains(&s)), "autre");
        assert_eq!(unique_slug("serie", |s| taken.contains(&s)), "serie-3");
        let base = "a".repeat(SLUG_MAX);
        let s = unique_slug(&base, |s| s == base);
        assert_eq!(s.len(), SLUG_MAX);
        assert!(s.ends_with("-2"));
    }

    #[test]
    fn folds_accents_and_ligatures() {
        assert_eq!(fold("Forêt de BRUME"), "foret de brume");
        assert_eq!(fold("Œuvre à l'aube"), "oeuvre a l'aube");
    }
}
