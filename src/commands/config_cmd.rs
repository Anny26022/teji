use crate::app::errors::format_error;
use crate::app::output::{Output, redact};
use crate::app::render;
use crate::app::runtime::{Runtime, speaks_dhan};
use crate::cli::ConfigCommands;
use anyhow::Result;
use serde_json::json;
use teji_client::Request;

/// Whether a newer teji is out. A failed lookup never fails `doctor`.
async fn release_check(no_live: bool) -> serde_json::Value {
    if no_live {
        return json!({ "checked": false, "reason": "--no-live" });
    }
    match crate::app::release::latest().await {
        Ok(latest) => json!({
            "checked": true,
            "latest": latest.to_string(),
            "newer": latest.is_newer_than_this(),
        }),
        Err(error) => json!({ "checked": false, "reason": error.to_string() }),
    }
}

pub async fn doctor(rt: &Runtime, no_live: bool) -> Result<Output> {
    let creds = rt.resolve_credentials()?;
    let has_session = creds.access_token.is_some();

    let mut setup = Vec::new();
    for setting in [creds.api_root(), creds.api_key()] {
        if let Err(error) = setting {
            setup.push(error.to_string());
        }
    }
    let configured = setup.is_empty();
    if configured && !has_session {
        setup.push("run `teji auth login`".to_string());
    }

    let endpoint = if rt.practice {
        "/v2/fundlimit"
    } else if speaks_dhan() {
        "/v2/profile"
    } else {
        "/user/margins"
    };
    let session_check = async {
        if no_live {
            return Err("skipped");
        }
        if !configured {
            return Err("not configured");
        }
        if !has_session {
            return Err("not logged in");
        }
        Ok(rt
            .with_session(|api| api.call(Request::get(endpoint)).raw())
            .await)
    };
    let (checked, release) = tokio::join!(session_check, release_check(no_live));
    let (api, api_ok) = match checked {
        Err(reason) => (json!({ "checked": false, "reason": reason }), true),
        Ok(Ok(_)) => (
            json!({ "checked": true, "ok": true, "endpoint": endpoint }),
            true,
        ),
        Ok(Err(err)) => {
            if err
                .downcast_ref::<teji_client::Error>()
                .is_some_and(teji_client::Error::is_session_expired)
                || err.to_string() == "session expired; run `teji auth login`"
            {
                setup.push("run `teji auth login`".to_string());
            }
            (
                json!({ "checked": true, "ok": false, "endpoint": endpoint, "error": format_error(&err) }),
                false,
            )
        }
    };

    let passed = setup.is_empty() && api_ok;
    let mut report = json!({
        "ok": passed,
        "version": env!("CARGO_PKG_VERSION"),
        "api_root": creds.api_root,
        "ticker_url": creds.ticker_url,
        "app_uuid": creds.app_uuid,
        "config": {
            "path": creds.path,
            "exists": creds.config_exists,
        },
        "auth": {
            "api_key": creds.api_key,
            "user_id": {
                "present": creds.user_id.is_some(),
                "value": redact(creds.user_id.as_deref(), false),
            },
            "access_token": {
                "present": creds.access_token.is_some(),
                "value": redact(creds.access_token.as_deref(), false),
            },
        },
        "api": api,
        "release": release,
        "setup": setup,
        "env_vars": ["TEJI_API_ROOT", "TEJI_API_KEY", "TEJI_TICKER_URL", "TEJI_USER_ID", "TEJI_ACCESS_TOKEN", "TEJI_CONFIG"],
    });
    if speaks_dhan() {
        let reachable = api["checked"] == true && api["ok"] == true;
        report["trading"] = super::trading::status(rt, reachable).await;
    }
    Ok(Output::check(passed, report, render::doctor))
}

pub fn handle(rt: &Runtime, command: &ConfigCommands) -> Result<Output> {
    match command {
        ConfigCommands::Path => Ok(Output::view(
            json!({ "path": rt.config_path()? }),
            render::path,
        )),
        ConfigCommands::Show { reveal } => {
            let creds = rt.resolve_credentials()?;
            Ok(Output::view(
                json!({
                    "path": creds.path,
                    "exists": creds.config_exists,
                    "effective": {
                        "api_root": creds.api_root,
                        "ticker_url": creds.ticker_url,
                        "app_uuid": creds.app_uuid,
                        "user_id": redact(creds.user_id.as_deref(), *reveal),
                        "access_token": redact(creds.access_token.as_deref(), *reveal),
                        "api_key": creds.api_key,
                    }
                }),
                render::generic,
            ))
        }
    }
}
