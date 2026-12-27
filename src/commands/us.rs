//! Commands for US stocks. Reads show Dhan's own fields, as Kite has none for them.

use super::dhan::{given, read, write};
use crate::app::output::Output;
use crate::app::render::{self, Cell, Col, Doc, Table};
use crate::app::runtime::Runtime;
use crate::cli::{UsCommands, UsOrderArgs};
use crate::instruments::UsStocks;
use crate::tui::format::usd;
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use teji_client::Request;
use teji_client::ticker::DhanFeed;

async fn stocks() -> Result<&'static UsStocks> {
    UsStocks::load().await.map_err(anyhow::Error::msg)
}

pub(super) async fn handle(rt: &Runtime, command: UsCommands) -> Result<Output> {
    let get = |path: &str| read(rt, Request::get(format!("/v2/globalstocks/{path}")));
    match command {
        UsCommands::Search { words, limit } => {
            let mut found = stocks().await?.search(&words.join(" "));
            found.truncate(limit);
            Ok(Output::view(json!(found), search_view))
        }
        UsCommands::Price { symbols, watch } => {
            let list = stocks().await?;
            let mut labels = HashMap::new();
            for symbol in symbols {
                let stock = list.find(&symbol).map_err(anyhow::Error::msg)?;
                let token = stock.token().ok_or_else(|| anyhow!("no such stock"))?;
                labels.insert(token, stock.symbol.clone());
            }
            let tokens: Vec<u32> = labels.keys().copied().collect();
            super::stream::watch_feed(rt, DhanFeed::Us, (tokens, labels), watch).await
        }
        UsCommands::Status => Ok(Output::view(get("marketstatus").await?, status_view)),
        UsCommands::Funds => Ok(Output::view(get("fundlimit").await?, funds_view)),
        UsCommands::Holdings => Ok(Output::view(get("holdings").await?, holdings_view)),
        UsCommands::Orders { order_id } => {
            let path = order_id.map_or_else(|| "orders".into(), |id| format!("orders/{id}"));
            Ok(Output::view(get(&path).await?, orders_view))
        }
        UsCommands::Trades { symbol } => {
            let path = match symbol {
                Some(symbol) => {
                    let stock = stocks().await?.find(&symbol).map_err(anyhow::Error::msg)?;
                    format!("trades/{}", stock.security_id)
                }
                None => "trades".into(),
            };
            Ok(Output::view(get(&path).await?, trades_view))
        }
        UsCommands::Cost {
            symbol,
            quantity,
            price,
            sell,
        } => {
            let stock = stocks().await?.find(&symbol).map_err(anyhow::Error::msg)?;
            stock.order(Some(quantity)).map_err(anyhow::Error::msg)?;
            let body = json!({
                "securityId": stock.security_id.to_string(),
                "price": price.to_string(),
                "quantity": quantity.to_string(),
                "transactionType": if sell { "SELL" } else { "BUY" },
            });
            let ask = |what: &str| {
                let path = format!("/v2/globalstocks/{what}");
                read(rt, Request::post(path).json(body.clone()))
            };
            let (margin, charges) = (ask("margincalculator").await?, ask("transEstimate").await?);
            let cost = json!({ "margin": margin, "charges": charges });
            Ok(Output::view(cost, cost_view))
        }
        UsCommands::Buy(args) => place(rt, "BUY", args).await,
        UsCommands::Sell(args) => place(rt, "SELL", args).await,
        UsCommands::Modify {
            order_id,
            quantity,
            price,
            confirm,
        } => {
            let mut form = Vec::new();
            let text = |number: Option<f64>| number.map(|number| number.to_string());
            given(
                &mut form,
                &[("quantity", text(quantity)), ("price", text(price))],
            );
            let request = Request::put(format!("/us/orders/{order_id}")).form(form);
            write(
                rt,
                &confirm,
                request,
                "change the order",
                "Change submitted",
            )
            .await
        }
        UsCommands::Cancel { order_id, confirm } => {
            let request = Request::delete(format!("/us/orders/{order_id}"));
            let done = "Cancellation submitted";
            write(rt, &confirm, request, "cancel the order", done).await
        }
    }
}

async fn place(rt: &Runtime, side: &str, args: UsOrderArgs) -> Result<Output> {
    let stock = stocks()
        .await?
        .find(&args.symbol)
        .map_err(anyhow::Error::msg)?;
    let mut form = vec![("transaction_type", side.to_owned())];
    match stock.order(args.quantity) {
        Ok(fields) => form.extend(fields),
        Err(why) => bail!(why),
    }
    let text = |number: Option<f64>| number.map(|number| number.to_string());
    given(
        &mut form,
        &[
            ("quantity", text(args.quantity)),
            ("amount", text(args.amount)),
            ("price", text(args.price)),
            ("trigger_price", text(args.trigger_price)),
            ("after_market", args.after_market.then(|| "true".into())),
            ("tag", args.tag),
        ],
    );
    let request = Request::post("/us/orders").form(form);
    let (action, done) = ("place the order", "Order submitted");
    write(rt, &args.confirm, request, action, done).await
}

fn rows<'a>(value: &'a Value, empty: &str, doc: &mut Doc) -> &'a [Value] {
    let rows = value.as_array().map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        doc.empty(empty);
    }
    rows
}

fn number(row: &Value, key: &str) -> Option<f64> {
    let value = &row[key];
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn dollars(row: &Value, key: &str) -> Cell {
    number(row, key).map_or_else(|| "–".into(), |value| usd(value).into())
}

/// Dollars, with a dash for the zero that Dhan sends when there is no price.
fn price(row: &Value, key: &str) -> Cell {
    if number(row, key) == Some(0.0) {
        "–".into()
    } else {
        dollars(row, key)
    }
}

fn search_view(value: &Value, doc: &mut Doc) {
    let rows = rows(value, "No US stock has that in its symbol or name.", doc);
    if rows.is_empty() {
        return;
    }
    let mut table = Table::new(vec![
        Col::text("SYMBOL"),
        Col::text("NAME").flex(),
        Col::text("EXCHANGE").drop(1),
        Col::text("SOLD IN PARTS"),
    ]);
    for row in rows {
        let parts = row["part_shares"] == true;
        table.row(vec![
            render::field(row, "symbol"),
            render::field(row, "name"),
            render::field(row, "exchange"),
            if parts { "yes" } else { "no" }.into(),
        ]);
    }
    doc.table(table);
}

fn status_view(value: &Value, doc: &mut Doc) {
    let open = value["status"] == "OPEN";
    doc.title(&format!(
        "The US market is {}",
        if open { "open" } else { "closed" }
    ));
    doc.fields(vec![
        ("Opens", render::field(value, "marketOpenTime")),
        ("Closes", render::field(value, "marketCloseTime")),
    ]);
    doc.hint("New York time");
}

fn funds_view(value: &Value, doc: &mut Doc) {
    doc.title("US account");
    doc.fields(vec![
        ("Free to use", dollars(value, "availableCash")),
        ("Cash", dollars(value, "actualCash")),
        ("Settled", dollars(value, "settledCash")),
        ("Not settled yet", dollars(value, "unsettledCash")),
        ("Used", dollars(value, "marginUtilized")),
    ]);
}

fn holdings_view(value: &Value, doc: &mut Doc) {
    let rows = rows(value, "No US shares.", doc);
    if rows.is_empty() {
        return;
    }
    let mut table = Table::new(vec![
        Col::text("SYMBOL"),
        Col::number("QTY"),
        Col::decimal("AVG").drop(1),
        Col::decimal("LTP"),
        Col::decimal("VALUE"),
        Col::decimal("GAIN"),
    ]);
    for row in rows {
        table.row(vec![
            render::field(row, "tradingSymbol"),
            render::field(row, "quantity"),
            dollars(row, "avgCostPrice"),
            dollars(row, "ltp"),
            dollars(row, "currentValue"),
            dollars(row, "gainValue"),
        ]);
    }
    doc.table(table);
    let total = |key| usd(rows.iter().filter_map(|row| number(row, key)).sum());
    doc.fields(vec![
        ("Value", total("currentValue").into()),
        ("Gain", total("gainValue").into()),
    ]);
}

fn orders_view(value: &Value, doc: &mut Doc) {
    let rows = rows(value, "No US orders today.", doc);
    if rows.is_empty() {
        return;
    }
    let mut table = Table::new(vec![
        Col::text("ORDER ID"),
        Col::text("SYMBOL"),
        Col::text("SIDE"),
        Col::text("TYPE").drop(1),
        Col::number("QTY"),
        Col::decimal("AMOUNT").drop(2),
        Col::decimal("PRICE"),
        Col::decimal("TRIGGER").drop(3),
        Col::text("STATUS"),
        Col::text("REASON").flex().drop(4),
    ]);
    for row in rows {
        table.row(vec![
            render::field(row, "orderId"),
            render::field(row, "tradingSymbol"),
            render::field(row, "transactionType"),
            render::field(row, "orderType"),
            render::field(row, "quantity"),
            price(row, "amount"),
            price(row, "price"),
            price(row, "triggerPrice"),
            render::status(render::s(row, "orderStatus")),
            render::field(row, "omsErrorDescription"),
        ]);
    }
    doc.table(table);
}

fn trades_view(value: &Value, doc: &mut Doc) {
    let rows = rows(value, "No US trades.", doc);
    if rows.is_empty() {
        return;
    }
    let mut table = Table::new(vec![
        Col::text("TIME").drop(1),
        Col::text("SYMBOL"),
        Col::text("SIDE"),
        Col::number("QTY"),
        Col::decimal("PRICE"),
        Col::decimal("VALUE"),
        Col::decimal("BROKERAGE").drop(2),
        Col::decimal("OTHER CHARGES").drop(3),
    ]);
    for row in rows {
        table.row(vec![
            render::field(row, "exchangeTime"),
            render::field(row, "tradingSymbol"),
            render::field(row, "transactionType"),
            render::field(row, "tradedQuantity"),
            dollars(row, "tradedPrice"),
            dollars(row, "tradeValue"),
            dollars(row, "brokerage"),
            dollars(row, "otherCharges"),
        ]);
    }
    doc.table(table);
}

fn cost_view(value: &Value, doc: &mut Doc) {
    let (margin, charges) = (&value["margin"], &value["charges"]);
    doc.fields(vec![
        ("Needed", dollars(margin, "totalMargin")),
        ("Free to use", dollars(margin, "availableBal")),
        ("Missing", price(margin, "insufficientBal")),
        ("Brokerage", dollars(charges, "brokerage")),
        ("Exchange charges", dollars(charges, "exchangeCharges")),
        ("Turnover fee", dollars(charges, "turnOverFee")),
        ("GST", dollars(charges, "gstCharges")),
        ("Other charges", dollars(charges, "otherCharges")),
    ]);
}
