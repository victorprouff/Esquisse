//! View model of an entry form: one `FieldView` per contract field.

use crate::content::form::{EntryForm, FIELD_PREFIX, FieldErrors, FormValues};
use crate::contract::FieldKind;

pub struct OptionView {
    pub value: String,
    pub label: String,
    pub selected: bool,
    pub disabled: bool,
}

pub struct FieldView {
    /// Form field name (`f.title`).
    pub name: String,
    /// HTML id (`f-fediverse-tootId`).
    pub html_id: String,
    pub label: String,
    pub hint: Option<String>,
    /// `text`, `textarea`, `date`, `number`, `bool`, `choice`, `list`.
    pub kind: &'static str,
    pub value: String,
    pub checked: bool,
    pub options: Vec<OptionView>,
    pub required: bool,
    pub error: Option<String>,
    /// Why the field is read-only (value too complex for the form).
    pub readonly_reason: Option<String>,
}

/// Builds the views of every field from the values to show.
pub fn field_views(form: &EntryForm, values: &FormValues, errors: &FieldErrors) -> Vec<FieldView> {
    form.fields()
        .iter()
        .map(|f| {
            let value = values.get(&f.id).to_string();
            let readonly_reason = form.unsupported(&f.id).map(str::to_string);
            let mut options = Vec::new();
            if f.kind == FieldKind::Choice && readonly_reason.is_none() {
                let known = value.is_empty() || f.options.iter().any(|o| o.value == value);
                match f.empty_choice_label() {
                    Some(label) => options.push(OptionView {
                        value: String::new(),
                        label: label.to_string(),
                        selected: value.is_empty(),
                        disabled: false,
                    }),
                    None if value.is_empty() => options.push(OptionView {
                        value: String::new(),
                        label: "Choisir…".to_string(),
                        selected: true,
                        disabled: true,
                    }),
                    None => {}
                }
                if !known {
                    options.push(OptionView {
                        value: value.clone(),
                        label: format!("Valeur actuelle : {value}"),
                        selected: true,
                        disabled: false,
                    });
                }
                for o in &f.options {
                    options.push(OptionView {
                        selected: o.value == value,
                        value: o.value.clone(),
                        label: o.label.clone(),
                        disabled: false,
                    });
                }
            }
            FieldView {
                name: format!("{FIELD_PREFIX}{}", f.id),
                html_id: format!("f-{}", f.id.replace('.', "-")),
                label: f.label.clone(),
                hint: f.hint.clone(),
                kind: if readonly_reason.is_some() {
                    "readonly"
                } else {
                    f.kind.as_str()
                },
                checked: !value.is_empty(),
                value,
                options,
                required: f.required,
                error: errors.get(&f.id).cloned(),
                readonly_reason,
            }
        })
        .collect()
}
