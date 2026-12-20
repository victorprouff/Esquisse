//! French wording helpers: articles and adjectives agreeing with a type
//! label, and human-readable dates.
//!
//! The contract only gives a label (« Série », « Page », « Œuvre »), not its
//! gender. Heuristic: a label whose last word ends in « e » (série, page,
//! œuvre) or is « photo » is feminine, anything else masculine. Wrong for a
//! few words (« article », « livre »), harmless: only wording changes.

use crate::content::text::fold;
use crate::contract::{ContentType, Gender};

/// Whether a type's label is feminine: the contract's `gender` if declared,
/// otherwise the heuristic below.
pub fn feminine(ct: &ContentType) -> bool {
    match ct.gender {
        Some(Gender::Feminine) => true,
        Some(Gender::Masculine) => false,
        None => is_feminine(&ct.label),
    }
}

/// Whether the label is treated as feminine.
/// The text with its first letter in lower case (« Série « X » » →
/// « série « X » »), to fit it in a sentence.
pub fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn is_feminine(label: &str) -> bool {
    let f = fold(label.trim());
    let last_word = f.split_whitespace().last().unwrap_or("");
    last_word.ends_with('e') || last_word == "photo"
}

fn starts_with_vowel(label: &str) -> bool {
    fold(label.trim())
        .chars()
        .next()
        .is_some_and(|c| "aeiouyh".contains(c))
}

/// Label in lowercase, except acronyms (« FAQ » stays « FAQ »).
pub fn lower(label: &str) -> String {
    let t = label.trim();
    if t.chars().nth(1).is_some_and(char::is_uppercase) {
        return t.to_string();
    }
    let mut it = t.chars();
    match it.next() {
        Some(first) => first.to_lowercase().chain(it).collect(),
        None => String::new(),
    }
}

/// « la série », « l'œuvre », « le carnet ».
pub fn definite(label: &str, feminine: bool) -> String {
    let l = lower(label);
    if starts_with_vowel(label) {
        format!("l'{l}")
    } else if feminine {
        format!("la {l}")
    } else {
        format!("le {l}")
    }
}

/// « de la série », « de l'œuvre », « du carnet ».
pub fn of_definite(label: &str, feminine: bool) -> String {
    let d = definite(label, feminine);
    match d.strip_prefix("le ") {
        Some(rest) => format!("du {rest}"),
        None => format!("de {d}"),
    }
}

/// « Nouvelle série », « Nouvel article », « Nouveau carnet ».
pub fn new_label(label: &str, feminine: bool) -> String {
    let l = lower(label);
    if feminine {
        format!("Nouvelle {l}")
    } else if starts_with_vowel(label) {
        format!("Nouvel {l}")
    } else {
        format!("Nouveau {l}")
    }
}

/// « nouvelle série », for commit messages.
pub fn new_label_lower(label: &str, feminine: bool) -> String {
    let n = new_label(label, feminine);
    let mut c = n.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => n,
    }
}

const MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// « 3 septembre 2026 » from a date starting with `AAAA-MM-JJ`; the raw
/// text otherwise.
pub fn human_date(raw: &str) -> String {
    let prefix = raw.get(..10).unwrap_or(raw);
    match chrono::NaiveDate::parse_from_str(prefix, "%Y-%m-%d") {
        Ok(d) => {
            use chrono::Datelike;
            let day = if d.day() == 1 {
                "1er".to_string()
            } else {
                d.day().to_string()
            };
            format!("{day} {} {}", MONTHS[d.month0() as usize], d.year())
        }
        Err(_) => raw.to_string(),
    }
}

/// When something happened, from the reader's point of view: « aujourd'hui
/// à 14 h 32 », « hier à 9 h 05 », « le 12 décembre à 8 h 00 », with the year
/// when it is not the current one. Times are the server's local time.
pub fn human_moment(
    t: chrono::DateTime<chrono::Local>,
    now: chrono::DateTime<chrono::Local>,
) -> String {
    use chrono::{Datelike, Timelike};
    let time = format!("{} h {:02}", t.hour(), t.minute());
    let day = t.date_naive();
    let today = now.date_naive();
    if day == today {
        return format!("aujourd'hui à {time}");
    }
    if today.pred_opt() == Some(day) {
        return format!("hier à {time}");
    }
    let date = human_date(&day.format("%Y-%m-%d").to_string());
    let date = if day.year() == today.year() {
        date.rsplit_once(' ')
            .map(|(d, _)| d.to_string())
            .unwrap_or(date)
    } else {
        date
    };
    format!("le {date} à {time}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn articles_and_adjectives() {
        assert_eq!(definite("Série", is_feminine("Série")), "la série");
        assert_eq!(definite("Œuvre", is_feminine("Œuvre")), "l'œuvre");
        assert_eq!(definite("Carnet", is_feminine("Carnet")), "le carnet");
        assert_eq!(of_definite("Série", is_feminine("Série")), "de la série");
        assert_eq!(of_definite("Carnet", is_feminine("Carnet")), "du carnet");
        assert_eq!(of_definite("Œuvre", is_feminine("Œuvre")), "de l'œuvre");
        assert_eq!(new_label("Série", is_feminine("Série")), "Nouvelle série");
        assert_eq!(new_label("Page", is_feminine("Page")), "Nouvelle page");
        assert_eq!(new_label("Œuvre", is_feminine("Œuvre")), "Nouvelle œuvre");
        assert_eq!(new_label("Carnet", is_feminine("Carnet")), "Nouveau carnet");
        assert_eq!(new_label("Album", is_feminine("Album")), "Nouvel album");
        assert_eq!(
            new_label_lower("Série", is_feminine("Série")),
            "nouvelle série"
        );
        assert_eq!(lower("FAQ"), "FAQ");
    }

    #[test]
    fn moments() {
        use chrono::TimeZone;
        let at = |y, mo, d, h, mi| chrono::Local.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap();
        let now = at(2026, 12, 20, 18, 0);
        assert_eq!(
            human_moment(at(2026, 12, 20, 14, 32), now),
            "aujourd'hui à 14 h 32"
        );
        assert_eq!(human_moment(at(2026, 12, 19, 9, 5), now), "hier à 9 h 05");
        assert_eq!(
            human_moment(at(2026, 12, 1, 8, 0), now),
            "le 1er décembre à 8 h 00"
        );
        assert_eq!(
            human_moment(at(2025, 3, 12, 23, 59), now),
            "le 12 mars 2025 à 23 h 59"
        );
        let new_year = at(2027, 1, 1, 0, 10);
        assert_eq!(
            human_moment(at(2026, 12, 31, 23, 50), new_year),
            "hier à 23 h 50"
        );
    }

    #[test]
    fn declared_gender_wins() {
        // The heuristic gets « article » wrong; the contract can fix it.
        assert_eq!(
            new_label("Article", is_feminine("Article")),
            "Nouvelle article"
        );
        assert_eq!(new_label("Article", false), "Nouvel article");
        assert_eq!(new_label("Livre", false), "Nouveau livre");
        assert_eq!(of_definite("Livre", false), "du livre");
        assert_eq!(new_label("Photo", true), "Nouvelle photo");
    }

    #[test]
    fn dates() {
        assert_eq!(human_date("2026-09-03"), "3 septembre 2026");
        assert_eq!(human_date("2026-08-01T10:00:00+02:00"), "1er août 2026");
        assert_eq!(human_date("bientôt"), "bientôt");
    }
}
