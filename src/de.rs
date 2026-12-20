//! Deserialization helpers for the generated union types.
//!
//! A union value is an object with exactly one key naming the variant. The
//! generated `Deserialize` impls read that entry with [`single_entry`], match
//! on the key and decode the value with [`variant`]; an unknown key becomes
//! the union's `Unknown` variant:
//!
//! ```
//! use i6_api_sdk_client::de;
//! use serde::{Deserialize, Deserializer};
//!
//! #[derive(Debug, PartialEq, Deserialize)]
//! struct Truncate {
//!     max_chars: u32,
//! }
//!
//! #[derive(Debug, PartialEq)]
//! enum Step {
//!     Truncate(Truncate),
//!     Unknown,
//! }
//!
//! impl<'de> Deserialize<'de> for Step {
//!     fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
//!         let (key, value) = de::single_entry(deserializer)?;
//!         match key.as_str() {
//!             "truncate" => de::variant(&key, value).map(Self::Truncate),
//!             _ => Ok(Self::Unknown),
//!         }
//!     }
//! }
//!
//! # fn main() -> Result<(), serde_json::Error> {
//! let step: Step = serde_json::from_str(r#"{"truncate":{"max_chars":3}}"#)?;
//! assert_eq!(step, Step::Truncate(Truncate { max_chars: 3 }));
//! let step: Step = serde_json::from_str(r#"{"rot13":{}}"#)?;
//! assert_eq!(step, Step::Unknown);
//! # Ok(())
//! # }
//! ```

use std::fmt;

use serde::Deserializer;
use serde::de::{DeserializeOwned, Error, IgnoredAny, MapAccess, Visitor};
use serde_json::Value;

/// Reads an object with exactly one entry and returns its key and value.
///
/// # Errors
///
/// If the input is not an object or has zero or more than one entry.
pub fn single_entry<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<(String, Value), D::Error> {
    deserializer.deserialize_map(SingleEntry)
}

/// Decodes the value of the union variant `key`; errors are prefixed with
/// the key.
///
/// # Errors
///
/// If `value` does not match the variant's structure.
pub fn variant<T: DeserializeOwned, E: Error>(key: &str, value: Value) -> Result<T, E> {
    serde_json::from_value(value).map_err(|err| E::custom(format_args!("{key}: {err}")))
}

/// Visitor accepting a map with exactly one entry.
struct SingleEntry;

impl<'de> Visitor<'de> for SingleEntry {
    type Value = (String, Value);

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object with exactly one key")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let entry = map.next_entry::<String, Value>()?;
        let extra = map.next_key::<IgnoredAny>()?;
        match (entry, extra) {
            (Some(entry), None) => Ok(entry),
            _ => Err(A::Error::custom("a union value must have exactly one key")),
        }
    }
}
