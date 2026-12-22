//! The installation guide cannot drift from the code (step 6.6): every
//! variable read by the configuration is in its table, and the other way
//! round; the compose example is valid YAML and uses the same names.

use std::collections::BTreeSet;

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path} : {e}"))
}

/// Variables read by `src/config.rs` (`r.var("…")`, `r.secret_var("…")`…),
/// and those that accept the `_FILE` form.
fn config_vars() -> (BTreeSet<String>, BTreeSet<String>) {
    let src = read("src/config.rs");
    let mut all = BTreeSet::new();
    let mut secrets = BTreeSet::new();
    for (i, _) in src.match_indices("(\"") {
        let before = &src[..i];
        let Some(dot) = before.rfind("r.") else {
            continue;
        };
        let method = &before[dot + 2..];
        if !method.chars().all(|c| c.is_ascii_lowercase() || c == '_') || method.is_empty() {
            continue;
        }
        let rest = &src[i + 2..];
        let name: String = rest.chars().take_while(|c| *c != '"').collect();
        if name.len() > 2 && name.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            if method == "secret_var" {
                secrets.insert(name.clone());
            }
            all.insert(name);
        }
    }
    (all, secrets)
}

#[test]
fn every_variable_is_documented_and_only_those() {
    let (vars, secrets) = config_vars();
    assert!(
        vars.contains("CMS_USERS") && vars.contains("GIT_SSH_KNOWN_HOSTS"),
        "{vars:?}"
    );
    let doc = read("docs/installation.md");
    let table: BTreeSet<String> = doc
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split('`').next())
        .filter(|n| n.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
        .map(str::to_string)
        .collect();
    assert_eq!(
        table, vars,
        "tableau de docs/installation.md ≠ variables de src/config.rs"
    );
    for s in &secrets {
        let row = doc
            .lines()
            .find(|l| l.starts_with(&format!("| `{s}`")))
            .unwrap();
        assert!(
            row.contains("secret"),
            "{s} accepte {s}_FILE : à dire dans le tableau"
        );
    }
}

#[test]
fn compose_example_is_valid_and_uses_known_names() {
    let (vars, secrets) = config_vars();
    let text = read("deploy/compose.example.yml");
    let compose: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).expect("YAML valide");
    let env = compose["services"]["esquisse"]["environment"]
        .as_mapping()
        .expect("services.esquisse.environment");
    let mut names = BTreeSet::new();
    for key in env.keys() {
        let name = key.as_str().unwrap().to_string();
        let known = vars.contains(&name)
            || name
                .strip_suffix("_FILE")
                .is_some_and(|base| secrets.contains(base))
            || name == "TZ";
        assert!(
            known,
            "variable inconnue dans le compose d'exemple : {name}"
        );
        names.insert(name);
    }
    for required in ["CMS_PUBLIC_URL", "SITE_PUBLIC_URL", "GIT_REPO"] {
        assert!(
            names.contains(required),
            "{required} manque dans le compose d'exemple"
        );
    }
    assert!(text.contains("PathPrefix(`/edition`)") && text.contains("/edition"));
    assert!(text.contains("server.port=8080"));
}
