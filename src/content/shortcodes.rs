//! Hugo shortcodes in an entry's text: reading them without loss, and
//! rewriting one of them without touching anything else.
//!
//! The reading follows Hugo's own rules: shortcodes are found anywhere in
//! the text, code blocks included (Hugo runs them there too); comments
//! `{{</* … */>}}` are text. Each tag keeps its exact source, so the text
//! around it is never regenerated.
//!
//! The editor's script (step 5.2) has its own copy of this logic; both are
//! checked against the same test vectors (`tests/shortcodes/*.json`).

use crate::contract::{ShortcodeDecl, ShortcodeKind};

/// How a parameter value is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quote {
    /// `"…"`, where `\"` is a quote.
    Double,
    /// `` `…` ``, taken as is.
    Raw,
    /// No quotes.
    Bare,
}

/// A parameter of a shortcode tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    /// `None` for a positional parameter.
    pub name: Option<String>,
    pub value: String,
    pub quote: Quote,
    /// Byte range of the whole parameter (`name="value"`) in the text.
    pub start: usize,
    pub end: usize,
}

/// `{{< … >}}` or `{{% … %}}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delim {
    Angle,
    Percent,
}

impl Delim {
    /// End of a tag: `>}}` or `%}}`.
    fn end_mark(self) -> &'static str {
        match self {
            Delim::Angle => ">}}",
            Delim::Percent => "%}}",
        }
    }
}

/// A shortcode tag found in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// Byte range of the tag, delimiters included.
    pub start: usize,
    pub end: usize,
    pub name: String,
    pub delim: Delim,
    /// `{{< /name >}}`.
    pub closing: bool,
    /// `{{< name />}}`.
    pub self_closing: bool,
    pub params: Vec<Param>,
    /// An opening tag that a later closing tag of the same name matches
    /// (`{{< x >}}…{{< /x >}}`).
    pub paired: bool,
    /// Byte range of the text between a paired tag and its closing tag.
    pub inner: Option<(usize, usize)>,
}

impl Tag {
    /// Source text of the tag.
    pub fn source<'t>(&self, text: &'t str) -> &'t str {
        &text[self.start..self.end]
    }

    /// Value of a named parameter.
    pub fn named(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name.as_deref() == Some(name))
    }

    /// Value of a positional parameter.
    pub fn positional(&self, index: usize) -> Option<&Param> {
        self.params.iter().filter(|p| p.name.is_none()).nth(index)
    }

    /// Hugo refuses tags that mix named and positional parameters.
    pub fn mixed(&self) -> bool {
        self.params.iter().any(|p| p.name.is_some()) && self.params.iter().any(|p| p.name.is_none())
    }
}

/// Every shortcode tag of a text, in order.
pub fn parse(text: &str) -> Vec<Tag> {
    let mut tags: Vec<Tag> = Vec::new();
    let mut pos = 0;
    while let Some(found) = text[pos..].find("{{") {
        let start = pos + found;
        let rest = &text[start + 2..];
        let delim = match rest.chars().next() {
            Some('<') => Delim::Angle,
            Some('%') => Delim::Percent,
            _ => {
                pos = start + 1;
                continue;
            }
        };
        if let Some(end) = comment_end(text, start + 3, delim) {
            pos = end;
            continue;
        }
        match lex_tag(text, start, delim) {
            Some(tag) => {
                pos = tag.end;
                tags.push(tag);
            }
            None => pos = start + 3,
        }
    }
    pair(&mut tags);
    tags
}

/// End of a comment `{{</* … */>}}` starting after `{{<`, if it is one.
fn comment_end(text: &str, mut i: usize, delim: Delim) -> Option<usize> {
    i = skip_spaces(text, i);
    if !text[i..].starts_with("/*") {
        return None;
    }
    let close = text[i + 2..].find("*/")? + i + 2;
    let after = skip_spaces(text, close + 2);
    let end = delim.end_mark();
    text[after..].starts_with(end).then_some(after + end.len())
}

fn skip_spaces(text: &str, mut i: usize) -> usize {
    while let Some(c) = text[i..].chars().next() {
        if !c.is_whitespace() {
            break;
        }
        i += c.len_utf8();
    }
    i
}

fn lex_tag(text: &str, start: usize, delim: Delim) -> Option<Tag> {
    let end_mark = delim.end_mark();
    let self_end = format!("/{end_mark}");
    let mut i = skip_spaces(text, start + 3);
    let closing = text[i..].starts_with('/');
    if closing {
        i = skip_spaces(text, i + 1);
    }
    // Name.
    let name_start = i;
    while let Some(c) = text[i..].chars().next() {
        if text[i..].starts_with(&self_end) || text[i..].starts_with(end_mark) {
            break;
        }
        if !(c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '.')) {
            break;
        }
        i += c.len_utf8();
    }
    let name = text[name_start..i].to_string();
    if name.is_empty() {
        return None;
    }
    let mut params = Vec::new();
    loop {
        i = skip_spaces(text, i);
        if text[i..].starts_with(end_mark) {
            return Some(Tag {
                start,
                end: i + end_mark.len(),
                name,
                delim,
                closing,
                self_closing: false,
                params,
                paired: false,
                inner: None,
            });
        }
        if text[i..].starts_with(&self_end) {
            return Some(Tag {
                start,
                end: i + self_end.len(),
                name,
                delim,
                closing,
                self_closing: true,
                params,
                paired: false,
                inner: None,
            });
        }
        // A new tag starting inside this one: this one is broken.
        if i >= text.len() || closing || text[i..].starts_with("{{") {
            return None;
        }
        let p_start = i;
        let (first, quote, after) = lex_value(text, i, end_mark)?;
        i = after;
        // `name=value` (spaces around `=` tolerated).
        let j = skip_spaces(text, i);
        if quote == Quote::Bare && text[j..].starts_with('=') {
            let (value, quote, after) = lex_value(text, skip_spaces(text, j + 1), end_mark)?;
            i = after;
            params.push(Param {
                name: Some(first),
                value,
                quote,
                start: p_start,
                end: i,
            });
        } else {
            params.push(Param {
                name: None,
                value: first,
                quote,
                start: p_start,
                end: i,
            });
        }
    }
}

/// A value at `i`: `"…"`, `` `…` `` or a bare word. Returns the value, its
/// quoting and the position after it.
fn lex_value(text: &str, i: usize, end_mark: &str) -> Option<(String, Quote, usize)> {
    let rest = &text[i..];
    if let Some(body) = rest.strip_prefix('"') {
        let mut value = String::new();
        let mut chars = body.char_indices();
        while let Some((k, c)) = chars.next() {
            match c {
                '\\' if body[k + 1..].starts_with('"') => {
                    value.push('"');
                    chars.next();
                }
                '"' => return Some((value, Quote::Double, i + 1 + k + 1)),
                c => value.push(c),
            }
        }
        return None;
    }
    if let Some(body) = rest.strip_prefix('`') {
        let close = body.find('`')?;
        return Some((body[..close].to_string(), Quote::Raw, i + 1 + close + 1));
    }
    let mut k = i;
    while let Some(c) = text[k..].chars().next() {
        if c.is_whitespace()
            || c == '='
            || c == '"'
            || c == '`'
            || text[k..].starts_with(end_mark)
            || (c == '/' && text[k + 1..].starts_with(end_mark))
        {
            break;
        }
        k += c.len_utf8();
    }
    (k > i).then(|| (text[i..k].to_string(), Quote::Bare, k))
}

/// Marks opening tags closed by a later `{{< /name >}}`.
fn pair(tags: &mut [Tag]) {
    for close in 0..tags.len() {
        if !tags[close].closing {
            continue;
        }
        let name = tags[close].name.clone();
        let mut depth = 0;
        for open in (0..close).rev() {
            let t = &tags[open];
            if t.name != name || t.self_closing {
                continue;
            }
            if t.closing {
                depth += 1;
            } else if t.paired {
                continue;
            } else if depth == 0 {
                tags[open].paired = true;
                tags[open].inner = Some((tags[open].end, tags[close].start));
                break;
            } else {
                depth -= 1;
            }
        }
    }
}

// ---------------------------------------------------------------- blocks

/// What a declared photo or gallery shortcode shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Index of the tag in [`parse`]'s result.
    pub tag: usize,
    pub kind: ShortcodeKind,
    /// Files named by the block, in order (a photo has at most one).
    pub files: Vec<String>,
    /// Gallery: a pattern (`DSCF12*.jpeg`) instead of a list.
    pub pattern: Option<String>,
    /// Gallery without argument: every published photo.
    pub all: bool,
    pub caption: Option<String>,
    /// Values of the declared parameters present on the tag.
    pub params: Vec<(String, String)>,
}

/// The blocks of a text: tags of declared shortcodes that the editor can
/// show and rewrite (`tags`: [`parse`]'s result for `text`). Closing and
/// mixed tags stay text; paired ones too, unless the declaration says the
/// list of photos is between the tags (`inner`).
pub fn blocks(text: &str, tags: &[Tag], decls: &[ShortcodeDecl]) -> Vec<Block> {
    tags.iter()
        .enumerate()
        .filter(|(_, t)| !t.closing && !t.mixed())
        .filter_map(|(i, t)| {
            let decl = decls.iter().find(|d| d.id == t.name)?;
            if !decl.inner {
                return (!t.paired).then(|| block_of(i, t, decl));
            }
            // Without a plain list (nothing, or another shortcode between
            // the tags), what it shows is unknown: text.
            let (start, end) = t.inner?;
            let inner = &text[start..end];
            let files: Vec<String> = inner_lines(inner).map(|(src, _)| src.to_string()).collect();
            if files.is_empty() || inner.contains("{{") || t.positional(0).is_some() {
                return None;
            }
            Some(Block {
                files,
                all: false,
                ..block_of(i, t, decl)
            })
        })
        .collect()
}

/// Photos listed between two tags, one per line, `file | description`:
/// the file and its whole line.
fn inner_lines(inner: &str) -> impl Iterator<Item = (&str, &str)> {
    inner.lines().filter_map(|line| {
        let src = line.split('|').next().unwrap_or_default().trim();
        (!src.is_empty()).then_some((src, line))
    })
}

/// The text between two tags for a new list: a photo already there keeps
/// its line (and its description). Unchanged if the list is the same, or
/// if the new one is empty.
fn render_inner(inner: &str, files: &[String]) -> String {
    let mut old: Vec<(&str, &str)> = inner_lines(inner).collect();
    if files.is_empty() || old.iter().map(|(src, _)| *src).eq(files.iter()) {
        return inner.to_string();
    }
    let eol = if inner.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::from(eol);
    for f in files {
        let line = match old.iter().position(|(src, _)| src == f) {
            Some(k) => old.remove(k).1,
            None => f,
        };
        out.push_str(line);
        out.push_str(eol);
    }
    // Spaces before the closing tag.
    if let Some((_, last)) = inner.rsplit_once('\n') {
        if last.trim().is_empty() {
            out.push_str(last);
        }
    }
    out
}

fn block_of(index: usize, tag: &Tag, decl: &ShortcodeDecl) -> Block {
    let src = decl
        .src
        .as_deref()
        .and_then(|s| tag.named(s))
        .or_else(|| tag.positional(0))
        .map(|p| p.value.clone());
    let mut block = Block {
        tag: index,
        kind: decl.kind,
        files: Vec::new(),
        pattern: None,
        all: false,
        caption: decl
            .caption
            .as_deref()
            .and_then(|c| tag.named(c))
            .map(|p| p.value.clone()),
        params: decl
            .params
            .iter()
            .filter_map(|p| tag.named(&p.id).map(|v| (p.id.clone(), v.value.clone())))
            .collect(),
    };
    let src = src.unwrap_or_default();
    match decl.kind {
        ShortcodeKind::Photo => {
            if !src.trim().is_empty() {
                block.files.push(src.trim().to_string());
            }
        }
        ShortcodeKind::Gallery => {
            let src = src.trim();
            if src.is_empty() {
                block.all = true;
            } else if src.contains(',') {
                block.files = split_list(src);
            } else if src.contains(['*', '?', '[']) {
                block.pattern = Some(src.to_string());
            } else {
                block.files.push(src.to_string());
            }
        }
    }
    block
}

fn split_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Every file named by the blocks of a text (patterns excluded), in order,
/// without duplicates.
pub fn cited_files(text: &str, decls: &[ShortcodeDecl]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in blocks(text, &parse(text), decls) {
        for f in b.files {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- rewriting

/// New content of a block.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockValues {
    /// Photo: one file; gallery: the list (empty = every published photo,
    /// or the block's pattern if it has one and the list is empty).
    pub files: Vec<String>,
    /// Empty = no caption.
    pub caption: String,
    /// Declared parameters; an empty value removes the parameter.
    pub params: Vec<(String, String)>,
}

/// Rewrites one block of `text`: only the tag's own source changes, and
/// within it only the parameters whose value changes; with `inner`, also
/// the list between the tags. Returns the text unchanged if nothing
/// differs.
pub fn rewrite(text: &str, tag: &Tag, decl: &ShortcodeDecl, values: &BlockValues) -> String {
    let file_value = match decl.kind {
        ShortcodeKind::Photo => values.files.first().cloned().unwrap_or_default(),
        ShortcodeKind::Gallery => match block_of(0, tag, decl).pattern {
            Some(pattern) if values.files.is_empty() => pattern,
            _ => values.files.join(", "),
        },
    };
    // Named values wanted after the edit (caption, declared parameters).
    let mut named: Vec<(String, String)> = Vec::new();
    if let Some(c) = &decl.caption {
        named.push((c.clone(), values.caption.clone()));
    }
    for p in &decl.params {
        let v = values
            .params
            .iter()
            .find(|(k, _)| *k == p.id)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        named.push((p.id.clone(), v));
    }
    let file_param = decl
        .src
        .as_deref()
        .and_then(|s| tag.named(s))
        .or_else(|| tag.positional(0))
        .cloned();
    // Hugo forbids mixing named and positional parameters: the file is
    // named as soon as another named parameter remains.
    let other_named = named.iter().any(|(_, v)| !v.is_empty())
        || tag.params.iter().any(|p| {
            p.name.is_some()
                && p.name.as_deref() != decl.src.as_deref()
                && !named
                    .iter()
                    .any(|(k, _)| Some(k.as_str()) == p.name.as_deref())
        });
    let file_key = match (&decl.src, &file_param) {
        (Some(s), Some(p)) if p.name.is_some() => Some(s.clone()),
        (Some(s), _) if other_named => Some(s.clone()),
        _ => None,
    };

    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut appended: Vec<String> = Vec::new();
    let mut set = |key: Option<&str>, value: &str, existing: Option<&Param>| match existing {
        Some(p) if value.is_empty() => {
            edits.push((spaces_before(text, tag, p.start), p.end, String::new()));
        }
        Some(p) if p.value != value || p.name.as_deref() != key => {
            edits.push((p.start, p.end, render_param(key, value, p.quote)));
        }
        Some(_) => {}
        None if !value.is_empty() => appended.push(render_param(key, value, Quote::Double)),
        None => {}
    };
    if !decl.inner {
        set(file_key.as_deref(), &file_value, file_param.as_ref());
    }
    for (k, v) in &named {
        set(Some(k), v, tag.named(k));
    }
    if !appended.is_empty() {
        let at = insertion_point(text, tag);
        edits.push((at, at, format!(" {}", appended.join(" "))));
    }
    if let (true, Some((start, end))) = (decl.inner, tag.inner) {
        let inner = render_inner(&text[start..end], &values.files);
        if inner != text[start..end] {
            edits.push((start, end, inner));
        }
    }
    if edits.is_empty() {
        return text.to_string();
    }
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(text.len() + 32);
    let mut pos = 0;
    for (s, e, r) in edits {
        out.push_str(&text[pos..s]);
        out.push_str(&r);
        pos = e;
    }
    out.push_str(&text[pos..]);
    out
}

/// Start of the spaces before a parameter, so that removing it leaves
/// `{{< photo "a.jpg" >}}` rather than `{{< photo "a.jpg"  >}}`.
fn spaces_before(text: &str, tag: &Tag, at: usize) -> usize {
    let head = &text[tag.start..at];
    let trimmed = head.trim_end_matches([' ', '\t']);
    tag.start + trimmed.len()
}

/// Where new parameters go: after the last parameter, or after the name.
fn insertion_point(text: &str, tag: &Tag) -> usize {
    match tag.params.last() {
        Some(p) => p.end,
        None => {
            let src = &text[tag.start..tag.end];
            let name_at = src.find(&tag.name).unwrap_or(3);
            tag.start + name_at + tag.name.len()
        }
    }
}

fn render_param(name: Option<&str>, value: &str, preferred: Quote) -> String {
    let quoted = quote(value, preferred);
    match name {
        Some(n) => format!("{n}={quoted}"),
        None => quoted,
    }
}

/// A value written in the preferred style when it can be, else in double
/// quotes (or backquotes if it ends with a backslash).
fn quote(value: &str, preferred: Quote) -> String {
    let bare_ok = !value.is_empty()
        && !value.chars().any(|c| {
            c.is_whitespace() || matches!(c, '"' | '`' | '=' | '<' | '>' | '%' | '/' | '}')
        });
    match preferred {
        Quote::Bare if bare_ok => value.to_string(),
        Quote::Raw if !value.contains('`') => format!("`{value}`"),
        _ if value.ends_with('\\') && !value.contains('`') => format!("`{value}`"),
        _ => format!("\"{}\"", value.replace('"', "\\\"")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_tags() {
        let text = r#"a {{< photo "x.jpg" >}} b {{% note %}}c{{% /note %}} {{< br />}}"#;
        let tags = parse(text);
        assert_eq!(tags.len(), 4);
        assert_eq!(tags[0].source(text), r#"{{< photo "x.jpg" >}}"#);
        assert_eq!(tags[0].positional(0).unwrap().value, "x.jpg");
        assert!(tags[1].paired && !tags[1].closing);
        assert!(tags[2].closing);
        assert!(tags[3].self_closing);
    }

    #[test]
    fn comments_and_broken_tags_are_text() {
        let text = "{{</* photo \"x\" */>}} {{< photo \"y\" {{< photo z >}}";
        let tags = parse(text);
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].positional(0).unwrap().value, "z");
    }

    #[test]
    fn quotes() {
        let text = r#"{{< photo src="a b.jpg" legende=`Il a dit "non"` t=large x="c\"d" >}}"#;
        let t = &parse(text)[0];
        assert_eq!(t.named("src").unwrap().value, "a b.jpg");
        assert_eq!(t.named("legende").unwrap().value, r#"Il a dit "non""#);
        assert_eq!(t.named("legende").unwrap().quote, Quote::Raw);
        assert_eq!(t.named("t").unwrap().quote, Quote::Bare);
        assert_eq!(t.named("x").unwrap().value, "c\"d");
    }
}
