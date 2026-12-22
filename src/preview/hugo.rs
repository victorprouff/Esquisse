//! Running Hugo and reading what it prints.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;

use super::PreviewError;

/// Runs Hugo with a time limit; the process is killed if it runs late.
pub async fn run(
    bin: &Path,
    args: &[&std::ffi::OsStr],
    envs: &[(&str, &Path)],
    timeout: Duration,
) -> Result<Output, PreviewError> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            PreviewError::HugoMissing(bin.display().to_string())
        } else {
            PreviewError::Io(format!("lancement de Hugo impossible ({e})"))
        }
    })?;
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(PreviewError::Io(format!("Hugo s'est arrêté ({e})"))),
        // Dropping the future drops the child, which kills it.
        Err(_) => Err(PreviewError::Timeout(timeout.as_secs().max(1))),
    }
}

/// Lines of Hugo's output, both streams, workspace paths shortened.
pub fn lines(out: &Output, workspace: &Path) -> Vec<String> {
    let prefix = format!("{}/", workspace.display());
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    text.lines()
        .map(|l| l.replace(&prefix, "").trim_end().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Warnings (`WARN …`), without their prefix.
pub fn warnings(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| l.strip_prefix("WARN"))
        .map(|l| l.trim().to_string())
        .collect()
}

/// Error lines of a failed build; the end of the output if Hugo printed
/// none in the usual format.
pub fn errors(lines: &[String]) -> Vec<String> {
    let found: Vec<String> = lines
        .iter()
        .filter_map(|l| {
            l.strip_prefix("ERROR")
                .or_else(|| l.strip_prefix("Error:"))
                .map(|r| r.trim().to_string())
        })
        .collect();
    if !found.is_empty() {
        return found;
    }
    let start = lines.len().saturating_sub(10);
    lines[start..].to_vec()
}

/// Reads the CSV of `hugo list all`: content file (relative to the site,
/// `/`-separated) → address of its page relative to the site root
/// (`series/foret-de-brume/`, `""` for the home page).
pub fn pages(csv: &str) -> HashMap<String, String> {
    let mut rows = csv.lines().map(parse_csv_line);
    let Some(header) = rows.next() else {
        return HashMap::new();
    };
    let col = |name: &str| header.iter().position(|h| h == name);
    let (Some(path), Some(permalink), Some(kind)) = (col("path"), col("permalink"), col("kind"))
    else {
        return HashMap::new();
    };
    let rows: Vec<Vec<String>> = rows.filter(|r| r.len() > path.max(permalink)).collect();
    // The site's own base path (`/` or `/blog/`), taken from the home page.
    let base = rows
        .iter()
        .find(|r| r.get(kind).is_some_and(|k| k == "home"))
        .map(|r| url_path(&r[permalink]))
        .unwrap_or_else(|| "/".to_string());
    rows.iter()
        .filter(|r| !r[permalink].is_empty())
        .map(|r| {
            let p = url_path(&r[permalink]);
            let rel = p.strip_prefix(&base).unwrap_or(p.trim_start_matches('/'));
            (r[path].replace('\\', "/"), rel.to_string())
        })
        .collect()
}

/// Path part of a permalink (`https://x.fr/a/` → `/a/`).
fn url_path(permalink: &str) -> String {
    match url::Url::parse(permalink) {
        Ok(u) => u.path().to_string(),
        Err(_) => permalink.to_string(),
    }
}

/// One CSV line: commas separate, double quotes protect, `""` is a quote.
fn parse_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_with_quotes() {
        assert_eq!(
            parse_csv_line(r#"a,"b, c","d ""e""",,f"#),
            vec!["a", "b, c", r#"d "e""#, "", "f"]
        );
    }

    #[test]
    fn pages_relative_to_site_base() {
        let csv = "path,slug,title,date,expiryDate,publishDate,draft,permalink,kind,section\n\
            content/_index.md,,Accueil,,,,false,https://x.fr/blog/,home,\n\
            content/series/a/index.md,,\"Titre, avec virgule\",,,,false,https://x.fr/blog/series/a/,page,series\n\
            content/brouillon.md,,B,,,,true,,page,\n";
        let p = pages(csv);
        assert_eq!(p["content/_index.md"], "");
        assert_eq!(p["content/series/a/index.md"], "series/a/");
        assert!(!p.contains_key("content/brouillon.md"));
    }

    #[test]
    fn log_lines() {
        let lines: Vec<String> = [
            "Start building sites …",
            "WARN  photo : introuvable « x.jpeg » dans a/index.md",
            "ERROR render of \"page\" failed: \"layouts/single.html:3:5\": boom",
            "Error: error building site: render: failed",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            warnings(&lines),
            vec!["photo : introuvable « x.jpeg » dans a/index.md"]
        );
        assert_eq!(errors(&lines).len(), 2);
        assert_eq!(errors(&lines[..1]), vec!["Start building sites …"]);
    }
}
