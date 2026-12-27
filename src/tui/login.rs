use crate::app::runtime::Runtime;
use anyhow::{Result, bail};
use std::io::{self, IsTerminal};

/// Why the app asks for a new token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginReason {
    FirstRun,
    Expired,
    SignedOut,
}

/// Asks for a new token on the plain terminal, before the full screen opens.
///
/// # Errors
/// Returns an error without a terminal, or when Dhan does not accept the token.
pub async fn run_login(rt: &Runtime, reason: LoginReason) -> Result<()> {
    if !io::stdin().is_terminal() {
        bail!(
            "no session configured and stdin is not a terminal; run `teji` or `teji auth login` interactively to log in"
        );
    }
    match reason {
        LoginReason::FirstRun => {}
        LoginReason::Expired => eprintln!("Session expired, please sign in again."),
        LoginReason::SignedOut => {
            eprintln!("Signed out with `teji auth logout`, please sign in again.");
        }
    }
    crate::commands::auth::dhan_login(rt, None).await
}
