use std::process::Command;

mod support;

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
    assert!(String::from_utf8_lossy(&output.stdout).contains("exact_inline"));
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
