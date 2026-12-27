use crate::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::{fmt, sync::Arc};

/// Access token sent as `Authorization: token api_key:access_token`.
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken(Arc<str>);

impl AccessToken {
    /// Validates the token.
    ///
    /// # Errors
    /// Returns [`Error::InvalidInput`] if the token is blank or contains a line break.
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        validate(
            &value,
            "access_token is blank",
            "access_token contains a line break",
        )?;
        Ok(Self(value.into()))
    }

    /// Returns the token text. Do not log it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(<redacted>)")
    }
}

impl Serialize for AccessToken {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose())
    }
}

impl<'de> Deserialize<'de> for AccessToken {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

pub(crate) fn validate(value: &str, blank: &'static str, line_break: &'static str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(Error::InvalidInput(blank));
    }
    if value.contains(['\r', '\n']) {
        return Err(Error::InvalidInput(line_break));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secrets_validate_and_redact() {
        for value in ["", " \t", "secret\n", "secret\r"] {
            assert!(AccessToken::new(value).is_err());
        }
        assert_eq!(
            format!("{:?}", AccessToken::new("SENTINEL").unwrap()),
            "AccessToken(<redacted>)"
        );
    }

    #[test]
    fn tokens_round_trip_through_serde_and_reject_invalid_values() {
        let token: AccessToken = serde_json::from_value(json!("access")).unwrap();
        assert_eq!(serde_json::to_value(&token).unwrap(), json!("access"));
        assert!(serde_json::from_value::<AccessToken>(json!("a\nb")).is_err());
    }
}
