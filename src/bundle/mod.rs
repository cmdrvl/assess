pub mod artifact;
pub mod derive;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::refusal::RefusalCode;

pub use artifact::{ArtifactBasisEntry, ArtifactRefusal, ArtifactReport};

#[derive(Debug, Clone, PartialEq)]
pub struct ArtifactBundle {
    basis: Vec<ArtifactBasisEntry>,
    reports: BTreeMap<String, ArtifactReport>,
}

impl ArtifactBundle {
    pub fn basis(&self) -> &[ArtifactBasisEntry] {
        &self.basis
    }

    pub fn observed_tools(&self) -> Vec<String> {
        self.reports.keys().cloned().collect()
    }

    pub fn get(&self, canonical_tool: &str) -> Option<&ArtifactReport> {
        self.reports.get(canonical_tool)
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BundleError {
    #[error("invalid artifact {path}: {message}")]
    BadArtifact { path: String, message: String },
    #[error(
        "invalid artifact {path}: assess expects verify.report.v1 evidence, not compiled constraints {version}"
    )]
    VerifyConstraintsArtifact { path: String, version: String },
    #[error("duplicate canonical tool `{tool}` for artifacts {first} and {second}")]
    DuplicateTool {
        tool: String,
        first: String,
        second: String,
    },
}

impl BundleError {
    pub const fn refusal_code(&self) -> RefusalCode {
        match self {
            Self::BadArtifact { .. } | Self::VerifyConstraintsArtifact { .. } => {
                RefusalCode::BadArtifact
            }
            Self::DuplicateTool { .. } => RefusalCode::DuplicateTool,
        }
    }

    pub fn refusal_detail(&self) -> Option<Value> {
        match self {
            Self::VerifyConstraintsArtifact { path, version } => Some(json!({
                "artifact": path,
                "received_version": version,
                "expected_version": "verify.report.v1",
            })),
            _ => None,
        }
    }

    pub fn refusal_next_command(&self) -> Option<String> {
        match self {
            Self::VerifyConstraintsArtifact { path, .. } => Some(format!(
                "verify run {} --bind <NAME=PATH> --json > verify.report.json && assess <ARTIFACT>... verify.report.json --policy <PATH>",
                shell_quote(path)
            )),
            _ => None,
        }
    }
}

pub fn load(paths: &[PathBuf]) -> Result<ArtifactBundle, BundleError> {
    load_with_roles(paths, &[])
}

pub fn load_with_roles(
    paths: &[PathBuf],
    bindings: &[String],
) -> Result<ArtifactBundle, BundleError> {
    let explicit = bindings
        .iter()
        .map(|binding| {
            let (role, path) = binding
                .split_once('=')
                .filter(|(role, path)| derive::is_valid_tool_name(role) && !path.is_empty())
                .ok_or_else(|| BundleError::BadArtifact {
                    path: binding.clone(),
                    message: "expected --bind ROLE=PATH with a lowercase role name".to_owned(),
                })?;
            Ok((Some(role), Path::new(path)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut basis = Vec::with_capacity(paths.len() + bindings.len());
    let mut reports = BTreeMap::new();
    let mut first_seen = BTreeMap::new();

    for (role, path) in paths
        .iter()
        .map(|path| (None, path.as_path()))
        .chain(explicit)
    {
        let artifact = load_one(path, role.is_some())?;
        let artifact_name = path.display().to_string();
        let key = role.unwrap_or(&artifact.canonical_tool).to_owned();

        if let Some(existing) = first_seen.insert(key.clone(), artifact_name.clone()) {
            if role.is_some() {
                return Err(BundleError::BadArtifact {
                    path: artifact_name,
                    message: format!(
                        "duplicate artifact role `{key}` already supplied by {existing}"
                    ),
                });
            }
            return Err(BundleError::DuplicateTool {
                tool: artifact.canonical_tool,
                first: existing,
                second: artifact_name,
            });
        }

        basis.push(ArtifactBasisEntry {
            artifact: artifact_name,
            tool: artifact.canonical_tool.clone(),
            version: artifact.report.version.clone(),
            role: role.map(str::to_owned),
            content_hash: artifact.content_hash,
            tool_version: artifact.tool_version,
            outcome: artifact.report.outcome.clone(),
            policy_signals: artifact.report.policy_signals.clone(),
            refusal: artifact.report.refusal.clone(),
        });
        reports.insert(key, artifact.report);
    }

    basis.sort_by(|left, right| {
        left.tool
            .cmp(&right.tool)
            .then_with(|| left.artifact.cmp(&right.artifact))
    });

    Ok(ArtifactBundle { basis, reports })
}

struct LoadedArtifact {
    canonical_tool: String,
    report: ArtifactReport,
    content_hash: Option<String>,
    tool_version: Option<String>,
}

fn load_one(path: &Path, describe_role: bool) -> Result<LoadedArtifact, BundleError> {
    let raw = fs::read(path).map_err(|error| BundleError::BadArtifact {
        path: path.display().to_string(),
        message: format!("failed to read artifact: {error}"),
    })?;

    let report: ArtifactReport =
        serde_json::from_slice(&raw).map_err(|error| BundleError::BadArtifact {
            path: path.display().to_string(),
            message: format!("failed to parse artifact JSON: {error}"),
        })?;

    if is_verify_constraints_version(&report.version) {
        return Err(BundleError::VerifyConstraintsArtifact {
            path: path.display().to_string(),
            version: report.version,
        });
    }

    let canonical_tool = derive::canonical_tool(report.tool.as_deref(), &report.version)
        .ok_or_else(|| BundleError::BadArtifact {
            path: path.display().to_string(),
            message: format!(
                "cannot derive canonical tool from tool={:?} version={}",
                report.tool, report.version
            ),
        })?;
    let tool_version = describe_role
        .then(|| {
            let mut metadata: RoleMetadata = serde_json::from_slice(&raw).unwrap_or_default();
            metadata
                .tool_version
                .or_else(|| metadata.tool_versions.remove(&canonical_tool))
        })
        .flatten();

    Ok(LoadedArtifact {
        canonical_tool,
        report,
        content_hash: describe_role.then(|| format!("sha256:{:x}", Sha256::digest(&raw))),
        tool_version,
    })
}

#[derive(Default, serde::Deserialize)]
struct RoleMetadata {
    tool_version: Option<String>,
    #[serde(default)]
    tool_versions: BTreeMap<String, String>,
}

fn is_verify_constraints_version(version: &str) -> bool {
    version
        .strip_prefix("verify.constraint.v")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_digit()))
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
