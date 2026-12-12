//! The in-memory decision engine: the CLI's `--json` run over artifacts and a
//! policy that are already in memory.
//!
//! Nothing here reads a file, the environment or a clock, and nothing writes a
//! witness record, so the module builds without the `cli` feature and for
//! `wasm32-unknown-unknown`. Given the same artifact names, roles and bytes
//! and the same policy bytes, [`evaluate_bundle_json`] returns the bytes the
//! CLI prints for `assess <ARTIFACT>... [--bind ROLE=PATH]... --policy
//! <POLICY> --json` and its exit code.

use serde::Deserialize;

use crate::bundle::{self, ArtifactSource};
use crate::exit::AssessExit;
use crate::output::{self, AssessResult, RenderMode};
use crate::refusal::{RefusalCode, RefusalEnvelope};
use crate::{evaluate, policy};

/// One `assess.v0` JSON document and the exit code the CLI returns with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortableAssessment {
    /// 0 PROCEED or PROCEED_WITH_RISK, 1 ESCALATE, 2 refusal, 3 BLOCK.
    pub exit_code: u8,
    /// The decision or refusal envelope, pretty-printed with a trailing newline:
    /// the CLI's stdout.
    pub json: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactInput {
    path: String,
    #[serde(default)]
    role: Option<String>,
    text: String,
}

/// Evaluate an artifact bundle against a policy.
///
/// * `artifacts_json`: `[{"path": "...", "text": "<artifact JSON>", "role"?:
///   "..."}]`. `path` is the artifact's name in `epistemic_basis` (the path
///   the CLI would have been given), `text` its exact bytes, and `role` binds
///   it like `--bind ROLE=PATH`. Positional artifacts are listed before bound
///   ones, as on the CLI.
/// * `policy_yaml`: the policy file's bytes; its SHA-256 is the policy hash.
/// * `policy_path`: the name the CLI would have read the policy from. It
///   appears only in YAML parse refusals.
///
/// Refusals are returned as `assess.v0` refusal envelopes with exit code 2,
/// never as Rust errors. A request that is not a non-empty artifact list
/// refuses with `E_BAD_ARTIFACT`.
pub fn evaluate_bundle_json(
    artifacts_json: &str,
    policy_yaml: &[u8],
    policy_path: &str,
) -> PortableAssessment {
    let inputs = match read_artifacts(artifacts_json) {
        Ok(inputs) => inputs,
        Err(message) => return refusal(RefusalEnvelope::new(RefusalCode::BadArtifact, message)),
    };

    let loaded_policy = match policy::load_bytes(policy_yaml, policy_path) {
        Ok(loaded) => loaded,
        Err(error) => {
            return refusal(RefusalEnvelope::new(
                error.refusal_code(),
                error.to_string(),
            ));
        }
    };

    let sources = inputs
        .iter()
        .map(|input| ArtifactSource {
            name: &input.path,
            role: input.role.as_deref(),
            bytes: input.text.as_bytes(),
        })
        .collect::<Vec<_>>();
    let artifact_bundle = match bundle::from_sources(&sources) {
        Ok(bundle) => bundle,
        Err(error) => {
            let mut envelope = RefusalEnvelope::new(error.refusal_code(), error.to_string());
            if let Some(detail) = error.refusal_detail() {
                envelope = envelope.with_detail(detail);
            }
            if let Some(next_command) = error.refusal_next_command() {
                envelope = envelope.with_next_command(next_command);
            }
            return refusal(envelope);
        }
    };

    let decision = match evaluate::evaluate(&loaded_policy.policy, &artifact_bundle) {
        Ok(decision) => decision,
        Err(error) => {
            return refusal(RefusalEnvelope::new(
                error.refusal_code(),
                error.to_string(),
            ));
        }
    };

    let exit = AssessExit::from_decision_band(decision.decision_band);
    let assess_output = output::build_output(&decision, &artifact_bundle, &loaded_policy);
    assessment(exit, &AssessResult::Decision(assess_output))
}

fn read_artifacts(artifacts_json: &str) -> Result<Vec<ArtifactInput>, String> {
    let inputs: Vec<ArtifactInput> = serde_json::from_str(artifacts_json).map_err(|error| {
        format!("artifacts must be a JSON array of {{path, text, role?}} objects: {error}")
    })?;
    if inputs.is_empty() {
        return Err("at least one artifact is required".to_owned());
    }
    Ok(inputs)
}

fn refusal(envelope: RefusalEnvelope) -> PortableAssessment {
    assessment(AssessExit::Refusal, &AssessResult::Refusal(envelope))
}

fn assessment(exit: AssessExit, result: &AssessResult) -> PortableAssessment {
    let mut json = output::render(result, RenderMode::Json);
    if !json.ends_with('\n') {
        json.push('\n');
    }
    PortableAssessment {
        exit_code: exit.code(),
        json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const POLICY: &[u8] = include_bytes!("../fixtures/policies/loan_tape_monthly_v1.yaml");
    const SHAPE: &str = include_str!("../fixtures/artifacts/shape_compatible.json");
    const RVL: &str = include_str!("../fixtures/artifacts/rvl_real_change.json");
    const VERIFY: &str = include_str!("../fixtures/artifacts/verify_pass.json");

    fn artifacts(items: &[(&str, &str)]) -> String {
        Value::Array(
            items
                .iter()
                .map(|(path, text)| json!({"path": path, "text": text}))
                .collect(),
        )
        .to_string()
    }

    fn code(assessment: &PortableAssessment) -> String {
        let value: Value = serde_json::from_str(&assessment.json).expect("JSON");
        value["refusal"]["code"].as_str().unwrap_or("").to_owned()
    }

    #[test]
    fn a_complete_bundle_decides_and_the_policy_hash_is_of_the_bytes() {
        let out = evaluate_bundle_json(
            &artifacts(&[
                ("shape.json", SHAPE),
                ("rvl.json", RVL),
                ("verify.json", VERIFY),
            ]),
            POLICY,
            "policy.yaml",
        );
        let value: Value = serde_json::from_str(&out.json).expect("JSON");
        assert_eq!(value["tool"], "assess");
        assert_eq!(value["policy"]["sha256"], policy::policy_sha256(POLICY));
        assert!(value["refusal"].is_null(), "{value}");
        assert!(out.json.ends_with("}\n"));
        let band = value["decision_band"].as_str().expect("band");
        let expected = [
            ("PROCEED", 0),
            ("PROCEED_WITH_RISK", 0),
            ("ESCALATE", 1),
            ("BLOCK", 3),
        ]
        .into_iter()
        .find_map(|(name, code)| (name == band).then_some(code));
        assert_eq!(Some(out.exit_code), expected, "{band}");
    }

    #[test]
    fn a_missing_required_tool_refuses_with_incomplete_basis() {
        let out = evaluate_bundle_json(&artifacts(&[("shape.json", SHAPE)]), POLICY, "p.yaml");
        assert_eq!(out.exit_code, 2);
        assert_eq!(code(&out), "E_INCOMPLETE_BASIS");
    }

    #[test]
    fn bad_requests_artifacts_and_policies_refuse_with_their_codes() {
        for request in [
            "not JSON",
            "[]",
            r#"[{"path":"a.json"}]"#,
            r#"{"path":"a"}"#,
        ] {
            let out = evaluate_bundle_json(request, POLICY, "p.yaml");
            assert_eq!(
                (out.exit_code, code(&out)),
                (2, "E_BAD_ARTIFACT".to_owned()),
                "{request}"
            );
        }
        let out = evaluate_bundle_json(&artifacts(&[("x.json", "{")]), POLICY, "p.yaml");
        assert_eq!(code(&out), "E_BAD_ARTIFACT");
        let out = evaluate_bundle_json(
            &artifacts(&[("a.json", SHAPE), ("b.json", SHAPE)]),
            POLICY,
            "p.yaml",
        );
        assert_eq!(code(&out), "E_DUPLICATE_TOOL");
        let out = evaluate_bundle_json(&artifacts(&[("a.json", SHAPE)]), b"rules: [", "p.yaml");
        assert_eq!(code(&out), "E_BAD_POLICY");
        assert!(out.json.contains("path `p.yaml`"), "{}", out.json);
        let bad_role = json!([{"path": "a.json", "role": "Bad Role", "text": SHAPE}]).to_string();
        let out = evaluate_bundle_json(&bad_role, POLICY, "p.yaml");
        assert_eq!(code(&out), "E_BAD_ARTIFACT");
    }

    #[test]
    fn a_role_bound_artifact_carries_its_role_and_content_hash() {
        let roles_policy = b"schema_version: 1
policy_id: role-test
policy_version: 1
requires: [verify_ground]
roles:
  verify_ground: {tool: verify}
rules:
  - name: grounded
    default: true
    then: {decision_band: PROCEED}
";
        let request = json!([{"path": "ground.json", "role": "verify_ground", "text": VERIFY}]);
        let out = evaluate_bundle_json(&request.to_string(), roles_policy, "roles.yaml");
        let value: Value = serde_json::from_str(&out.json).expect("JSON");
        assert_eq!(
            (out.exit_code, value["decision_band"].as_str()),
            (0, Some("PROCEED")),
            "{value}"
        );
        let bound = &value["epistemic_basis"][0];
        assert_eq!(bound["role"], "verify_ground", "{value}");
        assert_eq!(bound["artifact"], "ground.json");
        assert_eq!(
            bound["content_hash"],
            policy::policy_sha256(VERIFY.as_bytes())
        );

        // A role the policy does not declare refuses, as `--bind` does.
        let undeclared = json!([{"path": "ground.json", "role": "other", "text": VERIFY}]);
        let out = evaluate_bundle_json(&undeclared.to_string(), roles_policy, "roles.yaml");
        assert_eq!(code(&out), "E_BAD_ARTIFACT");
    }

    #[test]
    fn the_same_inputs_give_the_same_bytes() {
        let request = artifacts(&[
            ("shape.json", SHAPE),
            ("rvl.json", RVL),
            ("verify.json", VERIFY),
        ]);
        let first = evaluate_bundle_json(&request, POLICY, "policy.yaml");
        assert_eq!(first, evaluate_bundle_json(&request, POLICY, "policy.yaml"));
    }
}
