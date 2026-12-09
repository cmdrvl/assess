use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::signal::SignalValue;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactReport {
    #[serde(default)]
    pub tool: Option<String>,
    pub version: String,
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub refusal: Option<ArtifactRefusal>,
    #[serde(default)]
    pub policy_signals: BTreeMap<String, SignalValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRefusal {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactBasisEntry {
    pub artifact: String,
    pub tool: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_version: Option<String>,
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub policy_signals: BTreeMap<String, SignalValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<ArtifactRefusal>,
}

impl ArtifactBasisEntry {
    pub fn binding_key(&self) -> &str {
        self.role.as_deref().unwrap_or(&self.tool)
    }
}
