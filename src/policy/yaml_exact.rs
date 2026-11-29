//! Recover exact policy signal tokens from the YAML parser's event stream.
//!
//! `serde_yaml` gives us the validated policy shape, but its `Value::Number`
//! has already lost the original scalar spelling.  The event parser below is
//! deliberately only a tree builder: all policy semantics and validation
//! remain in `schema` and `validate`, and no YAML text is scanned by hand.

use std::collections::{BTreeMap, BTreeSet};

use cmdrvl_core::exact_decimal::{DecimalError, MAX_TOKEN_BYTES};
use serde_json::Value;
use yaml_rust2::{
    parser::{Event, EventReceiver, Parser},
    scanner::TScalarStyle,
};

use crate::signal::{SignalValue, SignalValueError};

use super::{PolicyError, PolicyFile};

#[derive(Debug)]
enum Node {
    Scalar { text: String, style: TScalarStyle },
    Sequence(Vec<Node>),
    Mapping(Vec<(Node, Node)>),
    Alias(usize),
}

impl Node {
    fn scalar_text(&self) -> Option<&str> {
        match self {
            Self::Scalar { text, .. } => Some(text),
            _ => None,
        }
    }
}

enum Frame {
    Sequence(Vec<Node>),
    Mapping {
        entries: Vec<(Node, Node)>,
        pending_key: Option<Node>,
    },
}

#[derive(Default)]
struct TreeBuilder {
    frames: Vec<Frame>,
    root: Option<Node>,
    error: Option<String>,
}

impl TreeBuilder {
    fn push(&mut self, node: Node) {
        let Some(frame) = self.frames.last_mut() else {
            if self.root.replace(node).is_some() {
                self.error = Some("YAML document has multiple roots".to_owned());
            }
            return;
        };

        match frame {
            Frame::Sequence(values) => values.push(node),
            Frame::Mapping {
                entries,
                pending_key,
            } => {
                if let Some(key) = pending_key.take() {
                    entries.push((key, node));
                } else {
                    *pending_key = Some(node);
                }
            }
        }
    }

    fn finish_frame(&mut self, frame: Frame) {
        match frame {
            Frame::Sequence(values) => self.push(Node::Sequence(values)),
            Frame::Mapping {
                entries,
                pending_key,
            } => {
                if pending_key.is_some() {
                    self.error = Some("YAML mapping has a key without a value".to_owned());
                } else {
                    self.push(Node::Mapping(entries));
                }
            }
        }
    }
}

impl EventReceiver for TreeBuilder {
    fn on_event(&mut self, event: Event) {
        if self.error.is_some() {
            return;
        }

        match event {
            Event::Nothing
            | Event::StreamStart
            | Event::StreamEnd
            | Event::DocumentStart
            | Event::DocumentEnd => {}
            Event::Scalar(text, style, _anchor, tag) => {
                if tag.is_some() {
                    self.error = Some("explicit YAML tags are unsupported".to_owned());
                } else {
                    self.push(Node::Scalar { text, style });
                }
            }
            Event::Alias(anchor) => self.push(Node::Alias(anchor)),
            Event::SequenceStart(_anchor, tag) => {
                if tag.is_some() {
                    self.error = Some("explicit YAML tags are unsupported".to_owned());
                } else {
                    self.frames.push(Frame::Sequence(Vec::new()));
                }
            }
            Event::MappingStart(_anchor, tag) => {
                if tag.is_some() {
                    self.error = Some("explicit YAML tags are unsupported".to_owned());
                } else {
                    self.frames.push(Frame::Mapping {
                        entries: Vec::new(),
                        pending_key: None,
                    });
                }
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(frame) = self.frames.pop() else {
                    self.error = Some("YAML collection ended without a start".to_owned());
                    return;
                };
                self.finish_frame(frame);
            }
        }
    }
}

fn parse_tree(bytes: &[u8]) -> Result<Node, PolicyError> {
    let source = std::str::from_utf8(bytes).map_err(|error| {
        PolicyError::SchemaViolation(format!("policy YAML is not UTF-8: {error}"))
    })?;
    let mut parser = Parser::new(source.chars());
    let mut builder = TreeBuilder::default();
    parser.load(&mut builder, true).map_err(|error| {
        PolicyError::SchemaViolation(format!("policy YAML event parse failed: {error}"))
    })?;
    if let Some(error) = builder.error {
        return Err(PolicyError::SchemaViolation(format!(
            "policy YAML event tree failed: {error}"
        )));
    }
    builder
        .root
        .ok_or_else(|| PolicyError::SchemaViolation("policy YAML has no document root".to_owned()))
}

fn mapping_entry<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    let Node::Mapping(entries) = node else {
        return None;
    };
    entries
        .iter()
        .find_map(|(candidate, value)| (candidate.scalar_text() == Some(key)).then_some(value))
}

fn mapping_keys(node: &Node, path: &str) -> Result<BTreeSet<String>, PolicyError> {
    let Node::Mapping(entries) = node else {
        return Err(PolicyError::SchemaViolation(format!(
            "policy node `{path}` is not a mapping"
        )));
    };
    entries
        .iter()
        .map(|(key, _)| {
            key.scalar_text().map(str::to_owned).ok_or_else(|| {
                PolicyError::SchemaViolation(format!(
                    "policy mapping key at `{path}` is not a scalar"
                ))
            })
        })
        .collect()
}

fn validate_tree(node: &Node) -> Result<(), PolicyError> {
    match node {
        Node::Scalar { .. } => Ok(()),
        Node::Alias(anchor) => Err(PolicyError::SchemaViolation(format!(
            "YAML alias {anchor} is unsupported in policies"
        ))),
        Node::Sequence(values) => {
            for value in values {
                validate_tree(value)?;
            }
            Ok(())
        }
        Node::Mapping(entries) => {
            let mut keys = BTreeSet::new();
            for (key, value) in entries {
                let Some(key) = key.scalar_text() else {
                    return Err(PolicyError::SchemaViolation(
                        "policy mapping key is not a scalar".to_owned(),
                    ));
                };
                if !keys.insert(key) {
                    return Err(PolicyError::SchemaViolation(format!(
                        "duplicate YAML mapping key `{key}`"
                    )));
                }
                validate_tree(value)?;
            }
            Ok(())
        }
    }
}

fn has_number(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::Array(values) => values.iter().any(has_number),
        Value::Object(values) => values.values().any(has_number),
        Value::Null | Value::Bool(_) | Value::String(_) => false,
    }
}

fn source_is_json_number(source: &Node) -> bool {
    let Node::Scalar { text, style } = source else {
        return false;
    };
    if *style != TScalarStyle::Plain {
        return false;
    }
    match SignalValue::from_number_token(text) {
        Ok(_) => true,
        Err(SignalValueError::Decimal(error)) => !matches!(error, DecimalError::InvalidToken),
        Err(SignalValueError::Json(_)) => false,
    }
}

fn base_to_decimal(digits: &str, radix: u8) -> Result<String, &'static str> {
    if digits.is_empty() || digits.len() > MAX_TOKEN_BYTES {
        return Err("digit sequence is empty or too long");
    }
    let mut decimal = vec![0u8];
    for character in digits.bytes() {
        let digit = match character {
            b'0'..=b'9' => character - b'0',
            b'a'..=b'f' => character - b'a' + 10,
            b'A'..=b'F' => character - b'A' + 10,
            _ => return Err("invalid digit"),
        };
        if digit >= radix {
            return Err("digit is outside the base");
        }
        let mut carry = digit;
        for value in &mut decimal {
            let product = *value * radix + carry;
            *value = product % 10;
            carry = product / 10;
        }
        while carry != 0 {
            decimal.push(carry % 10);
            carry /= 10;
        }
        if decimal.len() > MAX_TOKEN_BYTES {
            return Err("converted number is too long");
        }
    }
    Ok(decimal
        .iter()
        .rev()
        .map(|digit| char::from(b'0' + *digit))
        .collect())
}

fn normalize_yaml_number(token: &str) -> Result<String, &'static str> {
    if token.is_empty() || token.len() > MAX_TOKEN_BYTES || token.contains('_') {
        return Err("unsupported YAML numeric spelling");
    }

    let (sign, body) = match token.as_bytes().first().copied() {
        Some(b'+') => ("", &token[1..]),
        Some(b'-') => ("-", &token[1..]),
        Some(_) => ("", token),
        None => return Err("missing YAML numeric digits"),
    };
    if body.is_empty() {
        return Err("missing YAML numeric digits");
    }

    let (radix, digits) = if body.len() > 2 && body.as_bytes().first() == Some(&b'0') {
        match body.as_bytes().get(1).copied() {
            Some(b'b') | Some(b'B') => (Some(2), &body[2..]),
            Some(b'o') | Some(b'O') => (Some(8), &body[2..]),
            Some(b'x') | Some(b'X') => (Some(16), &body[2..]),
            _ => (None, body),
        }
    } else {
        (None, body)
    };
    if let Some(radix) = radix {
        let converted = base_to_decimal(digits, radix)?;
        return Ok(format!("{sign}{converted}"));
    }

    let mut normalized = body.to_owned();
    if normalized.starts_with('.') {
        normalized.insert(0, '0');
    }
    if normalized.ends_with('.') {
        normalized.push('0');
    }
    if let Some(dot_or_exponent) = normalized
        .as_bytes()
        .iter()
        .position(|byte| matches!(byte, b'.' | b'e' | b'E'))
    {
        let integer = &normalized[..dot_or_exponent];
        if integer.len() > 1 && integer.starts_with('0') {
            return Err("unsupported YAML leading-zero spelling");
        }
    } else if normalized.len() > 1 && normalized.starts_with('0') {
        return Err("unsupported YAML leading-zero spelling");
    }
    Ok(format!("{sign}{normalized}"))
}

fn exact_number(text: &str, path: &str) -> Result<SignalValue, PolicyError> {
    let value = match SignalValue::from_number_token(text) {
        Ok(value) => value,
        Err(_) => {
            let normalized = normalize_yaml_number(text).map_err(|error| {
                PolicyError::SchemaViolation(format!(
                    "policy signal `{path}` has an unsupported exact number `{text}`: {error}"
                ))
            })?;
            SignalValue::from_number_token(&normalized).map_err(|error| {
                PolicyError::SchemaViolation(format!(
                    "policy signal `{path}` has an unsupported exact number `{text}`: {error}"
                ))
            })?
        }
    };
    Ok(value)
}

fn exact_value(expected: &Value, source: &Node, path: &str) -> Result<SignalValue, PolicyError> {
    match (expected, source) {
        (Value::Null, Node::Scalar { .. }) => Ok(SignalValue::Null),
        (Value::Bool(expected), Node::Scalar { .. }) => Ok(SignalValue::Bool(*expected)),
        (Value::String(_), source) if source_is_json_number(source) => {
            if let Node::Scalar { text, .. } = source
                && matches!(
                    SignalValue::from_number_token(text),
                    Err(SignalValueError::Decimal(_))
                )
            {
                let _ = exact_number(text, path)?;
            }
            Err(PolicyError::SchemaViolation(format!(
                "policy signal `{path}` source type differs"
            )))
        }
        (Value::String(expected), Node::Scalar { .. }) => Ok(SignalValue::String(expected.clone())),
        (Value::Null | Value::Bool(_) | Value::String(_), _) => Err(PolicyError::SchemaViolation(
            format!("policy signal `{path}` source shape differs"),
        )),
        (Value::Number(_), Node::Scalar { text, style }) => {
            if *style != TScalarStyle::Plain {
                return Err(PolicyError::SchemaViolation(format!(
                    "policy signal `{path}` has a numeric value without a plain scalar token"
                )));
            }
            exact_number(text, path)
        }
        (Value::Number(_), Node::Alias(anchor)) => Err(PolicyError::SchemaViolation(format!(
            "policy signal `{path}` uses alias {anchor}; exact numeric token is unavailable"
        ))),
        (Value::Number(_), _) => Err(PolicyError::SchemaViolation(format!(
            "policy signal `{path}` has no scalar token"
        ))),
        (Value::Array(expected), Node::Sequence(source)) => {
            if expected.len() != source.len() {
                return Err(PolicyError::SchemaViolation(format!(
                    "policy signal `{path}` source sequence length differs from parsed policy"
                )));
            }
            expected
                .iter()
                .zip(source)
                .enumerate()
                .map(|(index, (expected, source))| {
                    exact_value(expected, source, &format!("{path}[{index}]"))
                })
                .collect::<Result<Vec<_>, _>>()
                .map(SignalValue::Array)
        }
        (Value::Array(_), Node::Alias(anchor)) => Err(PolicyError::SchemaViolation(format!(
            "policy signal `{path}` uses alias {anchor}; exact source value is unavailable"
        ))),
        (Value::Array(_), _) => Err(PolicyError::SchemaViolation(format!(
            "policy signal `{path}` source is not a sequence"
        ))),
        (Value::Object(expected), Node::Mapping(source)) => {
            let mut values = BTreeMap::new();
            for (key, expected) in expected {
                let Some(source) = source.iter().find_map(|(candidate, value)| {
                    (candidate.scalar_text() == Some(key.as_str())).then_some(value)
                }) else {
                    return Err(PolicyError::SchemaViolation(format!(
                        "policy signal `{path}.{key}` has no source value"
                    )));
                };
                values.insert(
                    key.clone(),
                    exact_value(expected, source, &format!("{path}.{key}"))?,
                );
            }
            Ok(SignalValue::Object(values))
        }
        (Value::Object(_), Node::Alias(anchor)) => Err(PolicyError::SchemaViolation(format!(
            "policy signal `{path}` uses alias {anchor}; exact source value is unavailable"
        ))),
        (Value::Object(_), _) => Err(PolicyError::SchemaViolation(format!(
            "policy signal `{path}` source is not a mapping"
        ))),
    }
}

fn attach_rule_exact_values(
    rule: &mut super::schema::Rule,
    source: &Node,
) -> Result<(), PolicyError> {
    let rule_name = rule.name.clone();
    let source_name = mapping_entry(source, "name").and_then(Node::scalar_text);
    if source_name != Some(rule.name.as_str()) {
        return Err(PolicyError::SchemaViolation(format!(
            "policy rule index has name `{}` in serde_yaml and `{}` in the event tree",
            rule.name,
            source_name.unwrap_or("<missing>")
        )));
    }

    let Some(when) = rule.when.as_mut() else {
        return Ok(());
    };
    let Some(when_source) = mapping_entry(source, "when") else {
        return Err(PolicyError::SchemaViolation(format!(
            "policy rule `{}` has no source `when` mapping",
            rule_name
        )));
    };

    let source_tools = mapping_keys(when_source, &format!("rule {rule_name}.when"))?;
    let expected_tools = when.keys().cloned().collect::<BTreeSet<_>>();
    if source_tools != expected_tools {
        return Err(PolicyError::SchemaViolation(format!(
            "policy rule `{rule_name}` tool structure differs between parsers"
        )));
    }

    for (tool_name, matcher) in when.iter_mut() {
        let Some(tool_source) = mapping_entry(when_source, tool_name) else {
            return Err(PolicyError::SchemaViolation(format!(
                "policy rule `{}` has no source for tool `{tool_name}`",
                rule_name
            )));
        };
        let signals_source = mapping_entry(tool_source, "signals");
        let source_signals = match signals_source {
            Some(source) => mapping_keys(source, &format!("{tool_name}.signals"))?,
            None if matcher.signals.is_empty() => BTreeSet::new(),
            None => {
                return Err(PolicyError::SchemaViolation(format!(
                    "policy rule `{}` tool `{tool_name}` has no source `signals` mapping",
                    rule_name
                )));
            }
        };
        let expected_signals = matcher.signals.keys().cloned().collect::<BTreeSet<_>>();
        if source_signals != expected_signals {
            return Err(PolicyError::SchemaViolation(format!(
                "policy rule `{}` tool `{tool_name}` signal structure differs between parsers",
                rule_name
            )));
        }
        for (key, expected) in &matcher.signals {
            let Some(signals_source) = signals_source else {
                return Err(PolicyError::SchemaViolation(format!(
                    "policy rule `{}` tool `{tool_name}` has no source `signals` mapping",
                    rule_name
                )));
            };
            let Some(source_value) = mapping_entry(signals_source, key) else {
                return Err(PolicyError::SchemaViolation(format!(
                    "policy rule `{}` tool `{tool_name}` signal `{key}` has no source value",
                    rule_name
                )));
            };
            if has_number(expected) {
                let exact = exact_value(expected, source_value, &format!("{tool_name}.{key}"))?;
                matcher.exact_signals.insert(key.clone(), exact);
            } else {
                exact_value(expected, source_value, &format!("{tool_name}.{key}"))?;
            }
        }
    }
    Ok(())
}

pub(super) fn attach_exact_signal_values(
    policy: &mut PolicyFile,
    bytes: &[u8],
) -> Result<(), PolicyError> {
    let root = parse_tree(bytes)?;
    validate_tree(&root)?;
    let Some(rules_source) = mapping_entry(&root, "rules") else {
        return Err(PolicyError::SchemaViolation(
            "policy has no source `rules` sequence".to_owned(),
        ));
    };
    let Node::Sequence(source_rules) = rules_source else {
        return Err(PolicyError::SchemaViolation(
            "policy source `rules` is not a sequence".to_owned(),
        ));
    };
    if source_rules.len() != policy.rules.len() {
        return Err(PolicyError::SchemaViolation(format!(
            "policy has {} rules in serde_yaml but {} in the event tree",
            policy.rules.len(),
            source_rules.len()
        )));
    }

    for (index, rule) in policy.rules.iter_mut().enumerate() {
        let source = source_rules.get(index).ok_or_else(|| {
            PolicyError::SchemaViolation(format!("policy rule index {index} has no source mapping"))
        })?;
        attach_rule_exact_values(rule, source)?;
    }

    Ok(())
}
