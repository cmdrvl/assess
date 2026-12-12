//! `evaluate_bundle_json` against the real `assess` binary.
//!
//! Each case writes its artifacts and policy into a fresh directory, runs
//! `assess <ARTIFACT>... [--bind ROLE=PATH]... --policy <POLICY> --json
//! --no-witness` there, and asks the in-memory API the same question with the
//! same names and bytes. Stdout and the exit code must be identical, byte for
//! byte, across every decision band and the refusals a bundle or policy can
//! reach.

use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

use assess::evaluate_bundle_json;
use serde_json::{Value, json};

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn fixture(relative: &str) -> String {
    fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join(relative),
    )
    .unwrap_or_else(|error| panic!("{relative}: {error}"))
}

fn artifact(name: &str) -> String {
    fixture(&format!("artifacts/{name}"))
}

fn policy(name: &str) -> String {
    fixture(&format!("policies/{name}"))
}

struct Case {
    label: &'static str,
    /// (path, role, text). Positional artifacts first, as on the CLI.
    artifacts: Vec<(String, Option<&'static str>, String)>,
    policy: String,
}

fn positional(names: &[&str]) -> Vec<(String, Option<&'static str>, String)> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), None, artifact(name)))
        .collect()
}

/// Run both sides; return the CLI's exit code and stdout after checking that
/// the in-memory answer is identical.
fn assert_parity(case: &Case) -> (i32, Value) {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("assess-portable-parity-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    for (path, _, text) in &case.artifacts {
        fs::write(dir.join(path), text).expect("artifact");
    }
    fs::write(dir.join("policy.yaml"), &case.policy).expect("policy");

    let mut command = Command::new(env!("CARGO_BIN_EXE_assess"));
    command
        .current_dir(&dir)
        .env("HOME", &dir)
        .env("EPISTEMIC_WITNESS", dir.join("witness.jsonl"));
    for (path, role, _) in &case.artifacts {
        match role {
            None => {
                command.arg(path);
            }
            Some(role) => {
                command.arg("--bind").arg(format!("{role}={path}"));
            }
        }
    }
    let output = command
        .args(["--policy", "policy.yaml", "--json", "--no-witness"])
        .output()
        .expect("assess runs");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    let code = output.status.code().expect("exit code");

    let request = Value::Array(
        case.artifacts
            .iter()
            .map(|(path, role, text)| match role {
                None => json!({"path": path, "text": text}),
                Some(role) => json!({"path": path, "role": role, "text": text}),
            })
            .collect(),
    )
    .to_string();
    let portable = evaluate_bundle_json(&request, case.policy.as_bytes(), "policy.yaml");

    assert_eq!(
        portable.json,
        stdout,
        "{}: stdout differs (stderr: {})",
        case.label,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(i32::from(portable.exit_code), code, "{}", case.label);
    assert!(
        !dir.join("witness.jsonl").exists(),
        "{}: --no-witness wrote a witness record",
        case.label
    );
    fs::remove_dir_all(&dir).ok();
    (code, serde_json::from_str(&stdout).expect("JSON stdout"))
}

fn cases() -> Vec<Case> {
    let loan_tape = policy("loan_tape_monthly_v1.yaml");
    let claims = policy("claims_verifier_graam_v1.yaml");
    let mut cases = Vec::new();
    for (label, names) in [
        (
            "loan tape: compatible, real change, verify pass",
            &[
                "shape_compatible.json",
                "rvl_real_change.json",
                "verify_pass.json",
            ][..],
        ),
        (
            "loan tape: no real change",
            &[
                "shape_compatible.json",
                "rvl_no_real_change.json",
                "verify_pass.json",
            ],
        ),
        (
            "loan tape: shape incompatible",
            &[
                "shape_incompatible_partial.json",
                "rvl_real_change.json",
                "verify_pass.json",
            ],
        ),
        (
            "loan tape: rvl refusal, verify fail",
            &[
                "shape_compatible.json",
                "rvl_refusal_diffuse.json",
                "verify_fail.json",
            ],
        ),
        (
            "loan tape: rvl missingness refusal",
            &[
                "shape_compatible.json",
                "rvl_refusal_missingness_tolerable.json",
                "verify_pass.json",
            ],
        ),
        (
            "loan tape: verify fail",
            &[
                "shape_compatible.json",
                "rvl_real_change.json",
                "verify_fail.json",
            ],
        ),
        ("loan tape: incomplete basis", &["shape_compatible.json"]),
        (
            "loan tape: duplicate tool",
            &["shape_compatible.json", "shape_incompatible_partial.json"],
        ),
    ] {
        cases.push(Case {
            label,
            artifacts: positional(names),
            policy: loan_tape.clone(),
        });
    }
    for (label, names) in [
        (
            "claims: high benchmark",
            &[
                "benchmark_claims_high.json",
                "article_verify_pass.json",
                "decoding_claims_converged.json",
            ][..],
        ),
        (
            "claims: low benchmark",
            &[
                "benchmark_low.json",
                "article_verify_pass.json",
                "decoding_claims_converged.json",
            ],
        ),
    ] {
        cases.push(Case {
            label,
            artifacts: positional(names),
            policy: claims.clone(),
        });
    }
    cases.push(Case {
        label: "default-only policy",
        artifacts: positional(&["shape_compatible.json"]),
        policy: policy("minimal_default_only.yaml"),
    });

    let roles_policy = r#"
schema_version: 1
policy_id: role-test
policy_version: 1
requires: [verify_ground, verify_run]
roles:
  verify_ground: {tool: verify}
  verify_run: {tool: verify}
rules:
  - name: checks
    when:
      verify_ground: {outcome: PASS}
      verify_run: {outcome: FAIL}
    then: {decision_band: PROCEED}
  - name: otherwise
    default: true
    then: {decision_band: ESCALATE, risk_code: ROLE_MISMATCH}
"#;
    let ground = json!({"tool": "verify", "version": "verify.report.v1", "tool_version": "0.9.6", "outcome": "PASS"});
    let run = json!({"tool": "verify", "version": "verify.report.v1", "outcome": "FAIL", "tool_versions": {"verify": "0.9.7"}});
    cases.push(Case {
        label: "typed roles over two verify reports",
        artifacts: vec![
            (
                "ground.json".to_owned(),
                Some("verify_ground"),
                serde_json::to_string_pretty(&ground).unwrap(),
            ),
            (
                "run.json".to_owned(),
                Some("verify_run"),
                serde_json::to_string_pretty(&run).unwrap(),
            ),
        ],
        policy: roles_policy.to_owned(),
    });
    cases.push(Case {
        label: "typed roles: one role bound twice",
        artifacts: vec![
            (
                "ground.json".to_owned(),
                Some("verify_ground"),
                ground.to_string(),
            ),
            (
                "again.json".to_owned(),
                Some("verify_ground"),
                ground.to_string(),
            ),
        ],
        policy: roles_policy.to_owned(),
    });

    let mut bad = positional(&["shape_compatible.json", "rvl_real_change.json"]);
    bad.push(("verify.json".to_owned(), None, "{\"tool\": ".to_owned()));
    cases.push(Case {
        label: "artifact is not JSON",
        artifacts: bad,
        policy: loan_tape.clone(),
    });
    let mut constraints = positional(&["shape_compatible.json", "rvl_real_change.json"]);
    constraints.push((
        "constraints.json".to_owned(),
        None,
        json!({"tool": "verify", "version": "verify.constraint.v1"}).to_string(),
    ));
    cases.push(Case {
        label: "compiled verify constraints instead of a report",
        artifacts: constraints,
        policy: loan_tape.clone(),
    });
    cases.push(Case {
        label: "policy is not YAML",
        artifacts: positional(&["shape_compatible.json"]),
        policy: "rules: [\n  - name: x\n    then: {".to_owned(),
    });
    cases.push(Case {
        label: "policy schema_version 2",
        artifacts: positional(&["shape_compatible.json"]),
        policy: loan_tape.replacen("schema_version: 1", "schema_version: 2", 1),
    });
    cases
}

#[test]
fn in_memory_assessment_equals_cli_stdout_and_exit_code() {
    let mut bands = BTreeSet::new();
    let mut refusals = BTreeSet::new();
    for case in cases() {
        let (code, report) = assert_parity(&case);
        match report["refusal"]["code"].as_str() {
            Some(refusal) => {
                assert_eq!(code, 2, "{}", case.label);
                refusals.insert(refusal.to_owned());
            }
            None => {
                bands.insert(report["decision_band"].as_str().expect("band").to_owned());
            }
        }
    }
    // The comparison is not vacuous: every band and every bundle or policy
    // refusal the cases aim at occurs.
    assert_eq!(
        bands,
        ["BLOCK", "ESCALATE", "PROCEED", "PROCEED_WITH_RISK"]
            .map(str::to_owned)
            .into(),
    );
    for expected in [
        "E_BAD_ARTIFACT",
        "E_BAD_POLICY",
        "E_DUPLICATE_TOOL",
        "E_INCOMPLETE_BASIS",
    ] {
        assert!(
            refusals.contains(expected),
            "{expected} not reached: {refusals:?}"
        );
    }
}
