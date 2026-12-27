//! Positions, funds, orders and trades, reshaped from Dhan's rows into Kite's.

use super::{Names, Row, Rows, Shaped, segment};
use serde_json::{Value, json};

/// Where a row's instrument trades, what Kite would call it, and its token.
///
/// Dhan's own name for a contract, `NIFTY-Dec2026-25000-CE`, is not the one teji
/// searches by, so contracts take their name from the instrument list. A contract
/// the list does not have keeps Dhan's name.
fn instrument(row: Row, names: Names) -> Shaped<(String, String, u32)> {
    let dhan_segment = row.text("exchangeSegment")?;
    let name = row.text("tradingSymbol")?;
    let Some((exchange, segment)) = segment(&dhan_segment) else {
        return Ok((dhan_segment, name, 0));
    };
    let token = row
        .text("securityId")?
        .parse()
        .ok()
        .and_then(|id| super::dhan_token(id, segment))
        .unwrap_or(0);
    let cash = matches!(exchange, "NSE" | "BSE");
    let name = names
        .filter(|_| !cash)
        .and_then(|names| names.by_token(token))
        .map_or(name, |found| found.tradingsymbol);
    Ok((exchange.to_owned(), name, token))
}

/// Kite's name for a Dhan product. Any other product keeps its name.
#[must_use]
pub fn product(dhan: &str) -> &str {
    match dhan {
        "INTRADAY" => "MIS",
        "MARGIN" => "NRML",
        other => other,
    }
}

/// Kite's name for a Dhan order type. Any other type keeps its name.
#[must_use]
pub fn order_type(dhan: &str) -> &str {
    match dhan {
        "STOP_LOSS" => "SL",
        "STOP_LOSS_MARKET" => "SL-M",
        other => other,
    }
}

/// Dhan sends no last price, no previous close and no day's profit. The last
/// price follows from the open profit. A position opened today made its whole
/// profit today; for one carried over, the day's profit is left out, not zero.
pub(super) fn positions(data: &Value, names: Names) -> Shaped<Value> {
    let net = data
        .rows()
        .map(|row| {
            let (exchange, tradingsymbol, token) = instrument(row, names)?;
            let quantity = row.num("netQty")?;
            let average = row.num("costPrice")?;
            let realised = row.num("realizedProfit")?;
            let unrealised = row.num("unrealizedProfit")?;
            let multiplier = row.num_or_zero("multiplier")?.max(1.0);
            let units = quantity * multiplier;
            // Dhan lists MCX contracts in lots of one, so the units are unknown.
            let last_price = if units == 0.0 || exchange == "MCX" {
                0.0
            } else {
                round(average + unrealised / units)
            };
            let (buys, sells) = (row.num("buyQty")?, row.num("sellQty")?);
            let (buy_price, sell_price) = (row.num("buyAvg")?, row.num("sellAvg")?);
            let day_buys = row.num_or_zero("dayBuyQty")?;
            let day_sells = row.num_or_zero("daySellQty")?;
            let day_buy_value = row.num_or_zero("dayBuyValue")?;
            let day_sell_value = row.num_or_zero("daySellValue")?;
            let carried_buys = row.num("carryForwardBuyQty")?;
            let carried_sells = row.num("carryForwardSellQty")?;
            let pnl = round(realised + unrealised);
            let price = |value: f64, quantity: f64| {
                if quantity == 0.0 {
                    0.0
                } else {
                    round(value / quantity)
                }
            };
            let mut position = json!({
                "tradingsymbol": tradingsymbol,
                "exchange": exchange,
                "instrument_token": token,
                "product": product(&row.text("productType")?),
                "quantity": whole(quantity),
                "overnight_quantity": whole(carried_buys - carried_sells),
                "multiplier": multiplier,
                "average_price": average,
                "close_price": 0.0,
                "last_price": last_price,
                "value": round(sells * sell_price - buys * buy_price),
                "pnl": pnl,
                "unrealised": unrealised,
                "realised": realised,
                "buy_quantity": whole(buys),
                "buy_price": buy_price,
                "buy_value": round(buys * buy_price),
                "buy_m2m": 0.0,
                "sell_quantity": whole(sells),
                "sell_price": sell_price,
                "sell_value": round(sells * sell_price),
                "sell_m2m": 0.0,
                "day_buy_quantity": whole(day_buys),
                "day_buy_price": price(day_buy_value, day_buys),
                "day_buy_value": day_buy_value,
                "day_sell_quantity": whole(day_sells),
                "day_sell_price": price(day_sell_value, day_sells),
                "day_sell_value": day_sell_value,
            });
            if carried_buys == 0.0 && carried_sells == 0.0 {
                position["m2m"] = json!(pnl);
            }
            Ok(position)
        })
        .collect::<Shaped<Vec<_>>>()?;
    Ok(json!({ "net": net }))
}

/// Dhan has one balance for every segment, and no split of the margin in use. A
/// figure Dhan does not have is `null`.
pub(super) fn segment_funds(data: &Value, _: Names) -> Shaped<Value> {
    let row = Row(data);
    // Dhan spells it this way.
    let net = row.num("availabelBalance")?;
    Ok(json!({
        "enabled": true,
        "net": net,
        "available": {
            "opening_balance": row.num("sodLimit")?,
            "collateral": row.num("collateralAmount")?,
            "live_balance": net,
            "receivable": row.num("receiveableAmount")?,
            "withdrawable": row.num("withdrawableBalance")?,
            "adhoc_margin": null,
            "cash": null,
            "intraday_payin": null,
        },
        "utilised": {
            "debits": row.num("utilizedAmount")?,
            "payout": row.num("blockedPayoutAmount")?,
            "exposure": null,
            "m2m_realised": null,
            "m2m_unrealised": null,
            "option_premium": null,
            "span": null,
            "holding_sales": null,
            "turnover": null,
            "liquid_collateral": null,
            "stock_collateral": null,
            "delivery": null,
        },
    }))
}

pub(super) fn funds(data: &Value, names: Names) -> Shaped<Value> {
    Ok(json!({ "equity": segment_funds(data, names)? }))
}

/// Dhan's profile has no name or email.
pub(super) fn profile(data: &Value, _: Names) -> Shaped<Value> {
    Ok(json!({
        "user_id": Row(data).text("dhanClientId")?,
        "broker": "DHAN",
        "segments": data["activeSegment"],
        "token_validity": data["tokenValidity"],
        "ddpi": data["ddpi"],
        "mtf": data["mtf"],
        "data_plan": data["dataPlan"],
        "data_validity": data["dataValidity"],
    }))
}

/// Whether an order waits at the exchange. Some of Dhan's pages have `MODIFIED`, for an
/// order that was changed and still waits.
pub(super) fn waiting(dhan: &str) -> bool {
    matches!(dhan, "PENDING" | "PART_TRADED" | "MODIFIED")
}

/// Kite's status for a Dhan order. Dhan keeps a stop order `PENDING` from the
/// moment it is placed, and does not say when its trigger is hit.
fn status(dhan: &str, order_type: &str) -> String {
    match dhan {
        "TRANSIT" => "PUT ORDER REQ RECEIVED",
        "PENDING" | "MODIFIED" if order_type.starts_with("SL") => "TRIGGER PENDING",
        status if waiting(status) => "OPEN",
        "TRADED" => "COMPLETE",
        other => other,
    }
    .to_owned()
}

fn order(row: Row, names: Names) -> Shaped<Value> {
    let (exchange, tradingsymbol, token) = instrument(row, names)?;
    let dhan_type = row.text("orderType")?;
    let order_type = order_type(&dhan_type);
    let dhan_status = row.text("orderStatus")?;
    let status = status(&dhan_status, order_type);
    let (quantity, filled) = (row.num("quantity")?, row.num_or_zero("filledQty")?);
    let remaining = quantity - filled;
    let open = dhan_status == "TRANSIT" || waiting(&dhan_status);
    let ended = matches!(dhan_status.as_str(), "CANCELLED" | "EXPIRED");
    let reference = row.optional("correlationId");
    let tag = reference.as_deref().and_then(super::trade::tag);
    Ok(json!({
        "placed_by": row.optional("dhanClientId").unwrap_or_default(),
        "order_id": row.text("orderId")?,
        "exchange_order_id": row.optional("exchangeOrderId"),
        "status": status,
        "status_message": row.optional("omsErrorDescription"),
        "status_message_raw": row.optional("omsErrorCode"),
        "order_timestamp": row.text("createTime")?,
        "exchange_update_timestamp": row.optional("updateTime"),
        "exchange_timestamp": row.optional("exchangeTime"),
        "variety": if row.0["afterMarketOrder"] == true { "amo" } else { "regular" },
        "exchange": exchange,
        "tradingsymbol": tradingsymbol,
        "instrument_token": token,
        "order_type": order_type,
        "transaction_type": row.text("transactionType")?,
        "validity": row.text("validity")?,
        "product": product(&row.text("productType")?),
        "quantity": whole(quantity),
        "disclosed_quantity": whole(row.num_or_zero("disclosedQuantity")?),
        "price": row.num_or_zero("price")?,
        "trigger_price": row.num_or_zero("triggerPrice")?,
        "average_price": row.num_or_zero("averageTradedPrice")?,
        "filled_quantity": whole(filled),
        "pending_quantity": if open { whole(remaining) } else { 0 },
        "cancelled_quantity": if ended { whole(remaining) } else { 0 },
        "leg": row.optional("legName"),
        "tags": tag.iter().collect::<Vec<_>>(),
        "tag": tag,
        "reference": reference,
    }))
}

pub(super) fn orders(data: &Value, names: Names) -> Shaped<Value> {
    data.rows().map(|row| order(row, names)).collect()
}

pub(super) fn trades(data: &Value, names: Names) -> Shaped<Value> {
    data.rows()
        .map(|row| {
            let (exchange, tradingsymbol, token) = instrument(row, names)?;
            let time = row
                .optional("exchangeTime")
                .or_else(|| row.optional("createTime"));
            Ok(json!({
                "trade_id": row.text("exchangeTradeId")?,
                "order_id": row.text("orderId")?,
                "exchange_order_id": row.text("exchangeOrderId")?,
                "exchange": exchange,
                "tradingsymbol": tradingsymbol,
                "instrument_token": token,
                "transaction_type": row.text("transactionType")?,
                "product": product(&row.text("productType")?),
                "quantity": whole(row.num("tradedQuantity")?),
                "average_price": row.num("tradedPrice")?,
                "fill_timestamp": time,
                "exchange_timestamp": time,
            }))
        })
        .collect()
}

/// Dhan's forever orders as GTT triggers. A one-cancels-other order is two
/// rows with one ID, each naming its own leg.
pub(super) fn forever(data: &Value, names: Names) -> Shaped<Value> {
    let mut triggers: Vec<Value> = Vec::new();
    for row in data.rows() {
        let (exchange, tradingsymbol, token) = instrument(row, names)?;
        let id = row.text("orderId")?;
        let trigger = row.num("triggerPrice")?;
        let leg = json!({
            "exchange": exchange,
            "tradingsymbol": tradingsymbol,
            "product": product(&row.text("productType")?),
            // Here Dhan's `orderType` is `SINGLE` or `OCO`.
            "order_type": if row.num("price")? == 0.0 { "MARKET" } else { "LIMIT" },
            "transaction_type": row.text("transactionType")?,
            "quantity": whole(row.num("quantity")?),
            "price": row.num("price")?,
            "leg": row.optional("legName"),
        });
        if let Some(pair) = triggers.iter_mut().find(|other| other["id"] == *id) {
            let values = pair["condition"]["trigger_values"].as_array_mut();
            let lower = values.is_some_and(|values| {
                let lower = values
                    .first()
                    .and_then(Value::as_f64)
                    .is_some_and(|first| trigger < first);
                values.insert(if lower { 0 } else { values.len() }, json!(trigger));
                lower
            });
            if let Some(orders) = pair["orders"].as_array_mut() {
                orders.insert(if lower { 0 } else { orders.len() }, leg);
            }
            continue;
        }
        triggers.push(json!({
            "id": id,
            "user_id": row.optional("dhanClientId").unwrap_or_default(),
            "type": if row.text("orderType")? == "OCO" { "two-leg" } else { "single" },
            "created_at": row.optional("createTime"),
            "updated_at": row.optional("updateTime"),
            "status": match row.text("orderStatus")?.as_str() {
                "PENDING" | "CONFIRM" => "active".to_owned(),
                "TRADED" => "triggered".to_owned(),
                other => other.to_lowercase(),
            },
            "condition": {
                "exchange": exchange,
                "tradingsymbol": tradingsymbol,
                "instrument_token": token,
                "last_price": 0.0,
                "trigger_values": [trigger],
            },
            "orders": [leg],
        }));
    }
    for trigger in &mut triggers {
        let id = trigger["id"].as_str().and_then(|id| id.parse::<i64>().ok());
        trigger["id"] = json!(id.ok_or_else(|| super::invalid("orderId", &trigger["id"]))?);
    }
    Ok(Value::Array(triggers))
}

/// Dhan sends quantities as whole numbers, sometimes written as decimals.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a float to integer cast saturates, and quantities are whole"
)]
pub(super) fn whole(number: f64) -> i64 {
    number.round() as i64
}

/// Drops the noise that dividing and subtracting leave after the fourth decimal.
pub(super) fn round(number: f64) -> f64 {
    (number * 10_000.0).round() / 10_000.0
}
