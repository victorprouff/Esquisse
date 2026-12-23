//! Theme contract (`cms.toml`), as specified in `docs/contrat-theme.md`.
//!
//! The file is parsed into a generic TOML table and validated by hand, so
//! that every problem is reported at once (serde would stop at the first).

use std::collections::HashSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use toml::{Table, Value};

/// File name of the contract.
pub const CONTRACT_FILE: &str = "cms.toml";

/// A validated contract.
#[derive(Debug, Clone, PartialEq)]
pub struct Contract {
    pub types: Vec<ContentType>,
    pub singles: Vec<Single>,
    /// Shortcodes the editor shows as blocks (photo, gallery).
    pub shortcodes: Vec<ShortcodeDecl>,
    /// File the contract was read from.
    pub source: PathBuf,
}

/// A content type made of page bundles (`<folder>/<slug>/index.md`).
#[derive(Debug, Clone, PartialEq)]
pub struct ContentType {
    pub id: String,
    pub label: String,
    pub label_plural: String,
    /// Folder relative to the site root, with `/` separators.
    pub folder: String,
    pub exclude: Vec<String>,
    pub photos: bool,
    pub body: bool,
    pub sort: Sort,
    /// Grammatical gender of the label, if declared (otherwise guessed).
    pub gender: Option<Gender>,
    pub fields: Vec<Field>,
}

/// Grammatical gender of a type label, used to agree French wording
/// (« Nouvelle série », « Nouvel album »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gender {
    Masculine,
    Feminine,
}

/// A single page at a fixed location.
#[derive(Debug, Clone, PartialEq)]
pub struct Single {
    pub id: String,
    pub label: String,
    /// File relative to the site root, with `/` separators.
    pub file: String,
    pub body: bool,
    pub fields: Vec<Field>,
}

/// A shortcode the editor shows as a block, declared by `[[shortcodes]]`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortcodeDecl {
    /// Name of the shortcode in Hugo (`{{< galerie >}}`).
    pub id: String,
    pub label: String,
    pub kind: ShortcodeKind,
    /// Named parameter holding the file (photo) or the list of files
    /// (gallery, `"a.jpg, b.jpg"`); the first positional parameter is
    /// always accepted too.
    pub src: Option<String>,
    /// Gallery whose list is between two tags, one file per line
    /// (`{{< gallery >}}…{{< /gallery >}}`), instead of a parameter.
    pub inner: bool,
    /// Offered to insert a new block; `false` = existing blocks only.
    pub insert: bool,
    /// Named parameter holding the caption (photo only).
    pub caption: Option<String>,
    /// Other parameters shown in the block's sheet.
    pub params: Vec<ShortcodeParam>,
}

/// What a declared shortcode shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcodeKind {
    /// One photo of the entry.
    Photo,
    /// Several photos of the entry.
    Gallery,
}

/// A simple parameter of a declared shortcode.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortcodeParam {
    pub id: String,
    pub label: String,
    /// Allowed values; empty = free text.
    pub options: Vec<ChoiceOption>,
}

impl Contract {
    /// Finds a declared shortcode by its Hugo name.
    pub fn shortcode(&self, name: &str) -> Option<&ShortcodeDecl> {
        self.shortcodes.iter().find(|s| s.id == name)
    }
}

/// Entry ordering of a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    DateDesc,
    DateAsc,
    Title,
    Weight,
}

/// Field kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Textarea,
    Date,
    Number,
    Bool,
    Choice,
    List,
}

impl FieldKind {
    const ALL: [(&'static str, FieldKind); 7] = [
        ("text", FieldKind::Text),
        ("textarea", FieldKind::Textarea),
        ("date", FieldKind::Date),
        ("number", FieldKind::Number),
        ("bool", FieldKind::Bool),
        ("choice", FieldKind::Choice),
        ("list", FieldKind::List),
    ];

    fn parse(s: &str) -> Option<FieldKind> {
        Self::ALL.iter().find(|(n, _)| *n == s).map(|(_, k)| *k)
    }

    /// Name used in the contract.
    pub fn as_str(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, k)| *k == self)
            .map(|(n, _)| *n)
            .unwrap_or("text")
    }
}

/// An option of a `choice` field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
}

/// Default value of a field at entry creation.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldDefault {
    /// Today's date (`"today"`).
    Today,
    /// Date of the shot of the oldest photo (`"exif"`): today at creation,
    /// then proposed from the photos added to a draft.
    Exif,
    Text(String),
    Int(i64),
    Bool(bool),
    List(Vec<String>),
}

/// A form field, mapped to a front matter key.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// Key as written in the contract (`fediverse.tootId`).
    pub id: String,
    /// Key path in the front matter (`["fediverse", "tootId"]`).
    pub path: Vec<String>,
    pub label: String,
    pub kind: FieldKind,
    pub required: bool,
    pub hint: Option<String>,
    pub default: Option<FieldDefault>,
    pub options: Vec<ChoiceOption>,
    pub empty_label: Option<String>,
}

impl Field {
    /// Label of the "no value" option of a `choice` field, if it has one.
    pub fn empty_choice_label(&self) -> Option<&str> {
        match (&self.empty_label, self.required) {
            (Some(l), _) => Some(l),
            (None, false) => Some("—"),
            (None, true) => None,
        }
    }
}

impl Contract {
    /// Finds a type by id.
    pub fn content_type(&self, id: &str) -> Option<&ContentType> {
        self.types.iter().find(|t| t.id == id)
    }

    /// Finds a single page by id.
    pub fn single(&self, id: &str) -> Option<&Single> {
        self.singles.iter().find(|s| s.id == id)
    }
}

/// Errors when loading the contract.
#[derive(Debug, thiserror::Error)]
pub enum ContractError {
    #[error("Ce site n'a pas de contrat d'édition (cms.toml)")]
    Missing,
    #[error("{0}")]
    HugoConfig(String),
    #[error("lecture de {path} impossible : {message}")]
    Read { path: PathBuf, message: String },
    #[error("erreur de syntaxe TOML dans {path} : {message}")]
    Syntax { path: PathBuf, message: String },
    #[error("{}", format_invalid(path, errors))]
    Invalid { path: PathBuf, errors: Vec<String> },
}

fn format_invalid(path: &Path, errors: &[String]) -> String {
    let mut s = format!(
        "le contrat {} contient {} erreur{} :",
        path.display(),
        errors.len(),
        if errors.len() > 1 { "s" } else { "" }
    );
    for e in errors {
        s.push_str("\n  - ");
        s.push_str(e);
    }
    s
}

/// A loaded contract with its non-blocking warnings.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub contract: Contract,
    pub warnings: Vec<String>,
}

/// Finds the contract of the site at `site`: `cms.toml` at the root, or
/// `themes/<theme>/cms.toml` where the theme comes from `hugo.toml`
/// (fallback: `config.toml`).
pub fn resolve(site: &Path) -> Result<PathBuf, ContractError> {
    let root_contract = site.join(CONTRACT_FILE);
    if root_contract.is_file() {
        return Ok(root_contract);
    }
    let Some(theme) = hugo_theme(site)? else {
        return Err(ContractError::Missing);
    };
    if !is_plain_name(&theme) {
        return Err(ContractError::HugoConfig(format!(
            "nom de thème « {theme} » invalide dans la configuration Hugo"
        )));
    }
    let theme_contract = site.join("themes").join(&theme).join(CONTRACT_FILE);
    if theme_contract.is_file() {
        Ok(theme_contract)
    } else {
        Err(ContractError::Missing)
    }
}

/// Reads the Hugo configuration of the site (`hugo.toml`, then `config.toml`).
pub fn hugo_config(site: &Path) -> Result<Option<Table>, ContractError> {
    for name in ["hugo.toml", "config.toml"] {
        let path = site.join(name);
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| ContractError::Read {
            path: path.clone(),
            message: e.to_string(),
        })?;
        return text
            .parse::<Table>()
            .map(Some)
            .map_err(|e| ContractError::Syntax {
                path,
                message: e.message().to_string(),
            });
    }
    Ok(None)
}

/// Title of the site from its Hugo configuration, if any.
pub fn site_title(site: &Path) -> Option<String> {
    hugo_config(site)
        .ok()
        .flatten()
        .and_then(|t| t.get("title").and_then(Value::as_str).map(str::to_string))
}

fn hugo_theme(site: &Path) -> Result<Option<String>, ContractError> {
    let Some(config) = hugo_config(site)? else {
        return Err(ContractError::HugoConfig(
            "configuration Hugo introuvable (hugo.toml ou config.toml)".to_string(),
        ));
    };
    Ok(match config.get("theme") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Array(a)) => a.first().and_then(Value::as_str).map(str::to_string),
        _ => None,
    })
}

/// Resolves, parses and validates the contract of the site.
pub fn load(site: &Path) -> Result<Loaded, ContractError> {
    let path = resolve(site)?;
    let text = std::fs::read_to_string(&path).map_err(|e| ContractError::Read {
        path: path.clone(),
        message: e.to_string(),
    })?;
    parse(&text, site, &path)
}

/// Parses and validates contract text. `site` is used to check folders and
/// files; `source` is only recorded and shown in messages.
pub fn parse(text: &str, site: &Path, source: &Path) -> Result<Loaded, ContractError> {
    let table = text.parse::<Table>().map_err(|e| ContractError::Syntax {
        path: source.to_path_buf(),
        message: syntax_message(&e, text),
    })?;
    let mut v = Validator {
        site,
        errors: Vec::new(),
        warnings: Vec::new(),
    };
    let contract = v.contract(&table, source);
    if v.errors.is_empty() {
        Ok(Loaded {
            contract,
            warnings: v.warnings,
        })
    } else {
        Err(ContractError::Invalid {
            path: source.to_path_buf(),
            errors: v.errors,
        })
    }
}

fn syntax_message(e: &toml::de::Error, text: &str) -> String {
    match e.span() {
        Some(span) => {
            let line = text[..span.start.min(text.len())].matches('\n').count() + 1;
            format!("ligne {line} : {}", e.message())
        }
        None => e.message().to_string(),
    }
}

struct Validator<'a> {
    site: &'a Path,
    errors: Vec<String>,
    warnings: Vec<String>,
}

const TOP_KEYS: &[&str] = &["version", "types", "singles", "shortcodes"];
const TYPE_KEYS: &[&str] = &[
    "id",
    "label",
    "label_plural",
    "folder",
    "exclude",
    "photos",
    "body",
    "sort",
    "gender",
    "fields",
];
const SINGLE_KEYS: &[&str] = &["id", "label", "file", "body", "fields"];
const SHORTCODE_KEYS: &[&str] = &[
    "id", "label", "kind", "src", "inner", "insert", "caption", "params",
];
const SHORTCODE_PARAM_KEYS: &[&str] = &["id", "label", "options"];
const FIELD_KEYS: &[&str] = &[
    "id",
    "label",
    "kind",
    "required",
    "hint",
    "default",
    "options",
    "empty_label",
];

impl Validator<'_> {
    fn err(&mut self, msg: String) {
        self.errors.push(msg);
    }

    fn contract(&mut self, table: &Table, source: &Path) -> Contract {
        self.unknown_keys(table, TOP_KEYS, "à la racine du contrat");
        match table.get("version") {
            None => self.err("« version » est absente (attendu : version = 1)".to_string()),
            Some(Value::Integer(1)) => {}
            Some(other) => self.err(format!(
                "version {} inconnue (seule la version 1 est prise en charge)",
                display_value(other)
            )),
        }
        let mut shortcodes: Vec<ShortcodeDecl> = Vec::new();
        for (i, t) in self.tables(table, "shortcodes").into_iter().enumerate() {
            if let Some(sc) = self.shortcode(t, i + 1) {
                if shortcodes.iter().any(|o| o.id == sc.id) {
                    self.err(format!("shortcode « {} » déclaré deux fois", sc.id));
                }
                shortcodes.push(sc);
            }
        }

        let mut ids = HashSet::new();
        let mut types = Vec::new();
        for (i, t) in self.tables(table, "types").into_iter().enumerate() {
            if let Some(ct) = self.content_type(t, i + 1) {
                if !ids.insert(ct.id.clone()) {
                    self.err(format!("identifiant « {} » dupliqué", ct.id));
                }
                types.push(ct);
            }
        }
        let mut singles = Vec::new();
        for (i, t) in self.tables(table, "singles").into_iter().enumerate() {
            if let Some(s) = self.single(t, i + 1) {
                if !ids.insert(s.id.clone()) {
                    self.err(format!("identifiant « {} » dupliqué", s.id));
                }
                singles.push(s);
            }
        }
        if types.is_empty() && singles.is_empty() && self.errors.is_empty() {
            self.err(
                "le contrat ne déclare aucun type ([[types]]) ni page unique ([[singles]])"
                    .to_string(),
            );
        }
        Contract {
            types,
            singles,
            shortcodes,
            source: source.to_path_buf(),
        }
    }

    /// Array of tables under `key`, reporting a wrong shape.
    fn tables<'t>(&mut self, table: &'t Table, key: &str) -> Vec<&'t Table> {
        match table.get(key) {
            None => Vec::new(),
            Some(Value::Array(items)) => {
                let mut out = Vec::new();
                for item in items {
                    match item {
                        Value::Table(t) => out.push(t),
                        _ => self.err(format!("« {key} » doit être une liste de tables [[{key}]]")),
                    }
                }
                out
            }
            Some(_) => {
                self.err(format!("« {key} » doit être une liste de tables [[{key}]]"));
                Vec::new()
            }
        }
    }

    fn unknown_keys(&mut self, table: &Table, allowed: &[&str], place: &str) {
        for key in table.keys() {
            if !allowed.contains(&key.as_str()) {
                let hint = closest(key, allowed)
                    .map(|c| format!(" (vouliez-vous dire « {c} » ?)"))
                    .unwrap_or_default();
                self.err(format!("clé inconnue « {key} » {place}{hint}"));
            }
        }
    }

    fn string(&mut self, table: &Table, key: &str, place: &str, required: bool) -> Option<String> {
        match table.get(key) {
            None => {
                if required {
                    self.err(format!("{place} : « {key} » est obligatoire"));
                }
                None
            }
            Some(Value::String(s)) if s.trim().is_empty() => {
                self.err(format!("{place} : « {key} » est vide"));
                None
            }
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                self.err(format!(
                    "{place} : « {key} » doit être une chaîne de caractères"
                ));
                None
            }
        }
    }

    fn boolean(&mut self, table: &Table, key: &str, place: &str, default: bool) -> bool {
        match table.get(key) {
            None => default,
            Some(Value::Boolean(b)) => *b,
            Some(_) => {
                self.err(format!("{place} : « {key} » doit valoir true ou false"));
                default
            }
        }
    }

    fn id(&mut self, table: &Table, place: &str) -> Option<String> {
        let id = self.string(table, "id", place, true)?;
        if !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            self.err(format!(
                "{place} : identifiant « {id} » invalide (lettres minuscules sans accent, chiffres et « - » uniquement)"
            ));
            return None;
        }
        Some(id)
    }

    fn shortcode(&mut self, t: &Table, n: usize) -> Option<ShortcodeDecl> {
        let place = t
            .get("id")
            .and_then(Value::as_str)
            .map(|id| format!("[[shortcodes]] « {id} »"))
            .unwrap_or_else(|| format!("[[shortcodes]] n° {n}"));
        let place = place.as_str();
        // Before step 5, `[[shortcodes]]` tables had no `kind` and were
        // ignored: such a table keeps working, its shortcode stays text.
        if !t.contains_key("kind") {
            self.warnings.push(format!(
                "{place} : sans « kind », ce shortcode reste affiché en texte dans l'éditeur (ajoutez kind = \"photo\" ou kind = \"gallery\" pour en faire un bloc)"
            ));
            return None;
        }
        self.unknown_keys(t, SHORTCODE_KEYS, &format!("dans {place}"));
        let id = self.string(t, "id", place, true);
        if let Some(id) = &id {
            if !is_shortcode_name(id) {
                self.err(format!(
                    "{place} : nom « {id} » invalide (lettres sans accent, chiffres, « _ », « - » et « / » uniquement)"
                ));
            }
        }
        let label = self.string(t, "label", place, true);
        let kind = match t.get("kind") {
            None => None,
            Some(Value::String(k)) if k == "photo" => Some(ShortcodeKind::Photo),
            Some(Value::String(k)) if k == "gallery" => Some(ShortcodeKind::Gallery),
            Some(other) => {
                self.err(format!(
                    "{place} : kind {} inconnu (\"photo\" ou \"gallery\")",
                    display_value(other)
                ));
                None
            }
        };
        let src = self.string(t, "src", place, false);
        let inner = self.boolean(t, "inner", place, false);
        let insert = self.boolean(t, "insert", place, true);
        if inner && kind == Some(ShortcodeKind::Photo) {
            self.err(format!(
                "{place} : « inner » n'a de sens que pour kind = \"gallery\""
            ));
        }
        if inner && src.is_some() {
            self.err(format!(
                "{place} : « src » et « inner » s'excluent (la liste des photos est soit dans un paramètre, soit entre les balises)"
            ));
        }
        let caption = self.string(t, "caption", place, false);
        if caption.is_some() && kind == Some(ShortcodeKind::Gallery) {
            self.err(format!(
                "{place} : « caption » n'a de sens que pour kind = \"photo\""
            ));
        }
        let mut params: Vec<ShortcodeParam> = Vec::new();
        for (i, p) in self.tables(t, "params").into_iter().enumerate() {
            let pplace = format!("{place}, paramètre n° {}", i + 1);
            self.unknown_keys(p, SHORTCODE_PARAM_KEYS, &format!("dans {pplace}"));
            let pid = self.string(p, "id", &pplace, true);
            let plabel = self.string(p, "label", &pplace, true);
            let options = if p.contains_key("options") {
                self.options(p, &pplace, Some(FieldKind::Choice))
            } else {
                Vec::new()
            };
            if let (Some(pid), Some(plabel)) = (pid, plabel) {
                if !is_param_name(&pid) {
                    self.err(format!("{pplace} : nom de paramètre « {pid} » invalide"));
                } else if Some(&pid) == src.as_ref()
                    || Some(&pid) == caption.as_ref()
                    || params.iter().any(|o| o.id == pid)
                {
                    self.err(format!("{place} : paramètre « {pid} » déclaré deux fois"));
                } else {
                    params.push(ShortcodeParam {
                        id: pid,
                        label: plabel,
                        options,
                    });
                }
            }
        }
        for name in [&src, &caption].into_iter().flatten() {
            if !is_param_name(name) {
                self.err(format!("{place} : nom de paramètre « {name} » invalide"));
            }
        }
        if src.is_some() && src == caption {
            self.err(format!(
                "{place} : « src » et « caption » désignent le même paramètre"
            ));
        }
        // Hugo forbids mixing positional and named parameters: a block with
        // a caption or options must be able to name its file(s).
        if src.is_none() && !inner && (caption.is_some() || !params.is_empty()) {
            self.err(format!(
                "{place} : « src » est obligatoire quand le shortcode a d'autres paramètres (Hugo ne mélange pas paramètres nommés et positionnels)"
            ));
        }
        Some(ShortcodeDecl {
            id: id?,
            label: label?,
            kind: kind?,
            src,
            inner,
            insert,
            caption,
            params,
        })
    }

    fn content_type(&mut self, t: &Table, n: usize) -> Option<ContentType> {
        let label_for_place = t
            .get("id")
            .and_then(Value::as_str)
            .map(|id| format!("[[types]] « {id} »"))
            .unwrap_or_else(|| format!("[[types]] n° {n}"));
        let place = label_for_place.as_str();
        self.unknown_keys(t, TYPE_KEYS, &format!("dans {place}"));
        let id = self.id(t, place);
        let label = self.string(t, "label", place, true);
        let label_plural = self.string(t, "label_plural", place, false);
        let folder = self.string(t, "folder", place, true);
        let photos = self.boolean(t, "photos", place, false);
        let body = self.boolean(t, "body", place, true);
        let exclude = match t.get("exclude") {
            None => Vec::new(),
            Some(Value::Array(items)) => {
                let mut out = Vec::new();
                for item in items {
                    match item.as_str() {
                        Some(s) if is_plain_name(s) => out.push(s.to_string()),
                        _ => self.err(format!(
                            "{place} : « exclude » ne doit contenir que des noms de sous-dossiers"
                        )),
                    }
                }
                out
            }
            Some(_) => {
                self.err(format!("{place} : « exclude » doit être une liste de noms"));
                Vec::new()
            }
        };
        let sort = match t.get("sort") {
            None => Sort::DateDesc,
            Some(Value::String(s)) => match s.as_str() {
                "date-desc" => Sort::DateDesc,
                "date-asc" => Sort::DateAsc,
                "title" => Sort::Title,
                "weight" => Sort::Weight,
                other => {
                    self.err(format!(
                        "{place} : tri « {other} » inconnu (valeurs possibles : date-desc, date-asc, title, weight)"
                    ));
                    Sort::DateDesc
                }
            },
            Some(_) => {
                self.err(format!("{place} : « sort » doit être une chaîne"));
                Sort::DateDesc
            }
        };
        let gender = match t.get("gender") {
            None => None,
            Some(Value::String(g)) if g == "m" => Some(Gender::Masculine),
            Some(Value::String(g)) if g == "f" => Some(Gender::Feminine),
            Some(other) => {
                self.err(format!(
                    "{place} : « gender » vaut {} ; valeurs possibles : \"m\" (masculin) ou \"f\" (féminin)",
                    display_value(other)
                ));
                None
            }
        };
        let folder = folder.and_then(|f| self.site_path(&f, place, "folder", true));
        let fields = self.fields(t, place, photos);
        let (id, label, folder) = (id?, label?, folder?);
        let label_plural = label_plural.unwrap_or_else(|| format!("{label}s"));
        Some(ContentType {
            id,
            label,
            label_plural,
            folder,
            exclude,
            photos,
            body,
            sort,
            gender,
            fields,
        })
    }

    fn single(&mut self, t: &Table, n: usize) -> Option<Single> {
        let label_for_place = t
            .get("id")
            .and_then(Value::as_str)
            .map(|id| format!("[[singles]] « {id} »"))
            .unwrap_or_else(|| format!("[[singles]] n° {n}"));
        let place = label_for_place.as_str();
        self.unknown_keys(t, SINGLE_KEYS, &format!("dans {place}"));
        let id = self.id(t, place);
        let label = self.string(t, "label", place, true);
        let file = self.string(t, "file", place, true);
        let body = self.boolean(t, "body", place, true);
        let file = file.and_then(|f| self.site_path(&f, place, "file", false));
        let fields = self.fields(t, place, false);
        Some(Single {
            id: id?,
            label: label?,
            file: file?,
            body,
            fields,
        })
    }

    /// Checks that `rel` is a relative path inside the site, and that it
    /// exists (a folder must exist; a missing single file is only a warning).
    fn site_path(&mut self, rel: &str, place: &str, key: &str, is_folder: bool) -> Option<String> {
        let normalized = rel.trim_end_matches('/');
        if !is_safe_relative(normalized) {
            self.err(format!(
                "{place} : « {key} » = « {rel} » doit être un chemin relatif à l'intérieur du site (pas de « .. » ni de chemin absolu)"
            ));
            return None;
        }
        let full = self.site.join(normalized);
        if is_folder {
            if !full.is_dir() {
                self.err(format!(
                    "{place} : le dossier « {normalized} » n'existe pas dans le site"
                ));
                return None;
            }
        } else if !full.is_file() {
            let parent_ok = full.parent().is_some_and(Path::is_dir);
            if !parent_ok {
                self.err(format!(
                    "{place} : le dossier de « {normalized} » n'existe pas dans le site"
                ));
                return None;
            }
            self.warnings.push(format!(
                "{place} : le fichier « {normalized} » n'existe pas encore"
            ));
        }
        // Refuse symbolic links that lead outside the site.
        if let (Ok(site), Ok(target)) = (
            std::fs::canonicalize(self.site),
            std::fs::canonicalize(if full.exists() {
                full.clone()
            } else {
                full.parent().map(Path::to_path_buf).unwrap_or_default()
            }),
        ) {
            if !target.starts_with(&site) {
                self.err(format!(
                    "{place} : « {normalized} » mène hors du site (lien symbolique)"
                ));
                return None;
            }
        }
        Some(normalized.to_string())
    }

    fn fields(&mut self, container: &Table, place: &str, photos: bool) -> Vec<Field> {
        let mut out = Vec::new();
        let mut ids = HashSet::new();
        for (i, f) in self.tables(container, "fields").into_iter().enumerate() {
            if let Some(field) = self.field(f, place, i + 1, photos) {
                if !ids.insert(field.id.clone()) {
                    self.err(format!("{place} : champ « {} » dupliqué", field.id));
                    continue;
                }
                out.push(field);
            }
        }
        // A key and one of its sub-keys cannot both be fields.
        for a in &out {
            for b in &out {
                if b.path.len() > a.path.len() && b.path.starts_with(&a.path) {
                    self.err(format!(
                        "{place} : les champs « {} » et « {} » se chevauchent",
                        a.id, b.id
                    ));
                }
            }
        }
        out
    }

    fn field(&mut self, f: &Table, container: &str, n: usize, photos: bool) -> Option<Field> {
        let place_owned = match f.get("id").and_then(Value::as_str) {
            Some(id) => format!("{container}, champ « {id} »"),
            None => format!("{container}, champ n° {n}"),
        };
        let place = place_owned.as_str();
        self.unknown_keys(f, FIELD_KEYS, &format!("dans {place}"));
        let id = self.string(f, "id", place, true);
        let path = id.as_ref().and_then(|id| {
            let parts: Vec<String> = id.split('.').map(str::to_string).collect();
            let valid = parts.iter().all(|p| {
                !p.is_empty()
                    && p
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            });
            if !valid {
                self.err(format!(
                    "{place} : identifiant invalide (lettres, chiffres, « _ », « - », et « . » pour une clé imbriquée)"
                ));
                return None;
            }
            let reserved: &[&str] = if photos {
                &["draft", "photos", "cover"]
            } else {
                &["draft"]
            };
            if reserved.contains(&parts[0].as_str()) {
                self.err(format!(
                    "{place} : la clé « {} » est gérée par Esquisse et ne doit pas être déclarée comme champ",
                    parts[0]
                ));
                return None;
            }
            Some(parts)
        });
        let label = self.string(f, "label", place, true);
        let required = self.boolean(f, "required", place, false);
        let hint = self.string(f, "hint", place, false);
        let kind = match f.get("kind") {
            None => {
                self.err(format!("{place} : « kind » est obligatoire"));
                None
            }
            Some(Value::String(s)) => match FieldKind::parse(s) {
                Some(k) => Some(k),
                None => {
                    self.err(format!(
                        "{place} : kind « {s} » inconnu (valeurs possibles : text, textarea, date, number, bool, choice, list)"
                    ));
                    None
                }
            },
            Some(_) => {
                self.err(format!("{place} : « kind » doit être une chaîne"));
                None
            }
        };
        let options = self.options(f, place, kind);
        let empty_label = self.string(f, "empty_label", place, false);
        if empty_label.is_some() && kind.is_some_and(|k| k != FieldKind::Choice) {
            self.err(format!(
                "{place} : « empty_label » n'a de sens que pour kind = \"choice\""
            ));
        }
        let default = match (kind, f.get("default")) {
            (Some(k), Some(d)) => self.default(k, d, &options, place),
            _ => None,
        };
        Some(Field {
            id: id?,
            path: path?,
            label: label?,
            kind: kind?,
            required,
            hint,
            default,
            options,
            empty_label,
        })
    }

    fn options(&mut self, f: &Table, place: &str, kind: Option<FieldKind>) -> Vec<ChoiceOption> {
        let raw = f.get("options");
        if kind != Some(FieldKind::Choice) {
            if raw.is_some() && kind.is_some() {
                self.err(format!(
                    "{place} : « options » n'a de sens que pour kind = \"choice\""
                ));
            }
            return Vec::new();
        }
        let Some(raw) = raw else {
            self.err(format!(
                "{place} : un champ « choice » doit déclarer ses « options »"
            ));
            return Vec::new();
        };
        let Value::Array(items) = raw else {
            self.err(format!("{place} : « options » doit être une liste"));
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for item in items {
            let opt = match item {
                Value::String(s) => Some(ChoiceOption {
                    value: s.clone(),
                    label: s.clone(),
                }),
                Value::Table(t) => {
                    self.unknown_keys(
                        t,
                        &["value", "label"],
                        &format!("dans une option de {place}"),
                    );
                    let value = self.string(t, "value", &format!("{place}, option"), true);
                    let label = self.string(t, "label", &format!("{place}, option"), false);
                    value.map(|v| ChoiceOption {
                        label: label.unwrap_or_else(|| v.clone()),
                        value: v,
                    })
                }
                _ => {
                    self.err(format!(
                        "{place} : chaque option doit être une chaîne ou une table {{ value = \"…\", label = \"…\" }}"
                    ));
                    None
                }
            };
            if let Some(opt) = opt {
                if !seen.insert(opt.value.clone()) {
                    self.err(format!("{place} : option « {} » dupliquée", opt.value));
                }
                out.push(opt);
            }
        }
        if out.is_empty() && !items.is_empty() {
            return out;
        }
        if items.is_empty() {
            self.err(format!(
                "{place} : un champ « choice » doit déclarer ses « options »"
            ));
        }
        out
    }

    fn default(
        &mut self,
        kind: FieldKind,
        value: &Value,
        options: &[ChoiceOption],
        place: &str,
    ) -> Option<FieldDefault> {
        let bad = |v: &mut Self, expected: &str| {
            v.err(format!(
                "{place} : valeur par défaut {} invalide ({expected})",
                display_value(value)
            ));
            None
        };
        match (kind, value) {
            (FieldKind::Date, Value::String(s)) if s == "today" => Some(FieldDefault::Today),
            (FieldKind::Date, Value::String(s)) if s == "exif" => Some(FieldDefault::Exif),
            (FieldKind::Date, Value::String(s)) if is_iso_date(s) => {
                Some(FieldDefault::Text(s.clone()))
            }
            (FieldKind::Date, Value::Datetime(d)) if d.date.is_some() && d.time.is_none() => {
                Some(FieldDefault::Text(d.to_string()))
            }
            (FieldKind::Date, _) => bad(self, "attendu : \"today\", \"exif\" ou AAAA-MM-JJ"),
            (FieldKind::Text | FieldKind::Textarea, Value::String(s)) => {
                Some(FieldDefault::Text(s.clone()))
            }
            (FieldKind::Text | FieldKind::Textarea, _) => bad(self, "attendu : une chaîne"),
            (FieldKind::Number, Value::Integer(i)) => Some(FieldDefault::Int(*i)),
            (FieldKind::Number, _) => bad(self, "attendu : un nombre entier"),
            (FieldKind::Bool, Value::Boolean(b)) => Some(FieldDefault::Bool(*b)),
            (FieldKind::Bool, _) => bad(self, "attendu : true ou false"),
            (FieldKind::Choice, Value::String(s)) if options.iter().any(|o| &o.value == s) => {
                Some(FieldDefault::Text(s.clone()))
            }
            (FieldKind::Choice, _) => bad(self, "attendu : l'une des options"),
            (FieldKind::List, Value::Array(items)) if items.iter().all(Value::is_str) => {
                Some(FieldDefault::List(
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                ))
            }
            (FieldKind::List, _) => bad(self, "attendu : une liste de chaînes"),
        }
    }
}

/// `AAAA-MM-JJ` with plausible month and day.
fn is_iso_date(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() && s.len() == 10
}

fn display_value(v: &Value) -> String {
    match v {
        Value::String(s) => format!("« {s} »"),
        other => other.to_string(),
    }
}

/// A single path component without separators, `.` or `..`.
pub fn is_plain_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0'])
}

/// A relative path made only of normal components.
pub fn is_safe_relative(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(['\\', '\0'])
        && Path::new(s)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Closest allowed key (typo detection), if reasonably close.
fn closest<'a>(key: &str, allowed: &[&'a str]) -> Option<&'a str> {
    allowed
        .iter()
        .map(|a| (levenshtein(key, a), *a))
        .filter(|(d, _)| *d <= 2)
        .min_by_key(|(d, _)| *d)
        .map(|(_, a)| a)
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

impl fmt::Display for Sort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Sort::DateDesc => "date-desc",
            Sort::DateAsc => "date-asc",
            Sort::Title => "title",
            Sort::Weight => "weight",
        })
    }
}

/// A Hugo shortcode name: `[A-Za-z0-9_-]`, `/` for nested folders.
fn is_shortcode_name(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('/')
        && !s.ends_with('/')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/'))
}

/// A shortcode parameter name.
fn is_param_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typo_suggestions() {
        assert_eq!(closest("lable", FIELD_KEYS), Some("label"));
        assert_eq!(closest("requried", FIELD_KEYS), Some("required"));
        assert_eq!(closest("zzzzzz", FIELD_KEYS), None);
    }

    #[test]
    fn safe_paths() {
        assert!(is_safe_relative("content/series"));
        assert!(!is_safe_relative("../content"));
        assert!(!is_safe_relative("/etc"));
        assert!(!is_safe_relative("content/../.."));
        assert!(!is_safe_relative("./content"));
        assert!(is_plain_name("series"));
        assert!(!is_plain_name("a/b"));
        assert!(!is_plain_name(".."));
    }
}
