use crate::app::runtime::Runtime;
use anyhow::Result;
use std::path::PathBuf;

/// What ending the saved session did.
pub struct SessionEnd {
    pub path: PathBuf,
    /// Whether a session was saved.
    pub had_session: bool,
}

impl SessionEnd {
    #[must_use]
    pub fn detail(&self) -> String {
        if self.had_session {
            format!(
                "Session removed from {}; Dhan keeps the token valid until it expires",
                self.path.display()
            )
        } else {
            "No saved session.".to_string()
        }
    }
}

/// Removes the saved session. Dhan has no call that ends a token, which lapses
/// within 24 hours.
///
/// # Errors
/// Returns an error if the config cannot be read or written.
pub fn end_session(rt: &Runtime) -> Result<SessionEnd> {
    let had_session = rt.load_config()?.2.access_token.is_some();
    Ok(SessionEnd {
        path: rt.clear_session()?,
        had_session,
    })
}
