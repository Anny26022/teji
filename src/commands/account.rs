//! What a Dhan account needs before it can trade: a static IP, and leave to sell shares.

use super::dhan::{read, write};
use crate::app::output::Output;
use crate::app::render::{self, Col, Table};
use crate::app::runtime::{Runtime, replace_private_file};
use crate::cli::{EdisCommands, StaticIpCommands};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::io::{self, IsTerminal};
use teji_client::Request;

pub(super) async fn static_ip(rt: &Runtime, command: StaticIpCommands) -> Result<Output> {
    match command {
        StaticIpCommands::Show => {
            let value = read(rt, Request::get("/static-ip")).await?;
            Ok(Output::view(value, |value, doc| {
                doc.fields(vec![
                    ("This computer", render::field(value, "this_computer")),
                    ("Main", render::field(value, "main")),
                    (
                        "  can change from",
                        render::field(value, "main_can_change_from"),
                    ),
                    ("Backup", render::field(value, "backup")),
                    (
                        "  can change from",
                        render::field(value, "backup_can_change_from"),
                    ),
                ]);
                if value["orders_allowed"] == false {
                    doc.warn("Dhan does not take orders from this computer's address");
                }
            }))
        }
        StaticIpCommands::Set {
            ip,
            backup,
            confirm,
        } => {
            let form = [("ip", ip), ("backup", backup.then(|| "true".to_owned()))];
            let form = form
                .into_iter()
                .filter_map(|(key, value)| Some((key, value?)));
            let request = Request::post("/static-ip").form(form);
            write(
                rt,
                &confirm,
                request,
                "register the address",
                "Address registered",
            )
            .await
        }
    }
}

pub(super) async fn edis(rt: &Runtime, command: EdisCommands) -> Result<Output> {
    match command {
        EdisCommands::Tpin => {
            read(rt, Request::get("/v2/edis/tpin")).await?;
            Ok(Output::view(json!({ "requested": true }), |_, doc| {
                doc.success("CDSL sends your T-PIN by SMS");
            }))
        }
        EdisCommands::Status => status(rt).await,
        EdisCommands::Approve { instruments } => {
            if rt.json || !io::stdin().is_terminal() {
                bail!(
                    "`edis approve` needs a terminal and a browser, so it cannot run under --json"
                );
            }
            approve(rt, &instruments).await?;
            status(rt).await
        }
    }
}

async fn approve(rt: &Runtime, wanted: &[String]) -> Result<()> {
    let holdings = read(rt, Request::get("/portfolio/holdings")).await?;
    let isins = isins(&holdings, wanted)?;
    let request = Request::post("/v2/edis/bulkform").json(json!({
        "isin": isins, "exchange": "ALL", "segment": "EQ", "bulk": isins.len() > 1,
    }));
    let form = read(rt, request).await?;
    let form = form["edisFormHtml"]
        .as_str()
        .context("Dhan sent no form")?
        // Dhan escapes the page once more than JSON does.
        .replace('\\', "");
    let path = rt.config_path()?.with_file_name("edis.html");
    let process = u64::from(std::process::id());
    replace_private_file(&path, form.as_bytes(), || process)?;
    crate::util::open_in_browser(&path.to_string_lossy());
    eprintln!(
        "Enter your T-PIN on CDSL's page. If it did not open, open\n  {}",
        path.display()
    );
    render::prompt("Press Enter here when you are done: ")?;
    let read = io::stdin().read_line(&mut String::new());
    // It names the user's demat account.
    std::fs::remove_file(&path)?;
    read?;
    Ok(())
}

/// The ISINs of the shares to approve.
fn isins(holdings: &Value, wanted: &[String]) -> Result<Vec<String>> {
    let held = holdings.as_array().map_or(&[][..], Vec::as_slice);
    let isin = |row: &Value| {
        row["isin"]
            .as_str()
            .filter(|isin| !isin.is_empty())
            .map(str::to_owned)
    };
    if wanted.is_empty() {
        let all: Vec<_> = held.iter().filter_map(isin).collect();
        ensure!(!all.is_empty(), "you hold no shares");
        return Ok(all);
    }
    wanted
        .iter()
        .map(|name| {
            let symbol = name.rsplit(':').next().unwrap_or(name);
            held.iter()
                .find(|row| render::s(row, "tradingsymbol").eq_ignore_ascii_case(symbol))
                .and_then(isin)
                .with_context(|| format!("you do not hold {name}"))
        })
        .collect()
}

async fn status(rt: &Runtime) -> Result<Output> {
    let value = read(rt, Request::get("/v2/edis/inquire/ALL")).await?;
    let holdings = read(rt, Request::get("/portfolio/holdings")).await?;
    let rows = value.as_array().cloned().unwrap_or_else(|| vec![value]);
    let rows: Vec<Value> = rows
        .iter()
        .map(|row| {
            let name = holdings.as_array().into_iter().flatten().find_map(|held| {
                (held["isin"] == row["isin"]).then(|| held["tradingsymbol"].clone())
            });
            json!({
                "tradingsymbol": name,
                "isin": row["isin"],
                "quantity": row["totalQty"],
                "approved": row["aprvdQty"],
                "status": row["status"],
                "remark": row["remark"],
            })
        })
        .collect();
    Ok(Output::view(json!(rows), |value, doc| {
        let mut table = Table::new(vec![
            Col::text("SHARE"),
            Col::text("ISIN").drop(1),
            Col::number("QTY"),
            Col::number("APPROVED"),
            Col::text("STATUS"),
            Col::text("REMARK").flex(),
        ]);
        for row in value.as_array().into_iter().flatten() {
            table.row(vec![
                render::field(row, "tradingsymbol"),
                render::field(row, "isin"),
                render::field(row, "quantity"),
                render::field(row, "approved"),
                render::status(render::s(row, "status")),
                render::field(row, "remark"),
            ]);
        }
        doc.table(table);
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_held_shares_can_be_approved() {
        let held = json!([
            { "tradingsymbol": "INFY", "isin": "INE009A01021" },
            { "tradingsymbol": "IDEA", "isin": "INE669E01016" },
        ]);
        let ask = |names: &[&str]| {
            isins(
                &held,
                &names.iter().map(ToString::to_string).collect::<Vec<_>>(),
            )
        };
        assert_eq!(ask(&[]).unwrap().len(), 2);
        assert_eq!(ask(&["nse:idea"]).unwrap(), ["INE669E01016"]);
        assert!(ask(&["NSE:TCS"]).is_err());
        assert!(isins(&json!([]), &[]).is_err());
    }
}
