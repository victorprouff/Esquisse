//! Targeted edits of YAML front matter text.
//!
//! The front matter is never re-serialised: only the lines of the key being
//! changed are replaced, so that unknown keys, comments, quoting style and
//! key order stay exactly as written by hand.
//!
//! Model: a key "block" is the key line plus the following lines that are
//! more indented (or, for a sequence written at the key's own indentation,
//! the `- ` items). Blank lines inside a block belong to it; trailing blank
//! lines and comments at the key's indentation or less do not.

use super::ContentError;

/// A value to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YamlValue {
    /// Single-line string.
    Str(String),
    /// String that may span several lines (written as a literal block).
    Text(String),
    /// `AAAA-MM-JJ`, written unquoted.
    Date(String),
    Int(i64),
    Bool(bool),
    /// List of strings, written in flow style (`["a", "b"]`).
    List(Vec<String>),
    /// List of tables, written in block style (the `photos` field):
    /// each record is an ordered list of (key, value).
    Records(Vec<Vec<(String, serde_yaml_ng::Value)>>),
}

impl YamlValue {
    /// The value as the YAML parser will read it back.
    pub fn to_value(&self) -> serde_yaml_ng::Value {
        use serde_yaml_ng::Value;
        match self {
            YamlValue::Str(s) | YamlValue::Text(s) | YamlValue::Date(s) => Value::String(s.clone()),
            YamlValue::Int(i) => Value::Number((*i).into()),
            YamlValue::Bool(b) => Value::Bool(*b),
            YamlValue::List(items) => {
                Value::Sequence(items.iter().cloned().map(Value::String).collect())
            }
            YamlValue::Records(records) => Value::Sequence(
                records
                    .iter()
                    .map(|r| {
                        Value::Mapping(
                            r.iter()
                                .map(|(k, v)| (Value::String(k.clone()), v.clone()))
                                .collect(),
                        )
                    })
                    .collect(),
            ),
        }
    }
}

/// Inline (flow) rendering of any value, for keys of a record that Esquisse
/// does not manage (e.g. `alt` added by hand to a photo). JSON-like flow
/// syntax is valid YAML.
fn render_flow(v: &serde_yaml_ng::Value) -> Result<String, ContentError> {
    use serde_yaml_ng::Value;
    Ok(match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quote(s),
        Value::Sequence(items) => {
            let inner: Result<Vec<String>, _> = items.iter().map(render_flow).collect();
            format!("[{}]", inner?.join(", "))
        }
        Value::Mapping(m) => {
            let mut parts = Vec::new();
            for (k, v) in m {
                parts.push(format!("{}: {}", render_flow(k)?, render_flow(v)?));
            }
            format!("{{{}}}", parts.join(", "))
        }
        Value::Tagged(_) => {
            return Err(unsupported(
                "une valeur étiquetée (!tag) ne peut pas être réécrite".to_string(),
            ));
        }
    })
}

/// Scalar inside a record: plain when unambiguous (`src: DSCF1262.jpeg`),
/// otherwise quoted or flow.
fn render_record_value(v: &serde_yaml_ng::Value) -> Result<String, ContentError> {
    match v {
        serde_yaml_ng::Value::String(s) if plain_safe(s) => Ok(s.clone()),
        other => render_flow(other),
    }
}

fn unsupported(msg: String) -> ContentError {
    ContentError::Invalid(msg)
}

/// Content of a line without its line ending.
fn content(line: &str) -> &str {
    line.trim_end_matches('\n').trim_end_matches('\r')
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn is_blank(line: &str) -> bool {
    content(line).trim().is_empty()
}

fn is_comment(line: &str) -> bool {
    content(line).trim_start().starts_with('#')
}

/// Parses the key of a mapping line at exactly `indent`. Returns the key and
/// the byte offset of what follows the colon.
fn key_at(line: &str, indent: usize) -> Option<(String, usize)> {
    if indent_of(line) != indent {
        return None;
    }
    let rest = &content(line)[indent..];
    if rest.starts_with([
        '#', '-', '?', '&', '*', '!', '|', '>', '{', '[', '%', '@', '`',
    ]) {
        return None;
    }
    let (key, after) = if let Some(q) = rest.strip_prefix('"') {
        let end = q.find('"')?;
        (q[..end].to_string(), 1 + end + 1)
    } else if let Some(q) = rest.strip_prefix('\'') {
        let end = q.find('\'')?;
        (q[..end].to_string(), 1 + end + 1)
    } else {
        // Plain key: up to the first `:` followed by a space or end of line.
        let bytes = rest.as_bytes();
        let mut i = 0;
        loop {
            let j = rest[i..].find(':')? + i;
            let next = bytes.get(j + 1);
            if matches!(next, None | Some(b' ') | Some(b'\t')) {
                break (rest[..j].trim_end().to_string(), j);
            }
            i = j + 1;
        }
    };
    let tail = &rest[after..];
    let tail = tail.strip_prefix(':').or_else(|| {
        // Quoted key followed by spaces then colon.
        tail.trim_start().strip_prefix(':')
    })?;
    let value_offset = indent + (rest.len() - tail.len());
    if !(tail.is_empty() || tail.starts_with([' ', '\t'])) {
        return None;
    }
    Some((key, value_offset))
}

/// End (exclusive) of the block starting at `start` whose key is at `indent`.
fn block_end(lines: &[&str], start: usize, indent: usize, limit: usize) -> usize {
    let mut last = start;
    let mut i = start + 1;
    while i < limit {
        let line = lines[i];
        if is_blank(line) {
            i += 1;
            continue;
        }
        let ind = indent_of(line);
        let rest = content(line)[ind.min(content(line).len())..].to_string();
        let seq_item = ind == indent && (rest == "-" || rest.starts_with("- "));
        if ind > indent || seq_item {
            last = i;
            i += 1;
        } else {
            break;
        }
    }
    last + 1
}

/// Finds the block of `key` among lines `range` at `indent`.
fn find_key(
    lines: &[&str],
    range: std::ops::Range<usize>,
    indent: usize,
    key: &str,
) -> Option<(usize, usize)> {
    let mut i = range.start;
    while i < range.end {
        if let Some((k, _)) = key_at(lines[i], indent) {
            let end = block_end(lines, i, indent, range.end);
            if k == key {
                return Some((i, end));
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}

/// Indentation of the children of the block `[start, end)`, if it has any
/// non-comment content line.
fn child_indent(lines: &[&str], start: usize, end: usize) -> Option<usize> {
    lines[start + 1..end]
        .iter()
        .find(|l| !is_blank(l) && !is_comment(l))
        .map(|l| indent_of(l))
}

/// Splits the text after a key's colon into value and trailing comment
/// (comment returned with its leading whitespace). `None` comment when
/// there is none or the value cannot be delimited with confidence.
fn split_comment(after_colon: &str) -> (&str, Option<&str>) {
    let trimmed = after_colon.trim_start();
    let lead = after_colon.len() - trimmed.len();
    let value_end = if let Some(q) = trimmed.strip_prefix('"') {
        let mut escaped = false;
        let mut end = None;
        for (i, c) in q.char_indices() {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                end = Some(1 + i + 1);
                break;
            }
        }
        end
    } else if let Some(q) = trimmed.strip_prefix('\'') {
        let b = q.as_bytes();
        let mut i = 0;
        let mut end = None;
        while i < b.len() {
            if b[i] == b'\'' {
                if b.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                end = Some(1 + i + 1);
                break;
            }
            i += 1;
        }
        end
    } else if trimmed.starts_with('#') {
        Some(0)
    } else {
        // Plain scalar: a comment starts at ` #` or `\t#`.
        let b = trimmed.as_bytes();
        (1..b.len())
            .find(|&i| b[i] == b'#' && (b[i - 1] == b' ' || b[i - 1] == b'\t'))
            .map(|i| trimmed[..i].trim_end().len())
            .or(Some(trimmed.len()))
    };
    let Some(end) = value_end else {
        return (after_colon, None);
    };
    let value = &after_colon[..lead + end];
    let rest = &after_colon[lead + end..];
    if rest.trim().is_empty() {
        (value, None)
    } else if rest.trim_start().starts_with('#') {
        (value, Some(rest))
    } else {
        (after_colon, None)
    }
}

/// Whether a string can be written as a plain (unquoted) scalar safely.
fn plain_safe(s: &str) -> bool {
    let Some(first) = s.chars().next() else {
        return false;
    };
    if !first.is_alphabetic() || s.ends_with(' ') {
        return false;
    }
    if !s
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '/'))
    {
        return false;
    }
    let lower = s.to_lowercase();
    !matches!(
        lower.as_str(),
        "true" | "false" | "yes" | "no" | "on" | "off" | "y" | "n" | "null" | "nan" | "inf"
    )
}

/// Whether text can be written as a literal block (`|`) and read back
/// identically: not whitespace only, and no character that YAML treats as
/// a line break or forbids unescaped.
fn literal_safe(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.chars().any(|c| {
            matches!(c, '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{feff}')
                || (c.is_control() && c != '\n' && c != '\t')
        })
}

/// Double-quoted YAML string with escapes.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{85}' => out.push_str("\\N"),
            '\u{2028}' => out.push_str("\\L"),
            '\u{2029}' => out.push_str("\\P"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn render_key(key: &str) -> String {
    let simple = !key.is_empty()
        && !key.starts_with('-')
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && key.parse::<f64>().is_err()
        && !matches!(
            key.to_lowercase().as_str(),
            "true" | "false" | "yes" | "no" | "on" | "off" | "y" | "n" | "null"
        );
    if simple { key.to_string() } else { quote(key) }
}

/// Style of an existing scalar value, used to keep plain values plain.
fn was_plain(value: &str) -> bool {
    let v = value.trim();
    !v.is_empty() && !v.starts_with(['"', '\'', '[', '{', '|', '>', '&', '*', '!'])
}

/// Renders the lines of `key: value` at `indent`.
fn render(key: &str, value: &YamlValue, indent: usize, eol: &str, keep_plain: bool) -> Vec<String> {
    let pad = " ".repeat(indent);
    let k = render_key(key);
    let scalar = |s: &str| {
        if keep_plain && plain_safe(s) {
            s.to_string()
        } else {
            quote(s)
        }
    };
    match value {
        YamlValue::Str(s) => vec![format!("{pad}{k}: {}{eol}", scalar(s))],
        // Text that has no faithful literal-block form is quoted instead.
        YamlValue::Text(s) if s.contains('\n') && literal_safe(s) => {
            let body: Vec<&str> = s.split('\n').collect();
            let trailing_newlines = s.len() - s.trim_end_matches('\n').len();
            let chomp = match trailing_newlines {
                0 => "-",
                1 => "",
                _ => "+",
            };
            // An explicit indentation indicator is needed as soon as a line
            // starts with whitespace: the parser would otherwise guess the
            // indentation from it (or choke on a tab).
            let indicator = if body.iter().any(|l| l.starts_with([' ', '\t'])) {
                "2"
            } else {
                ""
            };
            let mut lines = vec![format!("{pad}{k}: |{indicator}{chomp}{eol}")];
            let content_lines = if trailing_newlines > 0 {
                &body[..body.len() - 1]
            } else {
                &body[..]
            };
            for l in content_lines {
                if l.is_empty() {
                    lines.push(eol.to_string());
                } else {
                    lines.push(format!("{pad}  {l}{eol}"));
                }
            }
            lines
        }
        YamlValue::Text(s) => vec![format!("{pad}{k}: {}{eol}", scalar(s))],
        YamlValue::Date(d) => vec![format!("{pad}{k}: {d}{eol}")],
        YamlValue::Int(i) => vec![format!("{pad}{k}: {i}{eol}")],
        YamlValue::Bool(b) => vec![format!("{pad}{k}: {b}{eol}")],
        YamlValue::List(items) => {
            let inner: Vec<String> = items.iter().map(|s| quote(s)).collect();
            vec![format!("{pad}{k}: [{}]{eol}", inner.join(", "))]
        }
        YamlValue::Records(records) => {
            let mut lines = vec![format!("{pad}{k}:{eol}")];
            for record in records {
                for (i, (key, value)) in record.iter().enumerate() {
                    let lead = if i == 0 { "- " } else { "  " };
                    // Invariant checked by `set` beforehand (see `check_records`).
                    let v = render_record_value(value).unwrap_or_else(|_| "null".to_string());
                    lines.push(format!("{pad}  {lead}{}: {v}{eol}", render_key(key)));
                }
                if record.is_empty() {
                    lines.push(format!("{pad}  - {{}}{eol}"));
                }
            }
            lines
        }
    }
}

/// Fails early if a record holds a value that cannot be written.
fn check_records(value: &YamlValue) -> Result<(), ContentError> {
    if let YamlValue::Records(records) = value {
        for r in records {
            for (_, v) in r {
                render_record_value(v)?;
            }
        }
    }
    Ok(())
}

/// Renders a chain of parents ending with `key: value`.
fn render_chain(path: &[&str], value: &YamlValue, indent: usize, eol: &str) -> Vec<String> {
    match path {
        [last] => render(last, value, indent, eol, false),
        [first, rest @ ..] => {
            let mut lines = vec![format!("{}{}:{eol}", " ".repeat(indent), render_key(first))];
            lines.extend(render_chain(rest, value, indent + 2, eol));
            lines
        }
        [] => Vec::new(),
    }
}

/// Sets `path` to `value` in front matter text.
pub fn set(fm: &str, path: &[&str], value: &YamlValue, eol: &str) -> Result<String, ContentError> {
    check_records(value)?;
    let mut lines: Vec<&str> = fm.split_inclusive('\n').collect();
    let mut owned: Vec<String> = Vec::new();
    let (start, end, new_lines) = locate_for_set(&lines, 0..lines.len(), 0, path, value, eol)?;
    owned.extend(new_lines);
    let tail: Vec<&str> = lines.split_off(end);
    lines.truncate(start);
    let mut out = String::with_capacity(fm.len() + 64);
    for l in &lines {
        out.push_str(l);
    }
    // Front matter text always ends with a line ending; be safe anyway.
    if !out.is_empty() && !out.ends_with('\n') && !owned.is_empty() {
        out.push_str(eol);
    }
    for l in &owned {
        out.push_str(l);
    }
    for l in tail {
        out.push_str(l);
    }
    Ok(out)
}

/// Returns the range of lines to replace and the replacement.
fn locate_for_set(
    lines: &[&str],
    range: std::ops::Range<usize>,
    indent: usize,
    path: &[&str],
    value: &YamlValue,
    eol: &str,
) -> Result<(usize, usize, Vec<String>), ContentError> {
    let Some((first, rest)) = path.split_first() else {
        return Err(unsupported("chemin de clé vide".to_string()));
    };
    match find_key(lines, range.clone(), indent, first) {
        None => {
            // Append at the end of the range.
            let at = range.end;
            Ok((at, at, render_chain(path, value, indent, eol)))
        }
        Some((start, end)) if rest.is_empty() => {
            let line = lines[start];
            let (_, offset) = key_at(line, indent).unwrap_or((String::new(), content(line).len()));
            let after = &content(line)[offset..];
            let (value_text, comment) = split_comment(after);
            let single_line = end == start + 1;
            let keep_plain = single_line && was_plain(value_text);
            let mut new = render(first, value, indent, eol, keep_plain);
            if single_line && new.len() == 1 {
                if let Some(comment) = comment {
                    let l = new[0]
                        .trim_end_matches('\n')
                        .trim_end_matches('\r')
                        .to_string();
                    new[0] = format!("{l}{comment}{eol}");
                }
            }
            Ok((start, end, new))
        }
        Some((start, end)) => {
            let line = lines[start];
            let (_, offset) = key_at(line, indent).unwrap_or((String::new(), content(line).len()));
            let (value_text, _) = split_comment(&content(line)[offset..]);
            if !value_text.trim().is_empty() {
                return Err(unsupported(format!(
                    "la clé « {first} » n'est pas une table modifiable ici"
                )));
            }
            match child_indent(lines, start, end) {
                Some(ci) if ci > indent => {
                    locate_for_set(lines, start + 1..end, ci, rest, value, eol)
                }
                Some(_) => Err(unsupported(format!(
                    "la clé « {first} » n'est pas une table modifiable ici"
                ))),
                None => {
                    // Empty parent (`fediverse:` alone, maybe with comments):
                    // insert right after the parent's last line.
                    Ok((end, end, render_chain(rest, value, indent + 2, eol)))
                }
            }
        }
    }
}

/// Removes `path` from front matter text (no-op if absent). A parent left
/// without any content line is removed too.
pub fn remove(fm: &str, path: &[&str]) -> Result<String, ContentError> {
    let lines: Vec<&str> = fm.split_inclusive('\n').collect();
    let Some((start, end)) = locate_for_remove(&lines, 0..lines.len(), 0, path) else {
        return Ok(fm.to_string());
    };
    let mut out = String::with_capacity(fm.len());
    for (i, l) in lines.iter().enumerate() {
        if i < start || i >= end {
            out.push_str(l);
        }
    }
    Ok(out)
}

fn locate_for_remove(
    lines: &[&str],
    range: std::ops::Range<usize>,
    indent: usize,
    path: &[&str],
) -> Option<(usize, usize)> {
    let (first, rest) = path.split_first()?;
    let (start, end) = find_key(lines, range, indent, first)?;
    if rest.is_empty() {
        return Some((start, end));
    }
    let ci = child_indent(lines, start, end).filter(|ci| *ci > indent)?;
    let (cs, ce) = locate_for_remove(lines, start + 1..end, ci, rest)?;
    // Would the parent keep any non-blank line?
    let keeps_something = (start + 1..end)
        .filter(|i| *i < cs || *i >= ce)
        .any(|i| !is_blank(lines[i]));
    if keeps_something {
        Some((cs, ce))
    } else {
        Some((start, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> YamlValue {
        YamlValue::Str(v.to_string())
    }

    #[test]
    fn key_parsing() {
        assert_eq!(key_at("title: x\n", 0), Some(("title".into(), 6)));
        assert_eq!(key_at("  tootId: \"\"\n", 2), Some(("tootId".into(), 9)));
        assert_eq!(key_at("\"a: b\": c\n", 0), Some(("a: b".into(), 7)));
        assert_eq!(key_at("url: http://x\n", 0), Some(("url".into(), 4)));
        assert_eq!(key_at("- src: x\n", 0), None);
        assert_eq!(key_at("# c: d\n", 0), None);
        assert_eq!(key_at("  title: x\n", 0), None);
        assert_eq!(key_at("empty:\n", 0), Some(("empty".into(), 6)));
    }

    #[test]
    fn comment_splitting() {
        assert_eq!(split_comment(" \"\"   # c"), (" \"\"", Some("   # c")));
        assert_eq!(split_comment(" \"a # b\""), (" \"a # b\"", None));
        assert_eq!(split_comment(" 'it''s' # c"), (" 'it''s'", Some(" # c")));
        assert_eq!(split_comment(" plain # c"), (" plain", Some(" # c")));
        assert_eq!(split_comment(" a#b"), (" a#b", None));
        assert_eq!(split_comment("   # only"), ("   ", Some("# only")));
    }

    #[test]
    fn plain_values_stay_plain() {
        let out = set("layout: page\n", &["layout"], &s("gallery"), "\n").unwrap();
        assert_eq!(out, "layout: gallery\n");
        let out = set("layout: page\n", &["layout"], &s("a: b"), "\n").unwrap();
        assert_eq!(out, "layout: \"a: b\"\n");
        let out = set("title: \"A\"\n", &["title"], &s("B"), "\n").unwrap();
        assert_eq!(out, "title: \"B\"\n");
        let out = set("menus: main\n", &["menus"], &s("true"), "\n").unwrap();
        assert_eq!(out, "menus: \"true\"\n");
    }

    #[test]
    fn compact_sequences_belong_to_their_key() {
        let fm = "tags:\n- a\n- b\ntitle: x\n";
        let out = set(fm, &["tags"], &YamlValue::List(vec!["c".into()]), "\n").unwrap();
        assert_eq!(out, "tags: [\"c\"]\ntitle: x\n");
        assert_eq!(remove(fm, &["tags"]).unwrap(), "title: x\n");
    }

    #[test]
    fn insertion_and_creation() {
        assert_eq!(set("", &["a"], &s("b"), "\n").unwrap(), "a: \"b\"\n");
        let out = set("title: x\n", &["fediverse", "tootId"], &s("1"), "\n").unwrap();
        assert_eq!(out, "title: x\nfediverse:\n  tootId: \"1\"\n");
        let out = set(
            "fediverse:\ntitle: x\n",
            &["fediverse", "tootId"],
            &s("1"),
            "\n",
        )
        .unwrap();
        assert_eq!(out, "fediverse:\n  tootId: \"1\"\ntitle: x\n");
        let out = set("p:\n    a: 1\n", &["p", "b"], &s("2"), "\n").unwrap();
        assert_eq!(out, "p:\n    a: 1\n    b: \"2\"\n");
        let err = set("p: 3\n", &["p", "b"], &s("2"), "\n").unwrap_err();
        assert!(err.to_string().contains("pas une table"));
    }

    #[test]
    fn crlf_is_kept() {
        let out = set("title: x\r\nb: 1\r\n", &["title"], &s("z"), "\r\n").unwrap();
        assert_eq!(out, "title: z\r\nb: 1\r\n");
        let out = set("b: 1\r\n", &["c"], &YamlValue::Int(2), "\r\n").unwrap();
        assert_eq!(out, "b: 1\r\nc: 2\r\n");
    }

    #[test]
    fn literal_blocks() {
        let out = set("d: x\n", &["d"], &YamlValue::Text("a\n\nb".into()), "\n").unwrap();
        assert_eq!(out, "d: |-\n  a\n\n  b\n");
        let out = set("d: x\n", &["d"], &YamlValue::Text(" a\nb\n".into()), "\n").unwrap();
        assert_eq!(out, "d: |2\n   a\n  b\n");
        // Replacing a block replaces all its lines, not the next key.
        let out = set("d: |-\n  a\n  b\ne: 1\n", &["d"], &s("z"), "\n").unwrap();
        assert_eq!(out, "d: \"z\"\ne: 1\n");
    }

    #[test]
    fn trailing_blank_lines_and_comments_are_not_part_of_a_block() {
        let fm = "a:\n  b: 1\n\n# commentaire\nc: 2\n";
        let out = set(fm, &["a"], &s("x"), "\n").unwrap();
        assert_eq!(out, "a: \"x\"\n\n# commentaire\nc: 2\n");
        let out = remove(fm, &["a", "b"]).unwrap();
        assert_eq!(out, "\n# commentaire\nc: 2\n");
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(quote("\u{1}"), "\"\\x01\"");
    }
}
