use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::InvalidInput;

macro_rules! name_type {
    ($(#[$meta:meta])* $name:ident, $field:literal) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
        pub struct $name(String);

        impl $name {
            /// A name of 1 to 40 characters from `a-z`, `0-9`, `-` and `_`, starting with a letter or digit.
            ///
            /// # Errors
            ///
            /// [`InvalidInput`] when it is not.
            pub fn new(value: impl Into<String>) -> Result<Self, InvalidInput> {
                let value = value.into();
                let ok = (1..=40).contains(&value.len())
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
                    && value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric);
                if ok {
                    Ok(Self(value))
                } else {
                    Err(InvalidInput::new($field, "must be 1 to 40 of a-z, 0-9, - and _, starting with a letter or digit"))
                }
            }

            /// The name.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let value = String::deserialize(d)?;
                Self::new(value).map_err(|e| serde::de::Error::custom(e.to_string()))
            }
        }
    };
}

name_type!(
    /// The name of an engine, one per adapter instance: `brave`, `wikipedia`. It labels results, reports and metrics.
    EngineId,
    "engine id"
);
name_type!(
    /// The name of a foundya instance: what the mesh's visited set holds.
    InstanceId,
    "instance id"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_names() {
        assert!(EngineId::new("brave").is_ok());
        assert!(InstanceId::new("foundya-a_1").is_ok());
    }

    #[test]
    fn refuses_everything_else_without_echoing_it() {
        for bad in ["", "Brave", "-x", "a b", "a/b", &"x".repeat(41)] {
            let err = EngineId::new(bad).unwrap_err();
            assert!(!err.to_string().contains(bad) || bad.is_empty());
        }
    }

    #[test]
    fn deserialises_through_the_constructor() {
        assert!(serde_json::from_str::<EngineId>("\"ok\"").is_ok());
        assert!(serde_json::from_str::<EngineId>("\"NO\"").is_err());
    }
}
