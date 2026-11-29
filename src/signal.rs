use std::collections::BTreeMap;

use cmdrvl_core::exact_decimal::{DecimalError, ExactDecimal};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError, ser::Error as SerError,
};
use serde_json::{Value, value::RawValue};

/// JSON values used in policy signals, with numbers kept as bounded exact decimals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalValue {
    Null,
    Bool(bool),
    Number(ExactDecimal),
    String(String),
    Array(Vec<Self>),
    Object(BTreeMap<String, Self>),
}

impl SignalValue {
    pub fn from_json(raw: &str) -> Result<Self, SignalValueError> {
        let raw = raw.trim();
        match raw.as_bytes().first().copied() {
            Some(b'n') if raw == "null" => Ok(Self::Null),
            Some(b't' | b'f') => serde_json::from_str::<bool>(raw)
                .map(Self::Bool)
                .map_err(|error| SignalValueError::Json(error.to_string())),
            Some(b'"') => serde_json::from_str::<String>(raw)
                .map(Self::String)
                .map_err(|error| SignalValueError::Json(error.to_string())),
            Some(b'[') => {
                let values: Vec<Box<RawValue>> = serde_json::from_str(raw)
                    .map_err(|error| SignalValueError::Json(error.to_string()))?;
                values
                    .into_iter()
                    .map(|value| Self::from_json(value.get()))
                    .collect::<Result<Vec<_>, _>>()
                    .map(Self::Array)
            }
            Some(b'{') => {
                let values: BTreeMap<String, Box<RawValue>> = serde_json::from_str(raw)
                    .map_err(|error| SignalValueError::Json(error.to_string()))?;
                values
                    .into_iter()
                    .map(|(key, value)| Self::from_json(value.get()).map(|value| (key, value)))
                    .collect::<Result<BTreeMap<_, _>, _>>()
                    .map(Self::Object)
            }
            Some(_) => ExactDecimal::parse(raw)
                .map(Self::Number)
                .map_err(SignalValueError::Decimal),
            None => Err(SignalValueError::Json("empty JSON value".to_owned())),
        }
    }

    pub fn from_json_value(value: Value) -> Result<Self, SignalValueError> {
        match value {
            Value::Null => Ok(Self::Null),
            Value::Bool(value) => Ok(Self::Bool(value)),
            Value::Number(value) => ExactDecimal::parse(&value.to_string())
                .map(Self::Number)
                .map_err(SignalValueError::Decimal),
            Value::String(value) => Ok(Self::String(value)),
            Value::Array(values) => values
                .into_iter()
                .map(Self::from_json_value)
                .collect::<Result<Vec<_>, _>>()
                .map(Self::Array),
            Value::Object(values) => values
                .into_iter()
                .map(|(key, value)| Self::from_json_value(value).map(|value| (key, value)))
                .collect::<Result<BTreeMap<_, _>, _>>()
                .map(Self::Object),
        }
    }

    pub fn from_number_token(token: &str) -> Result<Self, SignalValueError> {
        ExactDecimal::parse(token)
            .map(Self::Number)
            .map_err(SignalValueError::Decimal)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalValueError {
    Json(String),
    Decimal(DecimalError),
}

impl std::fmt::Display for SignalValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(message) => formatter.write_str(message),
            Self::Decimal(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SignalValueError {}

impl Serialize for SignalValue {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Null => serializer.serialize_none(),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Number(value) => {
                let raw = RawValue::from_string(value.to_normalized_string())
                    .map_err(S::Error::custom)?;
                raw.serialize(serializer)
            }
            Self::String(value) => serializer.serialize_str(value),
            Self::Array(values) => values.serialize(serializer),
            Self::Object(values) => values.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for SignalValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        Self::from_json(raw.get()).map_err(D::Error::custom)
    }
}
