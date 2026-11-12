//! Form model of an entry: values shown for each contract field, server-side
//! validation, and the list of changes to apply to the document.
//!
//! Only fields whose value really changed are written: a field submitted
//! with the value it already had (after normalisation on both sides) is left
//! untouched, so that saving without change keeps the file byte for byte.

use std::collections::HashMap;

use serde_yaml_ng::Value;

use super::ContentError;
use super::document::{Document, YamlValue, scalar_string};
use crate::contract::{Field, FieldKind};

/// Prefix of field names in submitted forms (`f.title`, `f.fediverse.tootId`).
pub const FIELD_PREFIX: &str = "f.";
/// Name of the body textarea.
pub const BODY_NAME: &str = "body";

/// The form of one document.
#[derive(Debug, Clone)]
pub struct EntryForm {
    fields: Vec<Field>,
    has_body: bool,
    /// Current values, as shown in the form.
    current: FormValues,
    /// Fields whose current value cannot be edited with their kind, with
    /// the reason. They are shown read-only and never written.
    unsupported: HashMap<String, String>,
}

/// Form values as strings (`"on"` / `""` for checkboxes, one item per line
/// for lists).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormValues {
    pub fields: HashMap<String, String>,
    pub body: String,
}

impl FormValues {
    pub fn get(&self, id: &str) -> &str {
        self.fields.get(id).map(String::as_str).unwrap_or("")
    }
}

/// A change to apply: `None` removes the key.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: Vec<String>,
    pub value: Option<YamlValue>,
}

/// Validated changes of a submission.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changes {
    pub fields: Vec<Change>,
    pub body: Option<String>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.body.is_none()
    }
}

/// Validation errors, by field id.
pub type FieldErrors = HashMap<String, String>;

/// `AAAA-MM-JJ` prefix of a date value, if valid.
fn date_prefix(s: &str) -> Option<&str> {
    let p = s.get(..10)?;
    chrono::NaiveDate::parse_from_str(p, "%Y-%m-%d").ok()?;
    let rest = &s[10..];
    (rest.is_empty() || rest.starts_with(['T', 't', ' '])).then_some(p)
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// Normalised form of a submitted or current value, per kind; two values
/// with the same normal form are considered equal.
fn normalize(kind: FieldKind, raw: &str) -> String {
    match kind {
        FieldKind::Text | FieldKind::Choice | FieldKind::Date | FieldKind::Number => {
            raw.replace(['\r', '\n'], " ").trim().to_string()
        }
        FieldKind::Textarea => normalize_newlines(raw).trim().to_string(),
        FieldKind::Bool => {
            if raw.is_empty() || raw == "false" {
                String::new()
            } else {
                "on".to_string()
            }
        }
        FieldKind::List => list_items(raw).join("\n"),
    }
}

fn list_items(raw: &str) -> Vec<String> {
    normalize_newlines(raw)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Display value of a front matter value for a field kind, or why it cannot
/// be edited with that kind.
fn display(kind: FieldKind, value: Option<&Value>) -> Result<String, String> {
    let Some(value) = value else {
        return Ok(String::new());
    };
    if value.is_null() {
        return Ok(String::new());
    }
    let complex =
        || "Valeur trop complexe pour ce formulaire : elle est conservée telle quelle.".to_string();
    match kind {
        FieldKind::Text | FieldKind::Textarea | FieldKind::Choice => {
            scalar_string(value).ok_or_else(complex)
        }
        FieldKind::Date => match value {
            Value::String(s) => date_prefix(s).map(str::to_string).ok_or_else(|| {
                format!("Date « {s} » dans un format non pris en charge : elle est conservée telle quelle.")
            }),
            _ => Err(complex()),
        },
        FieldKind::Number => match value {
            Value::Number(n) if n.is_i64() => Ok(n.to_string()),
            _ => Err("Ce n'est pas un nombre entier : la valeur est conservée telle quelle.".to_string()),
        },
        FieldKind::Bool => match value {
            Value::Bool(true) => Ok("on".to_string()),
            Value::Bool(false) => Ok(String::new()),
            _ => Err(complex()),
        },
        FieldKind::List => match value {
            Value::Sequence(items) => items
                .iter()
                .map(|i| scalar_string(i).ok_or_else(complex))
                .collect::<Result<Vec<_>, _>>()
                .map(|v| v.join("\n")),
            _ => Err(complex()),
        },
    }
}

impl EntryForm {
    /// Builds the form of a document from the contract fields.
    pub fn new(fields: &[Field], has_body: bool, doc: &Document) -> EntryForm {
        let mut current = FormValues::default();
        let mut unsupported = HashMap::new();
        for f in fields {
            match display(f.kind, doc.get(&f.path)) {
                Ok(v) => {
                    current.fields.insert(f.id.clone(), v);
                }
                Err(reason) => {
                    let shown = doc
                        .get(&f.path)
                        .map(|v| serde_yaml_ng::to_string(v).unwrap_or_default())
                        .unwrap_or_default();
                    current
                        .fields
                        .insert(f.id.clone(), shown.trim_end().to_string());
                    unsupported.insert(f.id.clone(), reason);
                }
            }
        }
        if has_body {
            current.body = doc.body().to_string();
        }
        EntryForm {
            fields: fields.to_vec(),
            has_body,
            current,
            unsupported,
        }
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    pub fn has_body(&self) -> bool {
        self.has_body
    }

    /// Current values of the document.
    pub fn current(&self) -> &FormValues {
        &self.current
    }

    /// Why a field is read-only, if it is.
    pub fn unsupported(&self, id: &str) -> Option<&str> {
        self.unsupported.get(id).map(String::as_str)
    }

    /// Reads a submission (`f.<id>` fields and `body`). Absent checkboxes
    /// mean `false`; read-only fields keep their current value.
    pub fn submitted(&self, pairs: &[(String, String)]) -> FormValues {
        let lookup = |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        let mut values = FormValues::default();
        for f in &self.fields {
            let v = if self.unsupported.contains_key(&f.id) {
                self.current.get(&f.id).to_string()
            } else {
                lookup(&format!("{FIELD_PREFIX}{}", f.id)).unwrap_or_default()
            };
            values.fields.insert(f.id.clone(), v);
        }
        values.body = if self.has_body {
            lookup(BODY_NAME).unwrap_or_else(|| self.current.body.clone())
        } else {
            String::new()
        };
        values
    }

    /// Validates a submission and returns the changes it makes.
    pub fn validate(&self, values: &FormValues, line_ending: &str) -> Result<Changes, FieldErrors> {
        let mut errors = FieldErrors::new();
        let mut changes = Changes::default();
        for f in &self.fields {
            if self.unsupported.contains_key(&f.id) {
                continue;
            }
            let new = normalize(f.kind, values.get(&f.id));
            let old = normalize(f.kind, self.current.get(&f.id));
            match check(f, &new, &old) {
                Err(e) => {
                    errors.insert(f.id.clone(), e);
                }
                Ok(value) => {
                    if new != old {
                        changes.fields.push(Change {
                            path: f.path.clone(),
                            value,
                        });
                    }
                }
            }
        }
        if self.has_body {
            let new = normalize_newlines(&values.body);
            if new != normalize_newlines(&self.current.body) {
                changes.body = Some(if line_ending == "\n" {
                    new
                } else {
                    new.replace('\n', line_ending)
                });
            }
        }
        if errors.is_empty() {
            Ok(changes)
        } else {
            Err(errors)
        }
    }
}

/// Checks one normalised value; returns what to write (`None` = remove).
fn check(f: &Field, new: &str, old: &str) -> Result<Option<YamlValue>, String> {
    if new.is_empty() {
        if f.required && f.kind != FieldKind::Bool {
            return Err("Ce champ est obligatoire.".to_string());
        }
        return Ok(match f.kind {
            // An unchecked box is `false` (written only if the key existed).
            FieldKind::Bool => Some(YamlValue::Bool(false)),
            _ => None,
        });
    }
    match f.kind {
        FieldKind::Text => Ok(Some(YamlValue::Str(new.to_string()))),
        FieldKind::Textarea => Ok(Some(YamlValue::Text(new.to_string()))),
        FieldKind::Date => {
            if new.len() == 10 && chrono::NaiveDate::parse_from_str(new, "%Y-%m-%d").is_ok() {
                Ok(Some(YamlValue::Date(new.to_string())))
            } else {
                Err("Date invalide (format attendu : AAAA-MM-JJ).".to_string())
            }
        }
        FieldKind::Number => new
            .parse::<i64>()
            .map(|n| Some(YamlValue::Int(n)))
            .map_err(|_| "Nombre entier attendu (sans virgule ni espace).".to_string()),
        FieldKind::Bool => Ok(Some(YamlValue::Bool(true))),
        FieldKind::Choice => {
            if f.options.iter().any(|o| o.value == new) || new == old {
                Ok(Some(YamlValue::Str(new.to_string())))
            } else {
                Err("Ce choix n'existe pas.".to_string())
            }
        }
        FieldKind::List => Ok(Some(YamlValue::List(list_items(new)))),
    }
}

/// Applies changes to a document.
pub fn apply(doc: &mut Document, changes: &Changes) -> Result<(), ContentError> {
    for c in &changes.fields {
        match &c.value {
            Some(v) => doc.set(&c.path, v)?,
            None => doc.remove(&c.path)?,
        }
    }
    if let Some(body) = &changes.body {
        doc.set_body(body)?;
    }
    Ok(())
}

/// Hex SHA-256 of a file's content, used to detect changes made elsewhere
/// between opening a form and saving it.
pub fn fingerprint(raw: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(raw.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::ChoiceOption;

    fn field(id: &str, kind: FieldKind, required: bool) -> Field {
        Field {
            id: id.to_string(),
            path: id.split('.').map(str::to_string).collect(),
            label: id.to_string(),
            kind,
            required,
            hint: None,
            default: None,
            options: if kind == FieldKind::Choice {
                vec![
                    ChoiceOption {
                        value: "page".into(),
                        label: "Page".into(),
                    },
                    ChoiceOption {
                        value: "gallery".into(),
                        label: "Galerie".into(),
                    },
                ]
            } else {
                Vec::new()
            },
            empty_label: None,
        }
    }

    fn fields() -> Vec<Field> {
        vec![
            field("title", FieldKind::Text, true),
            field("date", FieldKind::Date, false),
            field("description", FieldKind::Textarea, false),
            field("weight", FieldKind::Number, false),
            field("vendue", FieldKind::Bool, false),
            field("layout", FieldKind::Choice, false),
            field("tags", FieldKind::List, false),
            field("fediverse.tootId", FieldKind::Text, false),
        ]
    }

    const DOC: &str = "---\ntitle: \"Titre \"\ndate: 2026-09-03T10:00:00+02:00\nweight: 15\nlayout: page\ntags: [\"a\", \"b\"]\nmenus:\n  main:\n    weight: 3\n---\nCorps\n";

    fn pairs(form: &EntryForm) -> Vec<(String, String)> {
        // What a browser sends back for an untouched form.
        let mut out: Vec<(String, String)> = form
            .fields()
            .iter()
            .filter(|f| !form.current().get(&f.id).is_empty() || f.kind != FieldKind::Bool)
            .map(|f| (format!("f.{}", f.id), form.current().get(&f.id).to_string()))
            .collect();
        out.push(("body".into(), form.current().body.replace('\n', "\r\n")));
        out
    }

    #[test]
    fn untouched_form_has_no_changes() {
        let doc = Document::parse(DOC).unwrap();
        let form = EntryForm::new(&fields(), true, &doc);
        assert_eq!(form.current().get("date"), "2026-09-03");
        assert_eq!(form.current().get("tags"), "a\nb");
        let values = form.submitted(&pairs(&form));
        let changes = form.validate(&values, "\n").unwrap();
        assert!(changes.is_empty(), "{changes:?}");
    }

    #[test]
    fn only_changed_fields_are_written() {
        let mut doc = Document::parse(DOC).unwrap();
        let form = EntryForm::new(&fields(), true, &doc);
        let mut p = pairs(&form);
        for (k, v) in p.iter_mut() {
            if k == "f.weight" {
                *v = "20".into();
            }
            if k == "f.tags" {
                *v = "a\r\n\r\n c \r\n".into();
            }
        }
        p.push(("f.vendue".into(), "on".into()));
        let changes = form.validate(&form.submitted(&p), "\n").unwrap();
        assert_eq!(changes.fields.len(), 3, "{changes:?}");
        assert!(changes.body.is_none());
        apply(&mut doc, &changes).unwrap();
        assert!(doc.as_str().contains("weight: 20\n"));
        assert!(doc.as_str().contains("tags: [\"a\", \"c\"]\n"));
        assert!(doc.as_str().contains("vendue: true\n"));
        // Untouched: the date keeps its time, the title its trailing space.
        assert!(doc.as_str().contains("date: 2026-09-03T10:00:00+02:00\n"));
        assert!(doc.as_str().contains("title: \"Titre \"\n"));
    }

    #[test]
    fn validation_errors() {
        let doc = Document::parse(DOC).unwrap();
        let form = EntryForm::new(&fields(), true, &doc);
        let p = vec![
            ("f.title".to_string(), "  ".to_string()),
            ("f.date".to_string(), "2026-02-30".to_string()),
            ("f.weight".to_string(), "1,5".to_string()),
            ("f.layout".to_string(), "inconnu".to_string()),
        ];
        let errors = form.validate(&form.submitted(&p), "\n").unwrap_err();
        assert_eq!(errors["title"], "Ce champ est obligatoire.");
        assert!(errors["date"].starts_with("Date invalide"));
        assert!(errors["weight"].starts_with("Nombre entier"));
        assert_eq!(errors["layout"], "Ce choix n'existe pas.");
        assert_eq!(errors.len(), 4);
    }

    #[test]
    fn emptied_optional_fields_are_removed() {
        let mut doc = Document::parse(DOC).unwrap();
        let form = EntryForm::new(&fields(), true, &doc);
        let mut p = pairs(&form);
        p.retain(|(k, _)| k != "f.weight" && k != "f.tags");
        let changes = form.validate(&form.submitted(&p), "\n").unwrap();
        apply(&mut doc, &changes).unwrap();
        assert!(!doc.as_str().contains("\nweight:"));
        assert!(!doc.as_str().contains("tags"));
        assert!(doc.as_str().contains("menus:\n  main:\n    weight: 3\n"));
    }

    #[test]
    fn complex_values_are_read_only() {
        let doc = Document::parse("---\ntitle: x\ntags: {a: 1}\nweight: 1.5\ndate: bientôt\n---\n")
            .unwrap();
        let form = EntryForm::new(&fields(), false, &doc);
        assert!(form.unsupported("tags").is_some());
        assert!(form.unsupported("weight").is_some());
        assert!(form.unsupported("date").is_some());
        // Whatever is submitted for them, nothing changes.
        let p = vec![
            ("f.title".to_string(), "x".to_string()),
            ("f.tags".to_string(), "z".to_string()),
            ("f.weight".to_string(), "".to_string()),
        ];
        let changes = form.validate(&form.submitted(&p), "\n").unwrap();
        assert!(changes.is_empty(), "{changes:?}");
    }

    #[test]
    fn body_line_endings_follow_the_file() {
        let doc = Document::parse("---\r\ntitle: x\r\n---\r\nA\r\nB\r\n").unwrap();
        let form = EntryForm::new(&[field("title", FieldKind::Text, true)], true, &doc);
        let p = vec![
            ("f.title".to_string(), "x".to_string()),
            ("body".to_string(), "A\r\nB\r\n".to_string()),
        ];
        assert!(
            form.validate(&form.submitted(&p), "\r\n")
                .unwrap()
                .is_empty()
        );
        let p = vec![
            ("f.title".to_string(), "x".to_string()),
            ("body".to_string(), "A\nC\n".to_string()),
        ];
        let changes = form.validate(&form.submitted(&p), "\r\n").unwrap();
        assert_eq!(changes.body.as_deref(), Some("A\r\nC\r\n"));
    }
}
