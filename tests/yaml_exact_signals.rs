use std::process::Command;

mod support;

use serde_json::Value;
use support::TempWorkspace;

fn run_assess(workspace: &TempWorkspace, artifact: &str, policy: &str) -> std::process::Output {
    let artifact_path = workspace
        .write("artifact.json", artifact)
        .expect("artifact writes");
    let policy_path = workspace
        .write("policy.yaml", policy)
        .expect("policy writes");
    Command::new(env!("CARGO_BIN_EXE_assess"))
        .arg(artifact_path)
        .arg("--policy")
        .arg(policy_path)
        .arg("--json")
        .arg("--no-witness")
        .output()
        .expect("assess child should start")
}

fn policy_for(token: &str) -> String {
    format!(
        r#"schema_version: 1
policy_id: yaml-exact.v0
policy_version: 1
requires: [verify]
rules:
  - name: match
    when:
      verify:
        signals:
          value: {token}
    then:
      decision_band: PROCEED
  - name: default_block
    default: true
    then:
      decision_band: BLOCK
      risk_code: UNHANDLED_CONDITION
"#
    )
}

#[test]
fn yaml_numeric_spellings_released_as_numbers_remain_exact() {
    let workspace = TempWorkspace::new("yaml-exact-spellings").expect("workspace creates");
    let cases = [
        ("+9007199254740992.2", "9007199254740992.2"),
        (".9007199254740992", "0.9007199254740992"),
        ("0x20000000000001", "9007199254740993"),
        ("0o100000000000000001", "2251799813685249"),
    ];
    for (token, artifact_value) in cases {
        let output = run_assess(
            &workspace,
            &format!(
                r#"{{"tool":"verify","version":"verify.report.v1","policy_signals":{{"value":{artifact_value}}}}}"#
            ),
            &policy_for(token),
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{token}: stderr={:?} stdout={:?}",
            output.stderr,
            output.stdout
        );
        let json: Value = serde_json::from_slice(&output.stdout).expect("output JSON");
        assert_eq!(json["matched_rule"], "match", "{token}");
    }
}

#[test]
fn yaml_numeric_spellings_released_as_non_numbers_stay_non_matching() {
    let workspace = TempWorkspace::new("yaml-non-number-spellings").expect("workspace creates");
    let cases = [
        ("1_000", "1000"),
        (".inf", "1"),
        (".nan", "1"),
        ("012", "12"),
    ];
    for (token, artifact_value) in cases {
        let output = run_assess(
            &workspace,
            &format!(
                r#"{{"tool":"verify","version":"verify.report.v1","policy_signals":{{"value":{artifact_value}}}}}"#
            ),
            &policy_for(token),
        );
        assert_eq!(
            output.status.code(),
            Some(3),
            "{token}: {:?}",
            output.stderr
        );
        let json: Value = serde_json::from_slice(&output.stdout).expect("output JSON");
        assert_eq!(json["matched_rule"], "default_block", "{token}");
    }
}

#[test]
fn yaml_structure_ambiguities_are_typed_policy_refusals() {
    let workspace = TempWorkspace::new("yaml-exact-structure-errors").expect("workspace creates");
    let artifact = r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":1}}"#;
    let policies = [
        (
            "alias",
            r#"schema_version: 1
policy_id: alias.v0
policy_version: 1
requires: [verify]
default_value: &v 1
rules:
  - name: match
    when: {verify: {signals: {value: *v}}}
    then: {decision_band: PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK}
"#,
        ),
        (
            "duplicate-key",
            r#"schema_version: 1
policy_id: duplicate.v0
policy_version: 1
requires: [verify]
rules:
  - name: match
    when:
      verify:
        signals:
          value: 1
          value: 2
    then: {decision_band: PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK}
"#,
        ),
        (
            "multiple-documents",
            r#"schema_version: 1
policy_id: documents.v0
policy_version: 1
requires: [verify]
rules:
  - name: default_block
    default: true
    then: {decision_band: BLOCK}
---
schema_version: 1
policy_id: second.v0
policy_version: 1
requires: [verify]
rules: []
"#,
        ),
        (
            "tag",
            r#"schema_version: 1
policy_id: tag.v0
policy_version: 1
requires: [verify]
rules:
  - name: match
    when: {verify: {signals: {value: !exact 1}}}
    then: {decision_band: PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK}
"#,
        ),
    ];

    for (name, policy) in policies {
        let output = run_assess(&workspace, artifact, policy);
        assert_eq!(output.status.code(), Some(2), "{name}: {:?}", output.stderr);
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("E_BAD_POLICY"),
            "{name}: {:?}",
            output.stdout
        );
    }
}
