//! The switch that lets teji send orders, and what an order would look like.

use crate::app::errors::format_error;
use crate::app::output::Output;
use crate::app::render;
use crate::app::runtime::{Runtime, speaks_dhan};
use crate::cli::TradingState;
use anyhow::{Result, bail};
use serde_json::{Value, json};
use teji_client::Request;

pub async fn handle(rt: &Runtime, state: Option<TradingState>) -> Result<Output> {
    if rt.practice && state.is_some() {
        bail!("practice orders are always on, because none is real; this changed nothing");
    }
    if let Some(state) = state {
        rt.set_trading(state == TradingState::On)?;
    }
    let has_session = rt.resolve_credentials()?.access_token.is_some();
    let status = status(rt, has_session).await;
    Ok(Output::view(status, |value, doc| {
        doc.line(vec![
            format!("Orders are {}", render::orders_line(value)).into(),
        ]);
        if value["trading"] == true {
            doc.hint("every order still needs --confirm, or your yes on the review screen");
        }
    }))
}

/// Whether teji may send orders and, if so, whether Dhan takes them from this
/// address. Dhan is only asked when `reachable`.
pub(super) async fn status(rt: &Runtime, reachable: bool) -> Value {
    let on = rt.trading_on();
    let mut status = json!({ "trading": on, "orders_allowed": null, "reason": null });
    if !on {
        return status;
    }
    if !reachable {
        status["reason"] = json!("Dhan was not asked about your static IP");
        return status;
    }
    match rt
        .with_session(|api| async move { api.dhan_order_ip().await })
        .await
    {
        Ok(ip) => {
            status["orders_allowed"] = json!(ip.allowed);
            status["reason"] = json!(ip.problem());
        }
        Err(error) => {
            status["reason"] = json!(format!(
                "could not check your static IP: {}",
                format_error(&error)
            ));
        }
    }
    status
}

/// The next order gets another reference, so one that looks final would mislead.
fn hide_references(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                if key == "correlationId" || key == "userNote" {
                    let tag = value
                        .as_str()
                        .and_then(|text| text.rsplit_once('-'))
                        .map_or("teji", |(tag, _)| tag);
                    *value = json!(format!("{tag}-(new for each order)"));
                } else {
                    hide_references(value);
                }
            }
        }
        Value::Array(rows) => rows.iter_mut().for_each(hide_references),
        _ => {}
    }
}

/// The dry run of an order request, as Dhan would get it. `None` for any other
/// request. It reads what it needs from the account, and refuses what sending would.
pub(super) async fn preview(
    rt: &Runtime,
    request: &Request,
    action: &str,
) -> Result<Option<Value>> {
    if !speaks_dhan() {
        return Ok(None);
    }
    let Some(mut write) = rt
        .with_session(|api| async move { api.dhan_preview(request).await })
        .await?
    else {
        return Ok(None);
    };
    if let Some(body) = write.body.as_mut() {
        hide_references(body);
    }
    let on = rt.trading_on();
    Ok(Some(json!({
        "dry_run": true,
        "method": write.method.as_str(),
        "path": write.path,
        "query": [],
        "body": write.body.map(|body| json!({ "json": body })),
        "note": write.note,
        "trading": on,
        "next": if on {
            format!("add --confirm to {action}")
        } else {
            format!("teji is read-only. Run `teji trading on` first, then add --confirm to {action}")
        },
    })))
}
