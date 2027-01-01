//! The model catalogue behind the picker.
//!
//! `spec/models.json` ships inside the binary so a fresh install offers the
//! local models this build was tested with. `~/.axo/models.json` (same shape)
//! is absorbed on top, which is how an operator adds a provider or repoints a
//! model without a rebuild. The model `axo` was started with is always offered,
//! even when the catalogue knows nothing about it.

use serde::{Deserialize, Serialize};

/// UTF-8 copy of `spec/models.json`, embedded at compile time.
pub const BUNDLED_CATALOG: &str = include_str!("../../../spec/models.json");

const fn default_context_window() -> usize {
    crate::tokens::DEFAULT_CONTEXT_WINDOW
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelEntry {
    /// Also the `model` field sent to the provider.
    pub id: String,
    pub label: String,
    pub base_url: String,
    #[serde(default = "default_context_window")]
    pub context_window: usize,
    #[serde(default)]
    pub note: String,
    /// Hugging Face repository, when the model is a GGUF this repo can serve.
    #[serde(default)]
    pub hf_repo: Option<String>,
    #[serde(default)]
    pub quant: Option<String>,
    /// Exact GGUF file name. Left out when the repo follows the
    /// `<base>-<quant>.gguf` convention, which is the usual case.
    #[serde(default)]
    pub hf_file: Option<String>,
    /// Weights run by `axo` itself: selection downloads the GGUF in the
    /// terminal and starts the in-process engine, with no server to run.
    #[serde(default)]
    pub local: bool,
    /// Env var that must hold a key before the model can answer.
    #[serde(default)]
    pub api_key_env: Option<String>,
    /// Small models also drown in the long system prompt.
    #[serde(default)]
    pub compact_prompt: bool,
    /// Small models drown in 60 schemas, so an entry can narrow the contract:
    /// `true` keeps every enabled tool, `false` sends none, and a list sends
    /// only those names.
    #[serde(default)]
    pub tools: ToolScope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolScope {
    All(bool),
    Only(Vec<String>),
}

impl Default for ToolScope {
    fn default() -> Self {
        ToolScope::All(true)
    }
}

impl ToolScope {
    /// `None` means "every tool the agent was built with".
    pub fn names(&self) -> Option<Vec<String>> {
        match self {
            ToolScope::All(true) => None,
            ToolScope::All(false) => Some(Vec::new()),
            ToolScope::Only(names) => Some(names.clone()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            ToolScope::All(true) => "semua tool".into(),
            ToolScope::All(false) => "tanpa tool".into(),
            ToolScope::Only(names) => format!("tool: {}", names.join(", ")),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelGroup {
    pub id: String,
    pub label: String,
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Catalog {
    pub groups: Vec<ModelGroup>,
}

impl Catalog {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    pub fn bundled() -> Self {
        Self::parse(BUNDLED_CATALOG).expect("embedded models.json is valid")
    }

    pub fn entries(&self) -> impl Iterator<Item = &ModelEntry> {
        self.groups.iter().flat_map(|group| group.models.iter())
    }

    pub fn find(&self, id: &str) -> Option<&ModelEntry> {
        self.entries().find(|entry| entry.id == id)
    }

    pub fn label_of(&self, id: &str) -> Option<&str> {
        self.find(id).map(|entry| entry.label.as_str())
    }

    /// Adds a model to an existing group, or opens a new group for it.
    pub fn insert(&mut self, group_id: &str, group_label: &str, entry: ModelEntry) {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            match group.models.iter_mut().find(|m| m.id == entry.id) {
                Some(existing) => *existing = entry,
                None => group.models.push(entry),
            }
            return;
        }
        self.groups.push(ModelGroup {
            id: group_id.to_string(),
            label: group_label.to_string(),
            models: vec![entry],
        });
    }

    /// Absorbs another catalogue: groups are matched by id, models by id, and
    /// the incoming entry wins.
    pub fn absorb(&mut self, other: Catalog) {
        for group in other.groups {
            for entry in group.models {
                self.insert(&group.id, &group.label, entry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_catalogue_offers_the_uncensored_model_in_its_own_group() {
        let catalog = Catalog::bundled();
        let group = catalog
            .groups
            .iter()
            .find(|group| group.id == "uncensored")
            .expect("the uncensored group exists");
        assert_eq!(group.models.len(), 2, "uncensored offers two local models");
        let dolphin = &group.models[0];
        assert_eq!(dolphin.id, "dolphin3.0-qwen2.5-0.5b");
        assert!(dolphin.local, "dolphin runs inside axo");
        assert_eq!(
            dolphin.hf_file.as_deref(),
            Some("Dolphin3.0-Qwen2.5-0.5B-Q4_K_M.gguf")
        );
        let lfm = &group.models[1];
        assert_eq!(lfm.id, "LFM2.5-350M-Uncensored-i1");
        assert_eq!(
            lfm.hf_repo.as_deref(),
            Some("mradermacher/LFM2.5-350M-Uncensored-i1-GGUF")
        );
        assert!(catalog.find("qwen2.5-7b-instruct").is_some());
    }

    #[test]
    fn a_user_catalogue_overrides_a_bundled_entry() {
        let mut catalog = Catalog::bundled();
        catalog.absorb(
            Catalog::parse(
                r#"{"groups":[{"id":"umum","label":"Model umum","models":[
                    {"id":"qwen2.5-7b-instruct","label":"Qwen (rumah)","base_url":"http://10.0.0.2:8080/v1"}]}]}"#,
            )
            .unwrap(),
        );
        let entry = catalog.find("qwen2.5-7b-instruct").unwrap();
        assert_eq!(entry.label, "Qwen (rumah)");
        assert_eq!(entry.base_url, "http://10.0.0.2:8080/v1");
        assert_eq!(
            catalog.groups[0].models.len(),
            1,
            "replaced, not duplicated"
        );
    }

    #[test]
    fn an_unknown_model_gets_its_own_slot() {
        let mut catalog = Catalog::bundled();
        catalog.insert(
            "aktif",
            "Dari AXO_MODEL",
            ModelEntry {
                id: "mistral-small".into(),
                label: "mistral-small".into(),
                base_url: "http://127.0.0.1:9000/v1".into(),
                context_window: 8192,
                note: String::new(),
                hf_repo: None,
                quant: None,
                hf_file: None,
                local: false,
                api_key_env: None,
                compact_prompt: false,
                tools: ToolScope::All(true),
            },
        );
        assert!(catalog.find("mistral-small").is_some());
        assert_eq!(catalog.groups.last().unwrap().id, "aktif");
    }
}
