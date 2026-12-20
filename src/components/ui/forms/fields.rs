use super::*;

#[derive(Clone, Copy)]
pub enum FieldKind {
    Text,
    JsonArray,
    Boolean,
    Integer { min: i64, max: i64, optional: bool },
}

impl FieldKind {
    pub(super) fn error(&self, value: &str) -> String {
        let valid = match self {
            Self::Text => true,
            Self::JsonArray => serde_json::from_str::<Vec<serde_json::Value>>(value).is_ok(),
            Self::Boolean => matches!(value, "true" | "false"),
            Self::Integer { min, max, optional } => {
                (*optional && value.trim().is_empty())
                    || value
                        .trim()
                        .parse::<i64>()
                        .is_ok_and(|n| (*min..=*max).contains(&n))
            }
        };
        if valid {
            String::new()
        } else {
            t("form.invalid_value")
        }
    }
}

#[derive(Clone)]
pub struct Field {
    pub(super) key: &'static str,
    pub label: String,
    pub initial: String,
    pub kind: FieldKind,
    pub hint: String,
    pub wildcard_reference: bool,
}
impl Field {
    pub fn new(key: &'static str, label: impl Into<String>, initial: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            initial: initial.into(),
            kind: FieldKind::Text,
            hint: String::new(),
            wildcard_reference: false,
        }
    }
    pub fn json_array(mut self) -> Self {
        self.kind = FieldKind::JsonArray;
        self
    }
    pub fn boolean(mut self) -> Self {
        self.kind = FieldKind::Boolean;
        self
    }
    pub fn integer(mut self, min: i64, max: i64, optional: bool) -> Self {
        self.kind = FieldKind::Integer { min, max, optional };
        self.hint = format!(
            "{}: {min} … {max}{}",
            t("form.integer_range"),
            if optional {
                format!(". {}", t("form.empty_unlimited"))
            } else {
                String::new()
            }
        );
        self
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
    pub fn wildcard_reference(mut self) -> Self {
        self.wildcard_reference = true;
        self
    }
}
