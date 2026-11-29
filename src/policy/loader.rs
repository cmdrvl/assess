use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use crate::paths;
use crate::signal::SignalValue;

use super::{PolicyError, PolicyFile, validate};

pub const RESOLUTION_ORDER: [&str; 3] = [
    "ASSESS_POLICY_PATH",
    "builtin-policies",
    "~/.cmdrvl/config/assess/policies/",
];

const BUILTIN_POLICIES: [BuiltinPolicy; 2] = [
    BuiltinPolicy {
        id: "loan_tape.monthly.v1",
        bytes: include_bytes!("../../fixtures/policies/loan_tape_monthly_v1.yaml"),
    },
    BuiltinPolicy {
        id: "default.v0",
        bytes: include_bytes!("../../fixtures/policies/minimal_default_only.yaml"),
    },
];

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedPolicy {
    pub policy: PolicyFile,
    pub sha256: String,
    pub source: PolicySource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicySource {
    Path(PathBuf),
    SearchPath(PathBuf),
    Builtin(&'static str),
    UserDir(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PolicySearchPaths {
    pub env_paths: Vec<PathBuf>,
    pub home_dir: Option<PathBuf>,
}

impl PolicySearchPaths {
    pub fn new(env_paths: Vec<PathBuf>, home_dir: Option<PathBuf>) -> Self {
        Self {
            env_paths,
            home_dir,
        }
    }

    pub fn from_process() -> Self {
        let env_paths = env::var_os("ASSESS_POLICY_PATH")
            .map(|paths| env::split_paths(&paths).collect())
            .unwrap_or_default();
        let home_dir = paths::home_dir_from_process();

        Self {
            env_paths,
            home_dir,
        }
    }

    pub fn user_policy_dir(&self) -> Option<PathBuf> {
        self.home_dir
            .as_ref()
            .map(|home_dir| paths::canonical_policy_dir_from_home(home_dir))
    }
}

#[derive(Debug, Clone, Copy)]
struct BuiltinPolicy {
    id: &'static str,
    bytes: &'static [u8],
}

#[derive(Debug, Clone, Copy)]
enum CandidateSource {
    SearchPath,
    UserDir,
}

pub fn resolution_order() -> &'static [&'static str; 3] {
    &RESOLUTION_ORDER
}

pub fn load_path(path: impl AsRef<Path>) -> Result<LoadedPolicy, PolicyError> {
    let path = path.as_ref();
    let bytes = fs::read(path).map_err(|source| PolicyError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    parse_loaded_policy(
        &bytes,
        format!("path `{}`", path.display()),
        PolicySource::Path(path.to_path_buf()),
    )
}

pub fn load_policy_id(id: &str) -> Result<LoadedPolicy, PolicyError> {
    paths::ensure_policy_dir_migrated().map_err(|source| PolicyError::Io {
        path: paths::canonical_policy_dir(),
        source,
    })?;
    let search_paths = PolicySearchPaths::from_process();
    load_policy_id_with(id, &search_paths)
}

pub fn load_policy_id_with(
    id: &str,
    search_paths: &PolicySearchPaths,
) -> Result<LoadedPolicy, PolicyError> {
    if let Some(loaded) = find_in_dirs(id, &search_paths.env_paths, CandidateSource::SearchPath)? {
        return Ok(loaded);
    }

    if let Some(loaded) = find_builtin(id)? {
        return Ok(loaded);
    }

    if let Some(user_dir) = search_paths.user_policy_dir()
        && let Some(loaded) = find_in_dirs(id, &[user_dir], CandidateSource::UserDir)?
    {
        return Ok(loaded);
    }

    Err(PolicyError::NotFound { id: id.to_owned() })
}

pub fn policy_sha256(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

fn find_in_dirs(
    id: &str,
    directories: &[PathBuf],
    source: CandidateSource,
) -> Result<Option<LoadedPolicy>, PolicyError> {
    for directory in directories {
        let candidates = yaml_candidates(directory)?;
        for candidate in candidates {
            let bytes = fs::read(&candidate).map_err(|source_error| PolicyError::Io {
                path: candidate.clone(),
                source: source_error,
            })?;
            let loaded = parse_loaded_policy(
                &bytes,
                format!("path `{}`", candidate.display()),
                match source {
                    CandidateSource::SearchPath => PolicySource::SearchPath(candidate.clone()),
                    CandidateSource::UserDir => PolicySource::UserDir(candidate.clone()),
                },
            )?;
            if loaded.policy.policy_id == id {
                return Ok(Some(loaded));
            }
        }
    }

    Ok(None)
}

fn find_builtin(id: &str) -> Result<Option<LoadedPolicy>, PolicyError> {
    for builtin in BUILTIN_POLICIES {
        if builtin.id == id {
            return parse_loaded_policy(
                builtin.bytes,
                format!("builtin policy `{}`", builtin.id),
                PolicySource::Builtin(builtin.id),
            )
            .map(Some);
        }
    }

    Ok(None)
}

fn parse_loaded_policy(
    bytes: &[u8],
    location: String,
    source: PolicySource,
) -> Result<LoadedPolicy, PolicyError> {
    let mut policy: PolicyFile =
        serde_yaml::from_slice(bytes).map_err(|source_error| PolicyError::YamlParse {
            location,
            source: source_error,
        })?;
    attach_exact_signal_values(&mut policy, bytes)?;
    validate(&policy)?;

    Ok(LoadedPolicy {
        policy,
        sha256: policy_sha256(bytes),
        source,
    })
}

fn attach_exact_signal_values(policy: &mut PolicyFile, bytes: &[u8]) -> Result<(), PolicyError> {
    let source = String::from_utf8_lossy(bytes);
    let mut current_rule: Option<String> = None;
    let mut when_indent = None;
    let mut current_tool: Option<String> = None;
    let mut signals_indent = None;

    for line in source.lines() {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let trimmed = line.trim();

        if let Some(name) = trimmed.strip_prefix("- name:") {
            current_rule = Some(yaml_scalar(name));
            when_indent = None;
            current_tool = None;
            signals_indent = None;
            continue;
        }

        if trimmed == "when:" {
            when_indent = Some(indent);
            current_tool = None;
            signals_indent = None;
            continue;
        }

        let Some(active_when_indent) = when_indent else {
            continue;
        };
        if indent <= active_when_indent {
            current_tool = None;
            signals_indent = None;
            continue;
        }

        if let Some(active_signals_indent) = signals_indent
            && indent <= active_signals_indent
        {
            signals_indent = None;
        }

        if let Some(value) = trimmed.strip_prefix("signals:") {
            let value = value.trim();
            if value.is_empty() {
                if current_tool.is_some() {
                    signals_indent = Some(indent);
                }
            } else if let Some(tool_name) = current_tool.as_deref()
                && let Some(entries) = flow_map_entries(value)
            {
                for (key, value) in entries {
                    attach_exact_signal_value(
                        policy,
                        current_rule.as_deref(),
                        Some(tool_name),
                        &key,
                        &value,
                    )?;
                }
            }
            continue;
        }

        if signals_indent.is_none()
            && trimmed.ends_with(':')
            && !trimmed.starts_with('-')
            && indent > active_when_indent
        {
            current_tool = Some(yaml_scalar(&trimmed[..trimmed.len() - 1]));
            continue;
        }

        let Some(active_signals_indent) = signals_indent else {
            continue;
        };
        if indent <= active_signals_indent {
            continue;
        }

        let Some((raw_key, raw_value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = yaml_scalar(raw_key);
        let value = raw_value.split('#').next().unwrap_or_default().trim();
        if value.is_empty() || value.starts_with('[') || value.starts_with('{') {
            continue;
        }

        attach_exact_signal_value(
            policy,
            current_rule.as_deref(),
            current_tool.as_deref(),
            &key,
            value,
        )?;
    }

    Ok(())
}

fn attach_exact_signal_value(
    policy: &mut PolicyFile,
    rule_name: Option<&str>,
    tool_name: Option<&str>,
    key: &str,
    value: &str,
) -> Result<(), PolicyError> {
    let Some(rule_name) = rule_name else {
        return Ok(());
    };
    let Some(tool_name) = tool_name else {
        return Ok(());
    };
    let Some(rule) = policy.rules.iter_mut().find(|rule| rule.name == rule_name) else {
        return Ok(());
    };
    let Some(matcher) = rule.when.as_mut().and_then(|when| when.get_mut(tool_name)) else {
        return Ok(());
    };
    if !matcher.signals.contains_key(key) && !looks_like_json_number(value) {
        return Ok(());
    }

    match SignalValue::from_number_token(value) {
        Ok(exact) => {
            matcher.exact_signals.insert(key.to_owned(), exact);
        }
        Err(error) if looks_like_json_number(value) => {
            return Err(PolicyError::SchemaViolation(format!(
                "policy signal `{tool_name}.{key}` has an unsupported exact number: {error}"
            )));
        }
        Err(_) => {}
    }
    Ok(())
}

fn flow_map_entries(value: &str) -> Option<Vec<(String, String)>> {
    if !value.starts_with('{') || !value.ends_with('}') {
        return None;
    }
    split_flow(value[1..value.len() - 1].trim(), ',')
        .into_iter()
        .filter_map(|entry| {
            let (key, value) = split_flow_once(entry, ':')?;
            Some((yaml_scalar(key), value.trim().to_owned()))
        })
        .collect::<Vec<_>>()
        .into()
}

fn split_flow(value: &str, delimiter: char) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;

    for (index, character) in value.char_indices() {
        if let Some(active_quote) = quote {
            if active_quote == '"' && character == '\\' && !escaped {
                escaped = true;
                continue;
            }
            if character == active_quote && !escaped {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            _ if character == delimiter && depth == 0 => {
                pieces.push(value[start..index].trim());
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    pieces.push(value[start..].trim());
    pieces
}

fn split_flow_once(value: &str, delimiter: char) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;

    for (index, character) in value.char_indices() {
        if let Some(active_quote) = quote {
            if active_quote == '"' && character == '\\' && !escaped {
                escaped = true;
                continue;
            }
            if character == active_quote && !escaped {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            _ if character == delimiter && depth == 0 => {
                return Some((
                    value[..index].trim(),
                    value[index + character.len_utf8()..].trim(),
                ));
            }
            _ => {}
        }
    }
    None
}

fn yaml_scalar(value: &str) -> String {
    value.trim().trim_matches(['\"', '\'']).to_owned()
}

fn looks_like_json_number(value: &str) -> bool {
    !value.is_empty()
        && value.chars().any(|ch| ch.is_ascii_digit())
        && value
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.' | 'e' | 'E'))
}

fn yaml_candidates(directory: &Path) -> Result<Vec<PathBuf>, PolicyError> {
    let mut candidates = Vec::new();
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(candidates),
        Err(source) => {
            return Err(PolicyError::Io {
                path: directory.to_path_buf(),
                source,
            });
        }
    };

    for entry in entries {
        let entry = entry.map_err(|source| PolicyError::Io {
            path: directory.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("yaml" | "yml")
        ) {
            candidates.push(path);
        }
    }

    candidates.sort();
    Ok(candidates)
}
