use collections::HashSet;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum VsCodeInputDefinition {
    PromptString {
        id: String,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        default: Option<String>,
        #[serde(default)]
        password: bool,
    },
    PickString {
        id: String,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        default: Option<String>,
        options: Vec<PickStringOption>,
    },
}

impl VsCodeInputDefinition {
    pub fn id(&self) -> &str {
        match self {
            Self::PromptString { id, .. } | Self::PickString { id, .. } => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum PickStringOption {
    Plain(String),
    Labeled { label: String, value: String },
}

impl PickStringOption {
    pub fn label(&self) -> &str {
        match self {
            Self::Plain(value) => value,
            Self::Labeled { label, .. } => label,
        }
    }

    pub fn value(&self) -> &str {
        match self {
            Self::Plain(value) => value,
            Self::Labeled { value, .. } => value,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawInput {
    pub id: String,
    pub r#type: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub password: bool,
    #[serde(default)]
    pub options: Vec<PickStringOption>,
}

impl RawInput {
    pub fn into_definition(self) -> Option<VsCodeInputDefinition> {
        match self.r#type.as_str() {
            "promptString" => Some(VsCodeInputDefinition::PromptString {
                id: self.id,
                description: self.description,
                default: self.default,
                password: self.password,
            }),
            "pickString" => Some(VsCodeInputDefinition::PickString {
                id: self.id,
                description: self.description,
                default: self.default,
                options: self.options,
            }),
            "command" => {
                log::warn!(
                    "VS Code `type: command` input '{}' is unsupported in Zed; `${{input:{}}}` references will not be substituted",
                    self.id,
                    self.id
                );
                None
            }
            other => {
                log::warn!(
                    "Unknown VS Code input type '{}' for input '{}'",
                    other,
                    self.id
                );
                None
            }
        }
    }
}

pub fn referenced_input_ids(value: &serde_json::Value) -> HashSet<String> {
    let mut ids = HashSet::default();
    collect_referenced_input_ids(value, &mut ids);
    ids
}

fn collect_referenced_input_ids(value: &serde_json::Value, ids: &mut HashSet<String>) {
    match value {
        serde_json::Value::Object(object) => {
            for (key, value) in object {
                collect_referenced_input_ids_in_str(key, ids);
                collect_referenced_input_ids(value, ids);
            }
        }
        serde_json::Value::Array(array) => {
            for value in array {
                collect_referenced_input_ids(value, ids);
            }
        }
        serde_json::Value::String(string) => collect_referenced_input_ids_in_str(string, ids),
        _ => {}
    }
}

fn collect_referenced_input_ids_in_str(string: &str, ids: &mut HashSet<String>) {
    let mut rest = string;
    while let Some(start) = rest.find("${input:") {
        rest = &rest[start + "${input:".len()..];
        let Some(end) = rest.find('}') else {
            break;
        };
        let candidate = &rest[..end];
        if !candidate.is_empty()
            && candidate
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            ids.insert(candidate.to_owned());
        }
        rest = &rest[end + 1..];
    }
}

pub fn definitions_referenced_by(
    definitions: &[VsCodeInputDefinition],
    ids: &HashSet<String>,
) -> Vec<VsCodeInputDefinition> {
    definitions
        .iter()
        .filter(|definition| ids.contains(definition.id()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn referenced_input_ids_basic_match() {
        assert_eq!(
            referenced_input_ids(&json!("${input:foo}")),
            HashSet::from_iter(["foo".to_string()])
        );
    }

    #[test]
    fn referenced_input_ids_dedup() {
        assert_eq!(
            referenced_input_ids(&json!(["${input:foo}", "${input:foo}"])),
            HashSet::from_iter(["foo".to_string()])
        );
    }

    #[test]
    fn referenced_input_ids_recursion() {
        assert_eq!(
            referenced_input_ids(&json!({"a": [{"b": "${input:bar}"}]})),
            HashSet::from_iter(["bar".to_string()])
        );
    }

    #[test]
    fn referenced_input_ids_negative() {
        assert!(referenced_input_ids(&json!("${inputx:foo}")).is_empty());
        assert!(referenced_input_ids(&json!("${input:}")).is_empty());
        assert!(referenced_input_ids(&json!("$input:foo")).is_empty());
        assert!(referenced_input_ids(&json!("{{input:foo}}")).is_empty());
    }

    #[test]
    fn referenced_input_ids_charset() {
        assert_eq!(
            referenced_input_ids(&json!("${input:foo-bar_1} ${input:foo bar}")),
            HashSet::from_iter(["foo-bar_1".to_string()])
        );
    }

    #[test]
    fn raw_input_prompt_string_roundtrip() {
        let raw: RawInput = serde_json::from_value(json!({
            "id": "secret",
            "type": "promptString",
            "description": "Token",
            "default": "abc",
            "password": true
        }))
        .unwrap();
        assert_eq!(
            raw.into_definition(),
            Some(VsCodeInputDefinition::PromptString {
                id: "secret".to_string(),
                description: Some("Token".to_string()),
                default: Some("abc".to_string()),
                password: true,
            })
        );
    }

    #[test]
    fn raw_input_pick_string_string_options() {
        let raw: RawInput = serde_json::from_value(json!({
            "id": "env",
            "type": "pickString",
            "options": ["a", "b"]
        }))
        .unwrap();
        assert_eq!(
            raw.into_definition(),
            Some(VsCodeInputDefinition::PickString {
                id: "env".to_string(),
                description: None,
                default: None,
                options: vec![
                    PickStringOption::Plain("a".to_string()),
                    PickStringOption::Plain("b".to_string())
                ],
            })
        );
    }

    #[test]
    fn raw_input_pick_string_labeled_options() {
        let raw: RawInput = serde_json::from_value(json!({
            "id": "env",
            "type": "pickString",
            "options": [{"label": "x", "value": "y"}]
        }))
        .unwrap();
        assert_eq!(
            raw.into_definition(),
            Some(VsCodeInputDefinition::PickString {
                id: "env".to_string(),
                description: None,
                default: None,
                options: vec![PickStringOption::Labeled {
                    label: "x".to_string(),
                    value: "y".to_string()
                }],
            })
        );
    }

    #[test]
    fn raw_input_pick_string_mixed_options() {
        let raw: RawInput = serde_json::from_value(json!({
            "id": "env",
            "type": "pickString",
            "options": ["a", {"label": "x", "value": "y"}]
        }))
        .unwrap();
        assert_eq!(
            raw.into_definition(),
            Some(VsCodeInputDefinition::PickString {
                id: "env".to_string(),
                description: None,
                default: None,
                options: vec![
                    PickStringOption::Plain("a".to_string()),
                    PickStringOption::Labeled {
                        label: "x".to_string(),
                        value: "y".to_string()
                    }
                ],
            })
        );
    }

    #[test]
    fn raw_input_command_drops() {
        let raw: RawInput = serde_json::from_value(json!({
            "id": "cmd",
            "type": "command"
        }))
        .unwrap();
        assert_eq!(raw.into_definition(), None);
    }

    #[test]
    fn raw_input_unknown_type_drops() {
        let raw: RawInput = serde_json::from_value(json!({
            "id": "cmd",
            "type": "nonsense"
        }))
        .unwrap();
        assert_eq!(raw.into_definition(), None);
    }
}
