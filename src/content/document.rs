//! A content file split into front matter and body.
//!
//! The raw text is the source of truth: values are parsed from it for
//! reading, and edits (see `edit`) rewrite only the affected lines.

use std::ops::Range;

use serde_yaml_ng::{Mapping, Value};

use super::ContentError;
use super::yaml;
pub use super::yaml::YamlValue;

/// Front matter format, detected from the opening delimiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontMatterFormat {
    /// `---` … `---`: the only editable format in v1.
    Yaml,
    /// `+++` … `+++`.
    Toml,
    /// `{ … }`.
    Json,
    /// No front matter: treated as an empty YAML front matter.
    None,
}

/// A parsed content file.
#[derive(Debug, Clone)]
pub struct Document {
    raw: String,
    format: FrontMatterFormat,
    /// Byte range of the front matter text, delimiters excluded.
    fm: Range<usize>,
    /// Byte offset where the body starts.
    body_start: usize,
    /// Parsed YAML values (empty for TOML/JSON).
    values: Mapping,
}

/// Length of a UTF-8 byte order mark at the start of `s`, if any.
fn bom_len(s: &str) -> usize {
    if s.starts_with('\u{feff}') { 3 } else { 0 }
}

/// Content of a line without its line ending.
fn line_content(line: &str) -> &str {
    line.trim_end_matches('\n').trim_end_matches('\r')
}

impl Document {
    /// Splits and parses a content file. A YAML front matter that cannot be
    /// parsed is an error; TOML and JSON front matters are accepted but only
    /// for reading.
    pub fn parse(raw: impl Into<String>) -> Result<Document, ContentError> {
        let raw = raw.into();
        let start = bom_len(&raw);
        let first_end = raw[start..]
            .find('\n')
            .map(|i| start + i + 1)
            .unwrap_or(raw.len());
        let first = line_content(&raw[start..first_end]);
        let (format, delimiter) = match first {
            "---" => (FrontMatterFormat::Yaml, "---"),
            "+++" => (FrontMatterFormat::Toml, "+++"),
            _ if first.starts_with('{') => {
                return Ok(Document {
                    format: FrontMatterFormat::Json,
                    fm: start..start,
                    body_start: start,
                    values: Mapping::new(),
                    raw,
                });
            }
            _ => {
                return Ok(Document {
                    format: FrontMatterFormat::None,
                    fm: start..start,
                    body_start: start,
                    values: Mapping::new(),
                    raw,
                });
            }
        };

        // Find the closing delimiter line.
        let mut pos = first_end;
        let mut closing = None;
        while pos < raw.len() {
            let end = raw[pos..]
                .find('\n')
                .map(|i| pos + i + 1)
                .unwrap_or(raw.len());
            if line_content(&raw[pos..end]) == delimiter {
                closing = Some((pos, end));
                break;
            }
            pos = end;
        }
        let Some((close_start, close_end)) = closing else {
            return Err(ContentError::Invalid(format!(
                "le front matter n'est pas refermé (ligne « {delimiter} » manquante)"
            )));
        };
        let fm = first_end..close_start;
        let values = match format {
            FrontMatterFormat::Yaml => parse_yaml(&raw[fm.clone()])?,
            _ => Mapping::new(),
        };
        Ok(Document {
            raw,
            format,
            fm,
            body_start: close_end,
            values,
        })
    }

    /// Detected front matter format.
    pub fn format(&self) -> FrontMatterFormat {
        self.format
    }

    /// Whether Esquisse may modify this file (YAML or no front matter).
    pub fn is_editable(&self) -> bool {
        matches!(
            self.format,
            FrontMatterFormat::Yaml | FrontMatterFormat::None
        )
    }

    /// Full text of the file.
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Consumes the document and returns its text.
    pub fn into_string(self) -> String {
        self.raw
    }

    /// Front matter text, delimiters excluded.
    pub fn front_matter(&self) -> &str {
        &self.raw[self.fm.clone()]
    }

    /// Text after the front matter.
    pub fn body(&self) -> &str {
        &self.raw[self.body_start..]
    }

    /// Parsed YAML values.
    pub fn values(&self) -> &Mapping {
        &self.values
    }

    /// Value at a key path (`["fediverse", "tootId"]`).
    pub fn get(&self, path: &[impl AsRef<str>]) -> Option<&Value> {
        let (first, rest) = path.split_first()?;
        let mut current = self.values.get(first.as_ref())?;
        for key in rest {
            current = current.as_mapping()?.get(key.as_ref())?;
        }
        Some(current)
    }

    /// Line ending used by the file (`\r\n` if its first line ends so).
    pub fn line_ending(&self) -> &'static str {
        match self.raw.find('\n') {
            Some(i) if i > 0 && self.raw.as_bytes()[i - 1] == b'\r' => "\r\n",
            _ => "\n",
        }
    }

    /// Parses the TOML front matter (for listing only).
    pub fn toml_values(&self) -> Option<toml::Table> {
        if self.format != FrontMatterFormat::Toml {
            return None;
        }
        self.front_matter().parse::<toml::Table>().ok()
    }

    /// Reading summary: title, date, draft flag and weight, whatever the format.
    pub fn summary(&self) -> Summary {
        match self.format {
            FrontMatterFormat::Toml => {
                let t = self.toml_values().unwrap_or_default();
                Summary {
                    title: t
                        .get("title")
                        .and_then(toml::Value::as_str)
                        .map(str::to_string),
                    date: t.get("date").map(|d| match d {
                        toml::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    }),
                    draft: t
                        .get("draft")
                        .and_then(toml::Value::as_bool)
                        .unwrap_or(false),
                    weight: t.get("weight").and_then(toml::Value::as_integer),
                }
            }
            _ => Summary {
                title: self.get(&["title"]).and_then(scalar_string),
                date: self.get(&["date"]).and_then(scalar_string),
                draft: self
                    .get(&["draft"])
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                weight: self.get(&["weight"]).and_then(Value::as_i64),
            },
        }
    }
}

impl Document {
    /// Sets the value at a key path, rewriting only the lines of that key.
    /// Does nothing if the key already holds this exact value. On error
    /// (non-editable format, unsupported structure, result that would not
    /// parse) the document is left unchanged.
    pub fn set(&mut self, path: &[impl AsRef<str>], value: &YamlValue) -> Result<(), ContentError> {
        self.ensure_editable()?;
        if self.get(path) == Some(&value.to_value()) {
            return Ok(());
        }
        let keys: Vec<&str> = path.iter().map(AsRef::as_ref).collect();
        let new_fm = yaml::set(self.front_matter(), &keys, value, self.line_ending())?;
        self.replace_front_matter(&new_fm)?;
        // Defence in depth: the value must read back exactly as written.
        if self.get(path) != Some(&value.to_value()) {
            return Err(ContentError::Invalid(format!(
                "la valeur de « {} » ne se relit pas à l'identique",
                keys.join(".")
            )));
        }
        Ok(())
    }

    /// Removes a key path (no-op if absent).
    pub fn remove(&mut self, path: &[impl AsRef<str>]) -> Result<(), ContentError> {
        self.ensure_editable()?;
        if self.get(path).is_none() {
            return Ok(());
        }
        let keys: Vec<&str> = path.iter().map(AsRef::as_ref).collect();
        let new_fm = yaml::remove(self.front_matter(), &keys)?;
        self.replace_front_matter(&new_fm)
    }

    /// Replaces the text after the front matter.
    pub fn set_body(&mut self, body: &str) -> Result<(), ContentError> {
        self.ensure_editable()?;
        if self.body() == body {
            return Ok(());
        }
        let mut raw = String::with_capacity(self.body_start + body.len());
        raw.push_str(&self.raw[..self.body_start]);
        raw.push_str(body);
        *self = Document::parse(raw)?;
        Ok(())
    }

    fn ensure_editable(&self) -> Result<(), ContentError> {
        if self.is_editable() {
            Ok(())
        } else {
            Err(ContentError::Invalid(
                "ce fichier n'a pas un en-tête YAML : Esquisse ne le modifie pas".to_string(),
            ))
        }
    }

    /// Rebuilds the file with a new front matter text and re-parses it.
    fn replace_front_matter(&mut self, fm: &str) -> Result<(), ContentError> {
        let eol = self.line_ending();
        let raw = match self.format {
            FrontMatterFormat::None => {
                if fm.is_empty() {
                    return Ok(());
                }
                // Create the front matter, after a possible byte order mark.
                let start = self.fm.start;
                format!(
                    "{}---{eol}{fm}---{eol}{}",
                    &self.raw[..start],
                    &self.raw[start..]
                )
            }
            _ => format!(
                "{}{fm}{}",
                &self.raw[..self.fm.start],
                &self.raw[self.fm.end..]
            ),
        };
        let parsed = Document::parse(raw)?;
        *self = parsed;
        Ok(())
    }
}

/// Key facts about an entry, for lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub title: Option<String>,
    pub date: Option<String>,
    pub draft: bool,
    pub weight: Option<i64>,
}

/// String form of a scalar value (strings, numbers, booleans).
pub fn scalar_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Parses front matter text into a mapping (empty text = empty mapping).
pub(crate) fn parse_yaml(text: &str) -> Result<Mapping, ContentError> {
    if text.trim().is_empty() {
        return Ok(Mapping::new());
    }
    match serde_yaml_ng::from_str::<Value>(text) {
        Ok(Value::Mapping(m)) => Ok(m),
        Ok(Value::Null) => Ok(Mapping::new()),
        Ok(_) => Err(ContentError::Invalid(
            "le front matter n'est pas une liste de clés et de valeurs".to_string(),
        )),
        Err(e) => Err(ContentError::Invalid(match e.location() {
            // The location of a duplicate key is the start of the mapping:
            // not worth showing.
            _ if e.to_string().starts_with("duplicate entry") => {
                format!("l'en-tête YAML contient deux fois la même clé (détail technique : {e})")
            }
            // +1: the opening `---` line comes before the front matter text.
            Some(loc) => format!(
                "l'en-tête YAML est invalide à la ligne {} du fichier (détail technique : {e})",
                loc.line() + 1
            ),
            None => format!("l'en-tête YAML est invalide (détail technique : {e})"),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_yaml() {
        let doc = Document::parse("---\ntitle: \"A\"\n---\nCorps\n").unwrap();
        assert_eq!(doc.format(), FrontMatterFormat::Yaml);
        assert_eq!(doc.front_matter(), "title: \"A\"\n");
        assert_eq!(doc.body(), "Corps\n");
        assert_eq!(doc.summary().title.as_deref(), Some("A"));
    }

    #[test]
    fn crlf_and_bom() {
        let doc = Document::parse("\u{feff}---\r\ntitle: A\r\n---\r\nCorps").unwrap();
        assert_eq!(doc.front_matter(), "title: A\r\n");
        assert_eq!(doc.body(), "Corps");
        assert_eq!(doc.line_ending(), "\r\n");
    }

    #[test]
    fn closing_delimiter_at_end_of_file() {
        let doc = Document::parse("---\ntitle: A\n---").unwrap();
        assert_eq!(doc.body(), "");
    }

    #[test]
    fn no_front_matter() {
        let doc = Document::parse("Juste du texte\n").unwrap();
        assert_eq!(doc.format(), FrontMatterFormat::None);
        assert!(doc.is_editable());
        assert_eq!(doc.body(), "Juste du texte\n");
        assert!(doc.values().is_empty());
    }

    #[test]
    fn toml_is_read_only() {
        let doc = Document::parse("+++\ntitle = \"T\"\ndate = 2024-12-31\n+++\nx\n").unwrap();
        assert!(!doc.is_editable());
        let s = doc.summary();
        assert_eq!(s.title.as_deref(), Some("T"));
        assert_eq!(s.date.as_deref(), Some("2024-12-31"));
    }

    #[test]
    fn unterminated_and_invalid_yaml() {
        assert!(Document::parse("---\ntitle: A\n").is_err());
        let err = Document::parse("---\ntitle: a\nb: c: d\n---\n").unwrap_err();
        assert!(err.to_string().contains("à la ligne 3 du fichier"), "{err}");
        assert!(Document::parse("---\n- a\n---\n").is_err());
        let dup = Document::parse("---\ntitle: a\ntitle: b\n---\n").unwrap_err();
        assert!(dup.to_string().contains("deux fois la même clé"), "{dup}");
    }

    #[test]
    fn nested_get() {
        let doc = Document::parse("---\nfediverse:\n  tootId: \"42\"\n---\n").unwrap();
        assert_eq!(
            doc.get(&["fediverse", "tootId"]).and_then(Value::as_str),
            Some("42")
        );
        assert!(doc.get(&["fediverse", "absent"]).is_none());
    }
}
