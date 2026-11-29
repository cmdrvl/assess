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
fn quoted_out_of_f64_range_policy_value_remains_a_string() {
    let workspace = TempWorkspace::new("yaml-quoted-1e400").expect("workspace creates");
    let output = run_assess(
        &workspace,
        r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":"1e400"}}"#,
        &policy_for(r#""1e400""#),
    );
    assert_eq!(output.status.code(), Some(0), "{:?}", output.stderr);
    let json: Value = serde_json::from_slice(&output.stdout).expect("output JSON");
    assert_eq!(json["matched_rule"], "match");
}

#[test]
fn yaml_aliases_and_core_tags_keep_serde_yaml_behavior() {
    let workspace = TempWorkspace::new("yaml-exact-aliases-tags").expect("workspace creates");
    let cases = [
        (
            "scalar_alias",
            r#"schema_version: 1
policy_id: alias.v0
policy_version: 1
requires: [verify]
anchor: &value 9007199254740992.2
rules:
  - name: match
    when: {verify: {signals: {value: *value}}}
    then: {decision_band: PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}
"#,
            r#"{"value":9007199254740992.2}"#,
        ),
        (
            "then_alias",
            r#"schema_version: 1
policy_id: then-alias.v0
policy_version: 1
requires: [verify]
then_template: &then {decision_band: PROCEED}
rules:
  - name: match
    when: {verify: {signals: {value: 9007199254740992.2}}}
    then: *then
  - name: default_block
    default: true
    then: {decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}
"#,
            r#"{"value":9007199254740992.2}"#,
        ),
        (
            "string_alias",
            r#"schema_version: 1
policy_id: string-alias.v0
policy_version: 1
requires: [verify]
text: &text "9007199254740992.2"
rules:
  - name: match
    when: {verify: {signals: {value: *text}}}
    then: {decision_band: PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}
"#,
            r#"{"value":"9007199254740992.2"}"#,
        ),
        (
            "core_tags",
            r#"schema_version: 1
policy_id: core-tags.v0
policy_version: 1
requires: [verify]
rules:
  - name: !!str match
    when: {verify: {signals: {value: !!str 5}}}
    then: {decision_band: !!str PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}
"#,
            r#"{"value":"5"}"#,
        ),
    ];

    for (name, policy, artifact_signal) in cases {
        let output = run_assess(
            &workspace,
            &format!(
                r#"{{"tool":"verify","version":"verify.report.v1","policy_signals":{artifact_signal}}}"#
            ),
            policy,
        );
        assert_eq!(output.status.code(), Some(0), "{name}: {:?}", output.stderr);
        let json: Value = serde_json::from_slice(&output.stdout).expect("output JSON");
        assert_eq!(json["matched_rule"], "match", "{name}");
    }
}

#[test]
fn yaml_duplicate_keys_and_multiple_documents_are_typed_policy_refusals() {
    let workspace = TempWorkspace::new("yaml-exact-structure-errors").expect("workspace creates");
    let artifact = r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":1}}"#;
    let policies = [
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

#[test]
fn yaml_recursive_and_expanding_aliases_are_typed_policy_refusals() {
    let workspace = TempWorkspace::new("yaml-alias-safety").expect("workspace creates");
    let artifact = r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":1}}"#;
    let recursive = r#"schema_version: 1
policy_id: recursive-alias.v0
policy_version: 1
requires: [verify]
cycle: &cycle [*cycle]
rules:
  - name: match
    when: {verify: {signals: {value: 1}}}
    then: {decision_band: PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}
"#;
    let recursive_output = run_assess(&workspace, artifact, recursive);
    assert_eq!(recursive_output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&recursive_output.stdout).contains("E_BAD_POLICY"));

    let aliases = std::iter::repeat_n("*one", 1025)
        .collect::<Vec<_>>()
        .join(", ");
    let expansion = format!(
        "schema_version: 1\npolicy_id: expansion-alias.v0\npolicy_version: 1\nrequires: [verify]\none: &one 1\nmany: [{aliases}]\nrules:\n  - name: match\n    when: {{verify: {{signals: {{value: 1}}}}}}\n    then: {{decision_band: PROCEED}}\n  - name: default_block\n    default: true\n    then: {{decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}}\n"
    );
    let expansion_output = run_assess(&workspace, artifact, &expansion);
    assert_eq!(expansion_output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&expansion_output.stdout).contains("E_BAD_POLICY"));
}

#[test]
fn yaml_alias_expanded_size_bomb_is_refused_before_cloning() {
    let workspace = TempWorkspace::new("yaml-alias-expanded-size-bomb").expect("workspace creates");
    let artifact = r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":0}}"#;
    let big = std::iter::repeat_n("0", 20_000)
        .collect::<Vec<_>>()
        .join(", ");
    let aliases = std::iter::repeat_n("*big", 1_000)
        .collect::<Vec<_>>()
        .join(", ");
    let policy = format!(
        "schema_version: 1\npolicy_id: expanded-size-bomb.v0\npolicy_version: 1\nrequires: [verify]\nrules:\n  - name: match\n    when:\n      verify:\n        signals:\n          value: [&big [{big}], {aliases}]\n    then: {{decision_band: PROCEED}}\n  - name: default_block\n    default: true\n    then: {{decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}}\n"
    );
    let output = run_assess(&workspace, artifact, &policy);
    assert_eq!(output.status.code(), Some(2), "stderr: {:?}", output.stderr);
    assert!(String::from_utf8_lossy(&output.stdout).contains("E_BAD_POLICY"));
}

fn large_policy_signal(sequence: &str) -> String {
    format!(
        "schema_version: 1\npolicy_id: large-signal.v0\npolicy_version: 1\nrequires: [verify]\nrules:\n  - name: match\n    when:\n      verify:\n        signals:\n          value: {sequence}\n    then: {{decision_band: PROCEED}}\n  - name: default_block\n    default: true\n    then: {{decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}}\n"
    )
}

fn repeated_yaml_values(count: usize, value: &str) -> String {
    std::iter::repeat_n(value, count)
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn nested_anchors_without_aliases_are_not_cloned_or_refused() {
    let workspace = TempWorkspace::new("yaml-nested-anchors-no-alias").expect("workspace creates");
    let values = repeated_yaml_values(100_000, "false");
    let mut nested = format!("[{values}]");
    for anchor in (0..120).rev() {
        nested = format!("&anchor{anchor} [{nested}]");
    }
    let output = run_assess(
        &workspace,
        r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":0}}"#,
        &large_policy_signal(&nested),
    );
    assert_eq!(output.status.code(), Some(3), "stderr: {:?}", output.stderr);
    let json: Value = serde_json::from_slice(&output.stdout).expect("output JSON");
    assert_eq!(json["matched_rule"], "default_block");
}

#[test]
fn large_signal_without_aliases_is_not_limited_as_expansion() {
    let workspace = TempWorkspace::new("yaml-large-no-alias").expect("workspace creates");
    let values = repeated_yaml_values(120_000, "false");
    let output = run_assess(
        &workspace,
        r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":0}}"#,
        &large_policy_signal(&format!("[{values}]")),
    );
    assert_eq!(output.status.code(), Some(3), "stderr: {:?}", output.stderr);
    let json: Value = serde_json::from_slice(&output.stdout).expect("output JSON");
    assert_eq!(json["matched_rule"], "default_block");
}

#[test]
fn yaml_reused_and_moderately_large_aliases_still_match() {
    let workspace = TempWorkspace::new("yaml-alias-legitimate-size").expect("workspace creates");
    let reused = run_assess(
        &workspace,
        r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":[1,1,1,1]}}"#,
        r#"schema_version: 1
policy_id: reused-alias.v0
policy_version: 1
requires: [verify]
one: &one 1
rules:
  - name: match
    when: {verify: {signals: {value: [*one, *one, *one, *one]}}}
    then: {decision_band: PROCEED}
  - name: default_block
    default: true
    then: {decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}
"#,
    );
    assert_eq!(reused.status.code(), Some(0), "stderr: {:?}", reused.stderr);

    let values = (0..256).map(|value| value.to_string()).collect::<Vec<_>>();
    let values_text = values.join(", ");
    let artifact = format!(
        r#"{{"tool":"verify","version":"verify.report.v1","policy_signals":{{"value":[{}]}}}}"#,
        values_text
    );
    let policy = format!(
        "schema_version: 1\npolicy_id: moderate-alias.v0\npolicy_version: 1\nrequires: [verify]\nmoderate: &moderate [{values_text}]\nrules:\n  - name: match\n    when: {{verify: {{signals: {{value: *moderate}}}}}}\n    then: {{decision_band: PROCEED}}\n  - name: default_block\n    default: true\n    then: {{decision_band: BLOCK, risk_code: UNHANDLED_CONDITION}}\n"
    );
    let moderate = run_assess(&workspace, &artifact, &policy);
    assert_eq!(
        moderate.status.code(),
        Some(0),
        "stderr: {:?}",
        moderate.stderr
    );
}
