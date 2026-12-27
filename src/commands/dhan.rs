//! Commands for what Dhan has and Kite does not.

use super::{find_instrument, send_unless_dry_run, split_instrument};
use crate::app::output::Output;
use crate::app::render::{self, Col, Doc, Table};
use crate::app::runtime::Runtime;
use crate::cli::{
    AlertOrderArgs, ConfirmArgs, KillSwitchState, MoversArgs, NewsArgs, OrderBasketArgs,
    PnlExitCommands, SuperCommands,
};
use crate::util::read_json_array;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use teji_client::Request;

/// Adds the values that were given.
pub(super) fn given(
    form: &mut Vec<(&'static str, String)>,
    values: &[(&'static str, Option<String>)],
) {
    for (key, value) in values {
        if let Some(value) = value {
            form.push((key, value.clone()));
        }
    }
}

pub(super) async fn write(
    rt: &Runtime,
    confirm: &ConfirmArgs,
    request: Request,
    action: &str,
    done: &str,
) -> Result<Output> {
    send_unless_dry_run(rt, confirm, |api| api.call(request.clone()), action, done).await
}

pub(super) async fn read(rt: &Runtime, request: Request) -> Result<Value> {
    rt.with_session(|api| api.call(request.clone()).raw()).await
}

pub(super) async fn super_orders(rt: &Runtime, command: SuperCommands) -> Result<Output> {
    match command {
        SuperCommands::List => {
            let value = read(rt, Request::get("/super/orders")).await?;
            Ok(Output::view(value, super_view))
        }
        SuperCommands::Place(args) => {
            let mut form = vec![
                ("exchange", args.exchange),
                ("tradingsymbol", args.tradingsymbol),
                ("transaction_type", args.transaction_type),
                (
                    "order_type",
                    if args.price.is_some() {
                        "LIMIT"
                    } else {
                        "MARKET"
                    }
                    .into(),
                ),
                ("product", args.product),
                ("quantity", args.quantity.to_string()),
                ("target_price", args.target.to_string()),
                ("stoploss_price", args.stop_loss.to_string()),
            ];
            given(
                &mut form,
                &[
                    ("price", args.price.map(|price| price.to_string())),
                    ("trailing_jump", args.trail.map(|trail| trail.to_string())),
                    ("tag", args.tag),
                ],
            );
            let request = Request::post("/super/orders").form(form);
            write(
                rt,
                &args.confirm,
                request,
                "place the super order",
                "Super order submitted",
            )
            .await
        }
        SuperCommands::Modify(args) => {
            let mut form = Vec::new();
            let text = |number: Option<f64>| number.map(|number| number.to_string());
            given(
                &mut form,
                &[
                    (
                        "quantity",
                        args.quantity.map(|quantity| quantity.to_string()),
                    ),
                    ("price", text(args.price)),
                    ("target_price", text(args.target)),
                    ("stoploss_price", text(args.stop_loss)),
                    ("trailing_jump", text(args.trail)),
                ],
            );
            let request = Request::put(format!("/super/orders/{}", args.order_id)).form(form);
            write(
                rt,
                &args.confirm,
                request,
                "change the super order",
                "Super order change submitted",
            )
            .await
        }
        SuperCommands::Cancel {
            order_id,
            leg,
            confirm,
        } => {
            let request = Request::delete(format!("/super/orders/{order_id}/{}", leg.word()));
            write(
                rt,
                &confirm,
                request,
                "cancel that leg",
                "Cancellation submitted",
            )
            .await
        }
    }
}

fn movers_view(value: &Value, doc: &mut Doc) {
    let rows = value.as_array().map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        doc.empty("Nothing moved that way.");
        return;
    }
    let open_interest = rows[0]["oi"].is_number();
    let mut columns = vec![
        Col::text("INSTRUMENT"),
        Col::decimal("LTP"),
        Col::decimal("CHG%"),
        Col::number("VOLUME"),
    ];
    if open_interest {
        columns.extend([Col::number("OI"), Col::decimal("OI CHG%")]);
    }
    let mut table = Table::new(columns);
    for row in rows {
        let percent = |key: &str| {
            let value = row[key].as_f64();
            value.map_or_else(|| "–".into(), render::change_pct)
        };
        let mut cells = vec![
            render::instrument(row).into(),
            render::price_field(row, "last_price"),
            percent("change_percent"),
            render::qty_field(row, "volume"),
        ];
        if open_interest {
            cells.extend([render::qty_field(row, "oi"), percent("oi_change_percent")]);
        }
        table.row(cells);
    }
    doc.table(table);
}

fn super_view(value: &Value, doc: &mut Doc) {
    let rows = value.as_array().map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        doc.empty("No super orders.");
        return;
    }
    let mut table = Table::new(vec![
        Col::text("ORDER ID"),
        Col::text("INSTRUMENT"),
        Col::text("SIDE"),
        Col::number("QTY"),
        Col::decimal("PRICE"),
        Col::decimal("TARGET"),
        Col::decimal("STOP"),
        Col::decimal("TRAIL").drop(1),
        Col::text("ENTRY"),
        Col::text("EXITS").drop(2),
    ]);
    for row in rows {
        let leg = |name: &str| render::s(&row[name], "status").to_lowercase();
        table.row(vec![
            render::field(row, "order_id"),
            render::instrument(row).into(),
            render::field(row, "transaction_type"),
            render::field(row, "quantity"),
            render::price_field(row, "price"),
            render::price_field(&row["target"], "price"),
            if row["stoploss"]["price"].as_f64() == Some(0.0) {
                "–".into()
            } else {
                render::price_field(&row["stoploss"], "price")
            },
            if row["trailing_jump"].as_f64() == Some(0.0) {
                "–".into()
            } else {
                render::price_field(row, "trailing_jump")
            },
            render::status(render::s(row, "status")),
            format!("target {}, stop {}", leg("target"), leg("stoploss")).into(),
        ]);
    }
    doc.table(table);
}

pub(super) async fn basket(rt: &Runtime, args: OrderBasketArgs) -> Result<Output> {
    let orders = read_json_array(&args.input)?;
    let request = Request::post("/basket/orders").form([("orders", orders.to_string())]);
    let sent = write(
        rt,
        &args.confirm,
        request,
        "place all the orders",
        "Basket submitted",
    )
    .await?;
    Ok(match sent {
        Output::View(value, _) if !args.confirm.is_dry_run() => {
            let all = accepted(&value) == value["orders"].as_array().map_or(0, Vec::len);
            Output::check(all, value, basket_view)
        }
        sent => sent,
    })
}

/// How many orders of a basket Dhan took.
fn accepted(value: &Value) -> usize {
    let rows = value["orders"].as_array().into_iter().flatten();
    rows.filter(|row| row["error"].is_null() && !row["order_id"].is_null())
        .count()
}

fn basket_view(value: &Value, doc: &mut Doc) {
    let rows = value["orders"].as_array().map_or(&[][..], Vec::as_slice);
    let good = accepted(value);
    if good == rows.len() {
        doc.success(&format!("All {good} orders submitted"));
    } else {
        doc.warn(&format!("{good} of {} orders submitted", rows.len()));
    }
    if let Some(note) = value["note"].as_str() {
        doc.warn(note);
    }
    let mut table = Table::new(vec![
        Col::number("#"),
        Col::text("ORDER ID"),
        Col::text("STATUS"),
        Col::text("REASON").flex(),
    ]);
    for (row, at) in rows.iter().zip(1..) {
        let unknown = row["order_id"].is_null();
        table.row(vec![
            at.to_string().into(),
            render::field(row, "order_id"),
            render::status(render::s(row, "status")),
            if unknown {
                "no answer from Dhan; look in `teji orders list` before you send it again".into()
            } else {
                render::field(row, "error")
            },
        ]);
    }
    doc.table(table);
}

pub(super) async fn alert_order(rt: &Runtime, args: AlertOrderArgs) -> Result<Output> {
    split_instrument(&args.lhs)?;
    let store = crate::instruments::load()
        .await
        .map_err(anyhow::Error::msg)?;
    let watched = find_instrument(&store, &args.lhs)?;
    let against = [args.value.is_some(), args.than.is_some(), args.than_close];
    ensure!(
        against.into_iter().filter(|given| *given).count() == 1,
        "compare with one of --value, --than or --than-close"
    );
    let mut form = vec![
        ("type", "ato".to_owned()),
        ("name", args.name),
        (
            "lhs_exchange",
            if watched.is_index() {
                "INDICES".into()
            } else {
                watched.exchange.clone()
            },
        ),
        ("lhs_tradingsymbol", watched.tradingsymbol.clone()),
        (
            "lhs_attribute",
            args.indicator.unwrap_or_else(|| "LastTradedPrice".into()),
        ),
        ("operator", args.operator),
        (
            "rhs_type",
            match against {
                [true, ..] => "constant",
                [_, true, _] => "indicator",
                _ => "close",
            }
            .into(),
        ),
        ("timeframe", args.timeframe),
        ("basket", read_json_array(&args.input)?.to_string()),
    ];
    given(
        &mut form,
        &[
            ("rhs_constant", args.value.map(|value| value.to_string())),
            ("rhs_attribute", args.than),
            ("expires", args.expires),
        ],
    );
    let request = Request::post("/alerts").form(form);
    write(
        rt,
        &args.confirm,
        request,
        "place the conditional order",
        "Conditional order submitted",
    )
    .await
}

pub(super) async fn kill_switch(
    rt: &Runtime,
    state: Option<KillSwitchState>,
    confirm: &ConfirmArgs,
) -> Result<Output> {
    let Some(state) = state else {
        let value = read(rt, Request::get("/killswitch")).await?;
        return Ok(Output::view(value, |value, doc| {
            doc.line(vec![match value["kill_switch"].as_str() {
                Some("on") => "Kill switch is on: Dhan takes no orders from you today".into(),
                Some("off") => "Kill switch is off".into(),
                other => format!("Dhan did not say. Its answer was {other:?}").into(),
            }]);
        }));
    };
    let on = state == KillSwitchState::On;
    let request = Request::post("/killswitch").form([("status", if on { "on" } else { "off" })]);
    let (action, done) = if on {
        ("stop trading for the day", "Kill switch turned on")
    } else {
        ("allow trading again", "Kill switch turned off")
    };
    write(rt, confirm, request, action, done).await
}

pub(super) async fn pnl_exit(rt: &Runtime, command: PnlExitCommands) -> Result<Output> {
    match command {
        PnlExitCommands::Status => {
            let value = read(rt, Request::get("/pnl-exit")).await?;
            Ok(Output::view(value, |value, doc| {
                if value["pnl_exit"] == "on" {
                    doc.title("Exit at a day's profit or loss");
                    doc.fields(vec![
                        ("Profit", render::price_field(value, "profit")),
                        ("Loss", render::price_field(value, "loss")),
                        ("Products", render::field(value, "products")),
                        (
                            "Kill switch after",
                            if value["kill_switch"] == true {
                                "yes"
                            } else {
                                "no"
                            }
                            .into(),
                        ),
                    ]);
                } else {
                    doc.empty("No exit is set for today.");
                }
            }))
        }
        PnlExitCommands::Set {
            profit,
            loss,
            intraday,
            delivery,
            kill_switch,
            confirm,
        } => {
            let request = Request::post("/pnl-exit").json(json!({
                "profit": profit,
                "loss": loss,
                "intraday": intraday,
                "delivery": delivery,
                "kill_switch": kill_switch,
            }));
            write(rt, &confirm, request, "set the exit", "Exit set for today").await
        }
        PnlExitCommands::Off { confirm } => {
            let request = Request::delete("/pnl-exit");
            write(rt, &confirm, request, "remove the exit", "Exit removed").await
        }
    }
}

pub(super) async fn movers(rt: &Runtime, args: MoversArgs) -> Result<Output> {
    let preset = args.ranking.preset(&args.kind).with_context(|| {
        if args.kind == "shares" {
            "Dhan ranks shares by gainers, losers or volume; add --of for futures or options"
        } else {
            "Dhan ranks futures and options by volume, oi-gainers or oi-losers, and options also by highest-oi"
        }
    })?;
    let request = Request::get(format!("/screener/presets/{preset}"))
        .query([
            ("per_page", args.limit.to_string()),
            ("tags", args.list.into()),
        ])
        .query(args.expiry.map(|expiry| ("expiry", expiry)));
    let value = read(rt, request).await?;
    Ok(Output::view(value, |value, doc| {
        movers_view(&value["results"], doc);
        if let Some(expiry) = value["expiry"].as_str() {
            doc.hint(&format!(
                "expiring {expiry}; choose another day with --expiry"
            ));
        }
        if value["source"] == "quotes" {
            doc.hint(
                "ranked by teji from quotes of the F&O stocks, as your data plan has no movers",
            );
        }
    }))
}

pub(super) async fn technical(rt: &Runtime, instrument: &str, timeframe: &str) -> Result<Output> {
    let request = Request::get("/technical").query([
        ("i", instrument.to_ascii_uppercase().as_str()),
        (
            "timeframe",
            if timeframe == "day" { "D" } else { timeframe },
        ),
    ]);
    let value = read(rt, request).await?;
    Ok(Output::view(value, |value, doc| {
        doc.title(&render::instrument(value));
        let mut rows = Vec::new();
        readings("", &value["indicators"], &mut rows);
        if rows.is_empty() {
            doc.empty("Dhan sent no readings.");
            return;
        }
        let mut table = Table::new(vec![
            Col::text("INDICATOR"),
            Col::decimal("VALUE"),
            Col::text("DHAN SAYS"),
        ]);
        for (name, value, action) in rows {
            table.row(vec![name.into(), value.into(), action.into()]);
        }
        doc.table(table);
        doc.hint("worked out by Dhan from the last closed candle");
    }))
}

/// Every number in the reply with its name. Dhan groups averages and pivots, and does
/// not document how, so this follows whatever shape it sends.
fn readings(name: &str, value: &Value, rows: &mut Vec<(String, String, String)>) {
    let join = |part: &str| {
        format!("{name} {}", part.replace('_', " "))
            .trim()
            .to_owned()
    };
    match value {
        Value::Object(fields) => {
            let own = fields
                .get("period")
                .or_else(|| fields.get("name"))
                .and_then(crate::util::number_or_text)
                .map_or_else(|| name.to_owned(), |part| join(&part));
            if let Some(reading) = fields.get("value").and_then(crate::util::number_or_text) {
                rows.push((own, reading, render::s(value, "action").to_owned()));
                return;
            }
            for (key, value) in fields {
                if !matches!(key.as_str(), "period" | "name") {
                    readings(
                        format!("{own} {}", key.replace('_', " ")).trim(),
                        value,
                        rows,
                    );
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| readings(name, item, rows)),
        _ => {
            if let Some(reading) = crate::util::number_or_text(value) {
                rows.push((name.to_owned(), reading, String::new()));
            }
        }
    }
}

pub(super) async fn news(rt: &Runtime, args: NewsArgs) -> Result<Output> {
    let mut query = vec![
        ("limit", args.limit.to_string()),
        (
            "category",
            args.category.replace('-', "_").to_ascii_uppercase(),
        ),
    ];
    given(
        &mut query,
        &[
            ("i", args.instrument.map(|name| name.to_ascii_uppercase())),
            ("universe", args.mine.map(|mine| mine.to_ascii_uppercase())),
        ],
    );
    let value = read(rt, Request::get("/news").query(query)).await?;
    Ok(Output::view(value, |value, doc| {
        render::records(
            value,
            &["published_at", "tradingsymbol", "sentiment", "title"],
            doc,
        );
    }))
}

pub(super) async fn company(rt: &Runtime, instrument: &str) -> Result<Output> {
    let name = instrument.to_ascii_uppercase();
    let request = Request::get("/company").query([("i", name.as_str())]);
    let value = read(rt, request).await?;
    value["overview"]
        .as_object()
        .context("Dhan has no details of this company")?;
    Ok(Output::view(value, |value, doc| {
        doc.title(&render::instrument(value));
        doc.fields(company_fields(value));
    }))
}

/// What Dhan says about a company, with the units it leaves out.
pub(crate) const COMPANY: [(&str, &str, &str, &str); 17] = [
    ("52-week high", "overview", "fifty_two_week_high", ""),
    ("52-week low", "overview", "fifty_two_week_low", ""),
    ("Market cap", "overview", "market_cap", " Cr"),
    ("Sector", "overview", "sector", ""),
    ("Industry", "overview", "industry", ""),
    ("EPS", "overview", "eps", ""),
    ("Book value", "overview", "book_value", ""),
    ("EBITDA", "overview", "ebitda", " Cr"),
    ("Dividend yield", "overview", "dividend_yield", "%"),
    ("P/E", "ratios", "pe_ratio", ""),
    ("P/B", "ratios", "pb_ratio", ""),
    ("Debt to equity", "ratios", "debt_to_equity", ""),
    ("ROE", "ratios", "roe", "%"),
    ("ROCE", "ratios", "roce", "%"),
    ("Promoters", "shareholding", "promoter_holding", "%"),
    ("Foreign funds", "shareholding", "fii_holding", "%"),
    ("Indian funds", "shareholding", "dii_holding", "%"),
];

/// The fields that Dhan has a value for.
pub(crate) fn company_facts(value: &Value) -> Vec<(&'static str, String)> {
    COMPANY
        .iter()
        .filter_map(|(label, section, key, unit)| {
            let text = match &value[section][key] {
                Value::Number(number) => crate::tui::format::price(number.as_f64()?),
                Value::String(text) if !text.is_empty() => text.clone(),
                _ => return None,
            };
            Some((*label, format!("{text}{unit}")))
        })
        .collect()
}

fn company_fields(value: &Value) -> Vec<(&'static str, render::Cell)> {
    company_facts(value)
        .into_iter()
        .map(|(label, text)| (label, text.into()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::readings;
    use serde_json::json;

    #[test]
    fn technical_data_is_read_in_every_shape_dhan_describes() {
        let read = |value| {
            let mut rows = Vec::new();
            readings("", &value, &mut rows);
            rows.into_iter()
                .map(|(name, value, action)| format!("{name}={value} {action}").trim().to_owned())
                .collect::<Vec<_>>()
        };
        // The documentation's shape, then the one in Dhan's Python library.
        assert_eq!(
            read(json!({ "SMA_20": { "value": 12.84 } })),
            ["SMA 20=12.84 –"]
        );
        assert_eq!(
            read(json!({
                "SMA": [{ "period": 5, "value": 1.5, "action": "BUY" }, { "period": 10, "value": 2 }],
                "PIVOT": { "CLASSIC": { "R1": 9.5, "S1": 7 } },
                "STOCH": null
            })),
            [
                "PIVOT CLASSIC R1=9.5",
                "PIVOT CLASSIC S1=7",
                "SMA 5=1.5 BUY",
                "SMA 10=2 –"
            ]
        );
    }
}
