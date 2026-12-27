//! Past trades and the ledger. Dhan sends both, and Kite CLI has neither.

use crate::app::output::Output;
use crate::app::render::{self, Cell, Col, Doc, Table};
use crate::app::runtime::Runtime;
use crate::cli::RangeArgs;
use crate::instruments::{self, InstrumentStore};
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};
use std::io::{self, Write};
use std::time::{Duration, SystemTime};
use teji_client::dhan::{dhan_token, order_type, product, segment};
use teji_client::{Error, Request, TejiClient};

/// More pages than this means the page number is being ignored.
const MAX_PAGES: usize = 2_000;
/// Dhan allows twenty of these requests a second.
const PAUSE: Duration = Duration::from_millis(60);

/// The CSV columns of each report, which are also its JSON keys.
const TRADE_COLUMNS: [&str; 24] = [
    "time",
    "trade_id",
    "order_id",
    "exchange_order_id",
    "exchange",
    "tradingsymbol",
    "name",
    "isin",
    "instrument",
    "expiry",
    "strike",
    "option_type",
    "transaction_type",
    "product",
    "order_type",
    "quantity",
    "price",
    "value",
    "brokerage",
    "stt",
    "exchange_charges",
    "gst",
    "sebi_charges",
    "stamp_duty",
];
const LEDGER_COLUMNS: [&str; 8] = [
    "date",
    "description",
    "type",
    "exchange",
    "voucher",
    "debit",
    "credit",
    "balance",
];

/// The six charges on a trade, and Dhan's name for each.
const CHARGES: [(&str, &str); 6] = [
    ("brokerage", "brokerageCharges"),
    ("stt", "stt"),
    ("exchange_charges", "exchangeTransactionCharges"),
    ("gst", "serviceTax"),
    ("sebi_charges", "sebiTax"),
    ("stamp_duty", "stampDuty"),
];

fn range(args: &RangeArgs) -> Result<(String, String)> {
    let to = args.to.clone().unwrap_or_else(instruments::today_ist);
    ensure!(args.from <= to, "--from is after --to");
    Ok((args.from.clone(), to))
}

/// The dates that the last `days` days start and end on.
pub(crate) fn last_days(days: u16) -> (String, String) {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |now| now.as_secs());
    let from = now.saturating_sub(u64::from(days) * 86_400);
    (instruments::ist_date(from), instruments::ist_date(now))
}

/// Dhan answers an account with nothing to list with this error.
async fn rows(api: &TejiClient, request: Request) -> Result<Vec<Value>> {
    match api.call(request).raw().await {
        Ok(Value::Array(rows)) => Ok(rows),
        Ok(Value::Null) => Ok(Vec::new()),
        Ok(row) => Ok(vec![row]),
        Err(Error::Api(error)) if error.message.starts_with("DH-1111") => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

pub async fn trades(rt: &Runtime, args: RangeArgs) -> Result<Output> {
    let (from, to) = range(&args)?;
    let trades = rt.explain(fetch_trades(&rt.client()?, &from, &to).await)?;
    report(trades, &TRADE_COLUMNS, args.csv, trades_view)
}

pub(crate) async fn fetch_trades(api: &TejiClient, from: &str, to: &str) -> Result<Vec<Value>> {
    let mut found: Vec<Value> = Vec::new();
    let mut last = Vec::new();
    for page in 0.. {
        ensure!(
            page < MAX_PAGES,
            "Dhan sent {MAX_PAGES} pages of trades and did not stop"
        );
        let page_rows = rows(api, Request::get(format!("/v2/trades/{from}/{to}/{page}"))).await?;
        // The same page twice also ends the list, so no trade is counted again.
        if page_rows.is_empty() || page_rows == last {
            break;
        }
        found.extend(page_rows.iter().cloned());
        last = page_rows;
        tokio::time::sleep(PAUSE).await;
    }
    // Names only. Without the list, a trade keeps the name Dhan gave it.
    let store = if found.is_empty() {
        None
    } else {
        instruments::shared_store().await.ok()
    };
    found
        .iter()
        .map(|row| trade(row, store.as_deref()))
        .collect()
}

pub async fn ledger(rt: &Runtime, args: RangeArgs) -> Result<Output> {
    let (from, to) = range(&args)?;
    let entries = rt.explain(fetch_ledger(&rt.client()?, &from, &to).await)?;
    report(entries, &LEDGER_COLUMNS, args.csv, ledger_view)
}

pub(crate) async fn fetch_ledger(api: &TejiClient, from: &str, to: &str) -> Result<Vec<Value>> {
    let request = Request::get("/v2/ledger").query([("from-date", from), ("to-date", to)]);
    rows(api, request).await?.iter().map(entry).collect()
}

fn report(
    rows: Vec<Value>,
    columns: &[&str],
    csv: bool,
    view: fn(&Value, &mut Doc),
) -> Result<Output> {
    if !csv {
        return Ok(Output::view(Value::Array(rows), view));
    }
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(columns)?;
    for row in &rows {
        writer.write_record(columns.iter().map(|key| match &row[*key] {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }))?;
    }
    io::stdout().lock().write_all(&writer.into_inner()?)?;
    Ok(Output::None)
}

/// Dhan writes nothing as `NA`, an empty string or null.
fn text(row: &Value, key: &str) -> Value {
    match &row[key] {
        Value::String(text) if !matches!(text.trim(), "" | "NA") => json!(text.trim()),
        Value::Number(number) => json!(number.to_string()),
        _ => Value::Null,
    }
}

/// An amount, which the ledger sends as text. Blank means there is none.
fn amount(row: &Value, key: &str) -> Result<Option<f64>> {
    let value = &row[key];
    if let Some(number) = value.as_f64() {
        return Ok(Some(number));
    }
    let text = value.as_str().unwrap_or_default().replace(',', "");
    if matches!(text.trim(), "" | "NA") {
        return Ok(None);
    }
    text.trim()
        .parse()
        .ok()
        .filter(|number: &f64| number.is_finite())
        .map(Some)
        .with_context(|| format!("unexpected {key} from Dhan: {value}"))
}

fn needed(row: &Value, key: &str) -> Result<f64> {
    amount(row, key)?.with_context(|| format!("Dhan sent a trade without {key}"))
}

/// Adding decimals leaves noise after the fourth place.
fn round(number: f64) -> f64 {
    (number * 10_000.0).round() / 10_000.0
}

/// A whole number without the `.0`.
fn whole(number: f64) -> Value {
    #[expect(clippy::cast_possible_truncation, reason = "a whole number in range")]
    if number.fract() == 0.0 && number.abs() < 1e15 {
        json!(number as i64)
    } else {
        json!(number)
    }
}

fn trade(row: &Value, store: Option<&InstrumentStore>) -> Result<Value> {
    let dhan_segment = row["exchangeSegment"].as_str().unwrap_or_default();
    let known = segment(dhan_segment);
    let exchange = known.map_or(dhan_segment, |(exchange, _)| exchange);
    let listed = known
        .and_then(|(_, segment)| {
            let id = text(row, "securityId").as_str()?.parse().ok()?;
            dhan_token(id, segment)
        })
        .and_then(|token| store?.by_token(token));
    let name = text(row, "customSymbol");
    let quantity = needed(row, "tradedQuantity")?;
    let price = needed(row, "tradedPrice")?;
    let mut trade = json!({
        "time": match text(row, "exchangeTime") {
            Value::Null => text(row, "createTime"),
            time => time,
        },
        "trade_id": text(row, "exchangeTradeId"),
        "order_id": text(row, "orderId"),
        "exchange_order_id": text(row, "exchangeOrderId"),
        "exchange": exchange,
        "tradingsymbol": match listed {
            Some(listed) => json!(listed.tradingsymbol),
            None => match text(row, "tradingSymbol") {
                Value::Null => name.clone(),
                symbol => symbol,
            },
        },
        "name": name,
        "isin": text(row, "isin"),
        "instrument": text(row, "instrument"),
        "expiry": text(row, "drvExpiryDate"),
        "strike": amount(row, "drvStrikePrice")?.filter(|strike| *strike > 0.0),
        "option_type": text(row, "drvOptionType"),
        "transaction_type": text(row, "transactionType"),
        "product": row["productType"].as_str().map(product),
        "order_type": row["orderType"].as_str().map(order_type),
        "quantity": whole(quantity),
        "price": price,
        // Dhan lists commodity and currency contracts in lots of one, so the
        // number of units behind the quantity is not known.
        "value": matches!(exchange, "NSE" | "BSE" | "NFO" | "BFO")
            .then(|| round(quantity * price)),
    });
    let fields = trade.as_object_mut().context("a trade is an object")?;
    let mut charges = Map::new();
    let mut total = 0.0;
    for (key, dhan) in CHARGES {
        let charge = amount(row, dhan)?;
        total += charge.unwrap_or(0.0);
        charges.insert(key.into(), json!(charge));
    }
    fields.extend(charges);
    fields.insert("charges".into(), json!(round(total)));
    Ok(trade)
}

fn entry(row: &Value) -> Result<Value> {
    let date = text(row, "voucherdate");
    Ok(json!({
        "date": date.as_str().and_then(iso_date).map_or(date.clone(), Value::from),
        "description": text(row, "narration"),
        "type": text(row, "voucherdesc"),
        "exchange": text(row, "exchange"),
        "voucher": text(row, "vouchernumber"),
        "debit": amount(row, "debit")?,
        "credit": amount(row, "credit")?,
        "balance": amount(row, "runbal")?,
    }))
}

/// `Nov 03, 2026` as `2026-11-03`.
fn iso_date(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (month_day, year) = text.split_once(',')?;
    let (month, day) = month_day.trim().split_once(' ')?;
    let month = MONTHS
        .iter()
        .position(|name| name.eq_ignore_ascii_case(month))?
        + 1;
    let (day, year): (u8, u16) = (day.trim().parse().ok()?, year.trim().parse().ok()?);
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

fn money(value: &Value) -> Cell {
    render::nullable_price(value, "")
}

fn trades_view(value: &Value, doc: &mut Doc) {
    let rows = value.as_array().map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        doc.empty("No trades in that period.");
        return;
    }
    let mut table = Table::new(vec![
        Col::text("TIME"),
        Col::text("SIDE"),
        Col::text("INSTRUMENT").flex(),
        Col::text("PRODUCT").drop(2),
        Col::number("QTY"),
        Col::decimal("PRICE"),
        Col::decimal("VALUE").drop(1),
        Col::decimal("CHARGES"),
    ]);
    let (mut buys, mut sells, mut charges) = (0.0, 0.0, 0.0);
    let mut unvalued = 0;
    for row in rows {
        match row["value"].as_f64() {
            Some(value) if row["transaction_type"] == "BUY" => buys += value,
            Some(value) => sells += value,
            None => unvalued += 1,
        }
        charges += row["charges"].as_f64().unwrap_or(0.0);
        table.row(vec![
            render::s(row, "time").get(..16).unwrap_or("–").into(),
            render::status(render::s(row, "transaction_type")),
            render::instrument(row).into(),
            render::field(row, "product"),
            render::qty_field(row, "quantity"),
            money(&row["price"]),
            money(&row["value"]),
            money(&row["charges"]),
        ]);
    }
    doc.table(table);
    doc.blank().fields(vec![
        ("Trades", rows.len().to_string().into()),
        ("Bought", render::price(buys, "")),
        ("Sold", render::price(sells, "")),
        ("Charges", render::price(charges, "")),
    ]);
    if unvalued > 0 {
        doc.warn(&format!(
            "{unvalued} commodity or currency trades have no value here: Dhan does not say how many units a lot is"
        ));
    }
}

fn ledger_view(value: &Value, doc: &mut Doc) {
    let rows = value.as_array().map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        doc.empty("No ledger entries in that period.");
        return;
    }
    let mut table = Table::new(vec![
        Col::text("DATE"),
        Col::text("DESCRIPTION").flex(),
        Col::text("TYPE").drop(1),
        Col::decimal("DEBIT"),
        Col::decimal("CREDIT"),
        Col::decimal("BALANCE"),
    ]);
    for row in rows {
        table.row(vec![
            render::field(row, "date"),
            render::field(row, "description"),
            render::field(row, "type"),
            money(&row["debit"]),
            money(&row["credit"]),
            money(&row["balance"]),
        ]);
    }
    doc.table(table);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample reply in Dhan's documentation.
    fn idea() -> Value {
        json!({
            "dhanClientId": "1000000132", "orderId": "112111182198",
            "exchangeOrderId": "1100000012345678", "exchangeTradeId": "50012345",
            "transactionType": "BUY", "exchangeSegment": "NSE_EQ", "productType": "INTRADAY",
            "orderType": "MARKET", "customSymbol": "Vodafone Idea", "securityId": "14366",
            "tradedQuantity": 1, "tradedPrice": 12.97, "isin": "INE669E01016",
            "instrument": "EQUITY", "sebiTax": 0.0, "stt": 0.01, "brokerageCharges": 0.0,
            "serviceTax": 0.0, "exchangeTransactionCharges": 0.0, "stampDuty": 0.0,
            "createTime": "2026-11-13 09:15:02", "updateTime": "2026-11-13 09:15:03",
            "exchangeTime": "2026-11-13 09:15:03", "drvExpiryDate": "NA",
            "drvOptionType": "NA", "drvStrikePrice": 0.0
        })
    }

    #[test]
    fn the_documented_trade_reads_as_a_row_with_every_csv_column() {
        let row = trade(&idea(), None).unwrap();
        for column in TRADE_COLUMNS {
            assert!(row.get(column).is_some(), "{column}");
        }
        assert_eq!(
            (&row["product"], &row["quantity"]),
            (&json!("MIS"), &json!(1))
        );
        // Without the instrument list, Dhan's name is used.
        assert_eq!(row["tradingsymbol"], "Vodafone Idea");
        assert_eq!(
            (&row["value"], &row["charges"]),
            (&json!(12.97), &json!(0.01))
        );
        assert_eq!(
            (&row["expiry"], &row["strike"]),
            (&Value::Null, &Value::Null)
        );
    }

    #[test]
    fn a_commodity_trade_has_no_value() {
        let mut gold = idea();
        gold["exchangeSegment"] = json!("MCX_COMM");
        assert_eq!(trade(&gold, None).unwrap()["value"], Value::Null);
    }

    #[test]
    fn a_trade_without_a_price_is_an_error_not_a_zero() {
        let mut row = idea();
        row["tradedPrice"] = Value::Null;
        assert!(
            trade(&row, None)
                .unwrap_err()
                .to_string()
                .contains("tradedPrice")
        );
    }

    #[test]
    fn the_documented_ledger_entry_reads_as_numbers_and_an_iso_date() {
        let row = entry(&json!({
            "dhanClientId": "1000000132", "narration": "FUNDS DEPOSITED",
            "voucherdate": "Nov 03, 2026", "exchange": "ALL", "voucherdesc": "PAYIN",
            "vouchernumber": "202611030001", "debit": "0.00", "credit": "25,000.00",
            "runbal": "-1,25,000.50"
        }))
        .unwrap();
        for column in LEDGER_COLUMNS {
            assert!(row.get(column).is_some(), "{column}");
        }
        assert_eq!(row["date"], "2026-11-03");
        assert_eq!(
            (&row["credit"], &row["balance"]),
            (&json!(25_000.0), &json!(-125_000.5))
        );
        assert_eq!(
            entry(&json!({"voucherdate": "2026-11-03"})).unwrap()["date"],
            "2026-11-03"
        );
    }
}
