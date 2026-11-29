use std::process::Command;

mod support;

use serde_json::Value;
use support::TempWorkspace;

const POLICY: &str = r#"schema_version: 1
policy_id: exact-signals.v0
policy_version: 1
requires:
  - verify
rules:
  - name: exact_b
    when:
      verify:
        signals:
          value: 9007199254740992.2
    then:
      decision_band: PROCEED
  - name: default_block
    default: true
    then:
      decision_band: BLOCK
      risk_code: UNHANDLED_CONDITION
"#;

const EQUAL_SPELLINGS_POLICY: &str = r#"schema_version: 1
policy_id: equal-spellings.v0
policy_version: 1
requires:
  - verify
rules:
  - name: equal_numeric_spellings
    when:
      verify:
        signals:
          value: 1e0
    then:
      decision_band: PROCEED
  - name: default_block
    default: true
    then:
      decision_band: BLOCK
      risk_code: UNHANDLED_CONDITION
"#;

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

fn two_rule_policy(second_rule: &str, token: &str) -> String {
    format!(
        r#"schema_version: 1
policy_id: exact-layout.v0
policy_version: 1
requires:
  - verify
rules:
  - name: first_rule
    when:
      verify:
        signals:
          value: 9007199254740992.1
    then:
      decision_band: PROCEED
{second_rule}
  - name: default_block
    default: true
    then:
      decision_band: BLOCK
      risk_code: UNHANDLED_CONDITION
"#,
        second_rule = second_rule.replace("TOKEN", token)
    )
}

fn high_precision_token(fractional_digits: &str) -> String {
    format!("{}.{}", 1u64 << 53, fractional_digits)
}

fn assert_layout_match(
    workspace: &TempWorkspace,
    name: &str,
    second_rule: &str,
    artifact_shape: &str,
) {
    let equal_token = high_precision_token("2");
    let near_token = high_precision_token("3");
    let equal_artifact = format!(
        r#"{{"tool":"verify","version":"verify.report.v1","policy_signals":{{"value":{artifact_shape}}}}}"#,
        artifact_shape = artifact_shape.replace("TOKEN", &equal_token)
    );
    let near_artifact = format!(
        r#"{{"tool":"verify","version":"verify.report.v1","policy_signals":{{"value":{artifact_shape}}}}}"#,
        artifact_shape = artifact_shape.replace("TOKEN", &near_token)
    );

    let equal = run_assess(
        workspace,
        &equal_artifact,
        &two_rule_policy(second_rule, &equal_token),
    );
    assert_eq!(
        equal.status.code(),
        Some(3),
        "{name} equal stderr: {:?}",
        equal.stderr
    );
    let equal_json: Value = serde_json::from_slice(&equal.stdout).expect("equal output JSON");
    assert_eq!(equal_json["matched_rule"], "second_rule", "{name} equal");

    let near = run_assess(
        workspace,
        &near_artifact,
        &two_rule_policy(second_rule, &equal_token),
    );
    assert_eq!(
        near.status.code(),
        Some(3),
        "{name} near stderr: {:?}",
        near.stderr
    );
    let near_json: Value = serde_json::from_slice(&near.stdout).expect("near output JSON");
    assert_eq!(near_json["matched_rule"], "default_block", "{name} near");
}

#[test]
fn exact_policy_numbers_survive_yaml_event_layouts() {
    let workspace = TempWorkspace::new("exact-yaml-layouts").expect("workspace creates");
    let cases = [
        (
            "comment_after_rule_name",
            r#"  - name: second_rule # comment
    when:
      verify:
        signals:
          value: TOKEN
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "name_not_first",
            r#"  - when:
      verify:
        signals:
          value: TOKEN
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
    name: second_rule
"#,
            "TOKEN",
        ),
        (
            "flow_map_split_over_lines",
            r#"  - name: second_rule
    when:
      verify:
        signals: {
          value: TOKEN
        }
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "flow_tool_entry",
            r#"  - name: second_rule
    when:
      verify: {signals: {value: TOKEN}}
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "flow_when",
            r#"  - name: second_rule
    when: {verify: {signals: {value: TOKEN}}}
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "flow_rule",
            r#"  - {name: second_rule, when: {verify: {signals: {value: TOKEN}}}, then: {decision_band: BLOCK, risk_code: SECOND_MATCH}}
"#,
            "TOKEN",
        ),
        (
            "comment_after_signals",
            r#"  - name: second_rule
    when:
      verify:
        signals: # comment
          value: TOKEN
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "comment_after_tool_key",
            r#"  - name: second_rule
    when:
      verify: # comment
        signals:
          value: TOKEN
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "value_on_next_line",
            r#"  - name: second_rule
    when:
      verify:
        signals:
          value:
            TOKEN
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "anchored_value",
            r#"  - name: second_rule
    when:
      verify:
        signals:
          value: &signal TOKEN
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "TOKEN",
        ),
        (
            "number_inside_list",
            r#"  - name: second_rule
    when:
      verify:
        signals:
          value: [TOKEN]
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
            "[TOKEN]",
        ),
    ];

    for (name, second_rule, artifact_shape) in cases {
        assert_layout_match(&workspace, name, second_rule, artifact_shape);
    }
}

#[test]
fn quoted_policy_numbers_remain_strings() {
    let workspace = TempWorkspace::new("exact-yaml-quoted").expect("workspace creates");
    let policy = two_rule_policy(
        r#"  - name: second_rule
    when:
      verify:
        signals:
          value: "9007199254740992.2"
    then:
      decision_band: BLOCK
      risk_code: SECOND_MATCH
"#,
        "9007199254740992.2",
    );
    let numeric = run_assess(
        &workspace,
        r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":9007199254740992.2}}"#,
        &policy,
    );
    assert_eq!(numeric.status.code(), Some(3));
    let numeric_json: Value = serde_json::from_slice(&numeric.stdout).expect("numeric output JSON");
    assert_eq!(numeric_json["matched_rule"], "default_block");

    let string = run_assess(
        &workspace,
        r#"{"tool":"verify","version":"verify.report.v1","policy_signals":{"value":"9007199254740992.2"}}"#,
        &policy,
    );
    assert_eq!(string.status.code(), Some(3));
    let string_json: Value = serde_json::from_slice(&string.stdout).expect("string output JSON");
    assert_eq!(string_json["matched_rule"], "second_rule");
}

#[test]
fn distinct_high_precision_signals_do_not_select_the_same_rule() {
    let workspace = TempWorkspace::new("exact-decimal-signals").expect("workspace creates");
    let output = run_assess(
        &workspace,
        r#"{
  "tool": "verify",
  "version": "verify.report.v1",
  "outcome": "PASS",
  "policy_signals": {"value": 9007199254740992.1}
}"#,
        POLICY,
    );

    assert_eq!(output.status.code(), Some(3), "stderr: {:?}", output.stderr);
    let stdout = String::from_utf8(output.stdout).expect("JSON output is UTF-8");
    assert!(stdout.contains("\"matched_rule\": \"default_block\""));
    assert!(
        stdout.contains("9007199254740992.1"),
        "basis lost exact token: {stdout}"
    );
    assert!(
        !stdout.contains("9007199254740992.0"),
        "basis rounded exact token: {stdout}"
    );
}

#[test]
fn finite_out_of_f64_range_signal_is_consumed_and_preserved() {
    let workspace = TempWorkspace::new("exact-decimal-range").expect("workspace creates");
    let output = run_assess(
        &workspace,
        r#"{
  "tool": "verify",
  "version": "verify.report.v1",
  "outcome": "PASS",
  "policy_signals": {"value": 1e400}
}"#,
        r#"schema_version: 1
policy_id: exact-range.v0
policy_version: 1
requires:
  - verify
rules:
  - name: exact_range
    when:
      verify:
        signals:
          value: 1e400
    then:
      decision_band: PROCEED
  - name: default_block
    default: true
    then:
      decision_band: BLOCK
      risk_code: UNHANDLED_CONDITION
"#,
    );

    assert_eq!(output.status.code(), Some(0), "stderr: {:?}", output.stderr);
    let stdout = String::from_utf8(output.stdout).expect("JSON output is UTF-8");
    assert!(stdout.contains("\"matched_rule\": \"exact_range\""));
    assert!(
        stdout.contains("1e+400"),
        "basis lost exact token: {stdout}"
    );
}

#[test]
fn inline_policy_signal_keeps_an_out_of_f64_range_number_exact() {
    let workspace = TempWorkspace::new("exact-decimal-inline-policy").expect("workspace creates");
    let output = run_assess(
        &workspace,
        r#"{
  "tool": "verify",
  "version": "verify.report.v1",
  "outcome": "PASS",
  "policy_signals": {"value": 1e400}
}"#,
        r#"schema_version: 1
policy_id: exact-inline.v0
policy_version: 1
requires: [verify]
rules:
  - name: exact_inline
    when:
      verify:
        signals: {value: 1e400}
    then:
      decision_band: PROCEED
  - name: default_block
    default: true
    then:
      decision_band: BLOCK
      risk_code: UNHANDLED_CONDITION
"#,
    );

    assert_eq!(output.status.code(), Some(0), "stderr: {:?}", output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"matched_rule\": \"exact_inline\""));
    assert!(
        stdout.contains("1e+400"),
        "basis lost exact token: {stdout}"
    );
}

#[test]
fn equal_numeric_spellings_match_but_strings_do_not() {
    let workspace = TempWorkspace::new("exact-decimal-equality").expect("workspace creates");
    let numeric = run_assess(
        &workspace,
        r#"{
  "tool": "verify",
  "version": "verify.report.v1",
  "policy_signals": {"value": 1.00}
}"#,
        EQUAL_SPELLINGS_POLICY,
    );
    assert_eq!(
        numeric.status.code(),
        Some(0),
        "stderr: {:?}",
        numeric.stderr
    );
    assert!(String::from_utf8_lossy(&numeric.stdout).contains("equal_numeric_spellings"));

    let string = run_assess(
        &workspace,
        r#"{
  "tool": "verify",
  "version": "verify.report.v1",
  "policy_signals": {"value": "1.00"}
}"#,
        EQUAL_SPELLINGS_POLICY,
    );
    assert_eq!(string.status.code(), Some(3), "stderr: {:?}", string.stderr);
    assert!(String::from_utf8_lossy(&string.stdout).contains("default_block"));
}

#[test]
fn core_number_bounds_become_a_typed_artifact_refusal() {
    let workspace = TempWorkspace::new("exact-decimal-bound").expect("workspace creates");
    let output = run_assess(
        &workspace,
        r#"{
  "tool": "verify",
  "version": "verify.report.v1",
  "policy_signals": {"value": 1e1025}
}"#,
        EQUAL_SPELLINGS_POLICY,
    );
    assert_eq!(output.status.code(), Some(2), "stderr: {:?}", output.stderr);
    let stdout = String::from_utf8(output.stdout).expect("JSON output is UTF-8");
    assert!(
        stdout.contains("E_BAD_ARTIFACT"),
        "unexpected refusal: {stdout}"
    );
    assert!(
        stdout.contains("exponent"),
        "missing typed bound detail: {stdout}"
    );
}

#[test]
fn core_number_bounds_become_a_typed_policy_refusal() {
    let workspace = TempWorkspace::new("exact-decimal-policy-bound").expect("workspace creates");
    let output = run_assess(
        &workspace,
        r#"{
  "tool": "verify",
  "version": "verify.report.v1",
  "outcome": "PASS",
  "policy_signals": {"value": 1}
}"#,
        r#"schema_version: 1
policy_id: exact-policy-bound.v0
policy_version: 1
requires:
  - verify
rules:
  - name: exact_policy_bound
    when:
      verify:
        signals:
          value: 1e1025
    then:
      decision_band: PROCEED
  - name: default_block
    default: true
    then:
      decision_band: BLOCK
      risk_code: UNHANDLED_CONDITION
"#,
    );
    assert_eq!(output.status.code(), Some(2), "stderr: {:?}", output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("E_BAD_POLICY"),
        "unexpected refusal: {stdout}"
    );
    assert!(
        stdout.contains("exponent"),
        "missing typed bound detail: {stdout}"
    );
}
