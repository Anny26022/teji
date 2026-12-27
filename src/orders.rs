//! What an order may hold. The CLI and the TUI both build `OrderParams`
//! and check them here, so each rule is written once.

use teji_client::{Exchange, OrderParams, OrderType, TransactionType, Variety};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderField {
    OrderType,
    Price,
    Trigger,
    Disclosed,
}

/// A rule an order breaks. Each interface names the field in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderIssue {
    pub field: OrderField,
    rule: String,
}

impl OrderIssue {
    fn new(field: OrderField, rule: impl Into<String>) -> Self {
        Self {
            field,
            rule: rule.into(),
        }
    }

    #[must_use]
    pub fn message(&self, field_name: &str) -> String {
        self.rule.replace("{field}", field_name)
    }
}

/// The order a modify changes, when it is known.
#[derive(Debug, Clone, Copy)]
pub struct Existing {
    pub exchange: Exchange,
    pub order_type: OrderType,
    pub transaction_type: TransactionType,
}

#[must_use]
pub fn needs_price(order_type: OrderType) -> bool {
    matches!(order_type, OrderType::Limit | OrderType::Sl)
}

#[must_use]
pub fn is_stop(order_type: OrderType) -> bool {
    matches!(order_type, OrderType::Sl | OrderType::SlM)
}

#[must_use]
pub fn is_market(order_type: OrderType) -> bool {
    matches!(order_type, OrderType::Market | OrderType::SlM)
}

/// Whether an order can still execute. An order being modified or cancelled is
/// live until the exchange confirms, so every request state counts.
#[must_use]
pub fn is_open_status(status: &str) -> bool {
    let status = status.to_ascii_uppercase();
    status == "OPEN" || status.ends_with("PENDING") || status.ends_with("RECEIVED")
}

fn positive(value: Option<f64>) -> bool {
    value.is_some_and(|value| value > 0.0)
}

/// The side, and how the trigger sits past the price, when it does. A BUY stop
/// fills at its price or lower once the trigger trades, so the trigger cannot
/// be higher than the price; a SELL stop is the mirror image. Kite refuses
/// either.
fn trigger_past_price(
    side: Option<TransactionType>,
    params: &OrderParams,
) -> Option<(&'static str, &'static str)> {
    let (price, trigger) = params.price.zip(params.trigger_price)?;
    match side? {
        TransactionType::Buy => (trigger > price).then_some(("BUY", "higher")),
        TransactionType::Sell => (trigger < price).then_some(("SELL", "lower")),
        _ => None,
    }
}

fn check_stop_limit(side: Option<TransactionType>, params: &OrderParams) -> Result<(), OrderIssue> {
    trigger_past_price(side, params).map_or(Ok(()), |(side, way)| {
        Err(OrderIssue::new(
            OrderField::Trigger,
            format!("{{field}} cannot be {way} than the price of a {side} SL order"),
        ))
    })
}

/// Kite offers no disclosed quantity on equity derivatives, and the market can
/// be shown at most the whole order. A change that leaves the quantity out is
/// not checked against it, as the open order's quantity is unknown.
fn check_disclosed(exchange: Option<Exchange>, params: &OrderParams) -> Result<(), OrderIssue> {
    let Some(disclosed) = params.disclosed_quantity.filter(|quantity| *quantity > 0) else {
        return Ok(());
    };
    let rule = if matches!(exchange, Some(Exchange::Nfo | Exchange::Bfo)) {
        "{field} is not supported on NFO or BFO"
    } else if params.quantity.is_some_and(|quantity| disclosed > quantity) {
        "{field} cannot be more than the order quantity"
    } else {
        return Ok(());
    };
    Err(OrderIssue::new(OrderField::Disclosed, rule))
}

/// Dhan says to show more than 30% of an order. An open order is not checked, so
/// that one placed elsewhere can still be changed.
fn check_least_disclosed(params: &OrderParams) -> Result<(), OrderIssue> {
    match (params.quantity, params.disclosed_quantity) {
        (Some(quantity), Some(disclosed))
            if disclosed > 0 && i128::from(disclosed) * 10 <= i128::from(quantity) * 3 =>
        {
            Err(OrderIssue::new(
                OrderField::Disclosed,
                "{field} must be more than 30% of the order quantity",
            ))
        }
        _ => Ok(()),
    }
}

/// # Errors
/// Returns the first rule a new order breaks.
pub fn check_place(variety: Variety, params: &OrderParams) -> Result<(), OrderIssue> {
    check_disclosed(params.exchange, params)?;
    check_least_disclosed(params)?;
    let Some(order_type) = params.order_type else {
        return Ok(());
    };
    let cover = variety == Variety::Co;
    if cover && !matches!(order_type, OrderType::Market | OrderType::Limit) {
        return Err(OrderIssue::new(
            OrderField::OrderType,
            "cover orders support MARKET or LIMIT entry orders",
        ));
    }
    if needs_price(order_type) && !positive(params.price) {
        return Err(OrderIssue::new(
            OrderField::Price,
            "{field} must be greater than 0 for LIMIT and SL orders",
        ));
    }
    if (cover || is_stop(order_type)) && !positive(params.trigger_price) {
        return Err(OrderIssue::new(
            OrderField::Trigger,
            if cover {
                "{field} must be greater than 0 for cover orders"
            } else {
                "{field} must be greater than 0 for SL and SL-M orders"
            },
        ));
    }
    if cover
        && order_type == OrderType::Limit
        && let Some((_, way)) = trigger_past_price(params.transaction_type, params)
    {
        return Err(OrderIssue::new(
            OrderField::Trigger,
            format!("cover-order trigger cannot be {way} than price"),
        ));
    }
    if order_type == OrderType::Sl {
        check_stop_limit(params.transaction_type, params)?;
    }
    Ok(())
}

/// Without `existing`, checks only what the changed fields say on their own.
///
/// # Errors
/// Returns the first rule a change to an open order breaks.
pub fn check_modify(params: &OrderParams, existing: Option<Existing>) -> Result<(), OrderIssue> {
    check_disclosed(existing.map(|order| order.exchange), params)?;
    let order_type = params.order_type;
    let broken = |value: Option<f64>, needed: fn(OrderType) -> bool| {
        let required = existing.is_some() && order_type.is_some_and(needed);
        let sent = value.is_some() && order_type.is_none_or(needed);
        (required || sent) && !positive(value)
    };
    if broken(params.price, needs_price) {
        return Err(OrderIssue::new(
            OrderField::Price,
            "{field} must be greater than 0",
        ));
    }
    if broken(params.trigger_price, is_stop) {
        return Err(OrderIssue::new(
            OrderField::Trigger,
            "{field} must be greater than 0",
        ));
    }
    // A modify sends both prices of an SL order it changes, and the side of
    // the open order cannot change, so the pair can be checked when it is known.
    if let Some(order) = existing
        && order_type.unwrap_or(order.order_type) == OrderType::Sl
    {
        check_stop_limit(Some(order.transaction_type), params)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_order_discloses_more_than_thirty_percent() {
        for (quantity, disclosed, allowed) in [
            (100, 0, true),
            (100, 30, false),
            (100, 31, true),
            (7, 2, false),
            (7, 3, true),
            (1, 1, true),
        ] {
            let params = OrderParams::new()
                .exchange(Exchange::Nse)
                .quantity(quantity)
                .disclosed_quantity(disclosed);
            assert_eq!(
                check_place(Variety::Regular, &params).is_ok(),
                allowed,
                "{disclosed} of {quantity}"
            );
        }
    }

    #[test]
    fn a_change_to_an_open_derivative_order_cannot_disclose_a_quantity() {
        let params = OrderParams::new().disclosed_quantity(25);
        let check = |exchange| {
            let existing = Existing {
                exchange,
                order_type: OrderType::Limit,
                transaction_type: TransactionType::Buy,
            };
            check_modify(&params, Some(existing))
                .err()
                .map(|issue| issue.field)
        };
        assert_eq!(check(Exchange::Nfo), Some(OrderField::Disclosed));
        assert_eq!(check(Exchange::Nse), None);
    }

    #[test]
    fn a_cover_order_trigger_must_sit_on_the_loss_side_of_its_price() {
        for (side, trigger, wrong) in [
            (TransactionType::Buy, 99.0, None),
            (TransactionType::Buy, 100.0, None),
            (TransactionType::Buy, 101.0, Some("higher")),
            (TransactionType::Sell, 101.0, None),
            (TransactionType::Sell, 100.0, None),
            (TransactionType::Sell, 99.0, Some("lower")),
        ] {
            let params = OrderParams::new()
                .transaction_type(side)
                .order_type(OrderType::Limit)
                .price(100.0)
                .trigger_price(trigger);
            assert_eq!(
                check_place(Variety::Co, &params)
                    .err()
                    .map(|issue| issue.message("")),
                wrong.map(|word| format!("cover-order trigger cannot be {word} than price"))
            );
        }
    }

    #[test]
    fn a_modify_of_a_known_order_needs_what_its_new_type_needs() {
        let existing = Some(Existing {
            exchange: Exchange::Nfo,
            order_type: OrderType::Limit,
            transaction_type: TransactionType::Buy,
        });
        let check = |params: &OrderParams, existing| {
            check_modify(params, existing)
                .err()
                .map(|issue| issue.field)
        };
        let limit = OrderParams::new().order_type(OrderType::Limit);
        assert_eq!(check(&limit, existing), Some(OrderField::Price));
        assert_eq!(check(&limit, None), None, "the open order may have a price");
        let stop = OrderParams::new().order_type(OrderType::SlM);
        assert_eq!(check(&stop, existing), Some(OrderField::Trigger));
        let market = OrderParams::new().order_type(OrderType::Market);
        assert_eq!(check(&market, existing), None);
    }

    #[test]
    fn an_sl_trigger_cannot_pass_its_price() {
        for (side, trigger, wrong) in [
            (TransactionType::Buy, 99.0, None),
            (TransactionType::Buy, 100.0, None),
            (
                TransactionType::Buy,
                100.05,
                Some("higher than the price of a BUY"),
            ),
            (TransactionType::Sell, 101.0, None),
            (TransactionType::Sell, 100.0, None),
            (
                TransactionType::Sell,
                99.95,
                Some("lower than the price of a SELL"),
            ),
        ] {
            let params = OrderParams::new()
                .exchange(Exchange::Nse)
                .transaction_type(side)
                .order_type(OrderType::Sl)
                .price(100.0)
                .trigger_price(trigger);
            let issue = check_place(Variety::Regular, &params).err();
            assert_eq!(
                issue.as_ref().map(|issue| issue.field),
                wrong.map(|_| OrderField::Trigger),
                "{side:?} trigger {trigger}"
            );
            assert_eq!(
                issue.map(|issue| issue.message("trigger price")),
                wrong.map(|words| format!("trigger price cannot be {words} SL order")),
                "{side:?} trigger {trigger}"
            );
        }
    }

    #[test]
    fn a_stop_market_order_has_no_price_to_pass() {
        let params = OrderParams::new()
            .exchange(Exchange::Nse)
            .transaction_type(TransactionType::Buy)
            .order_type(OrderType::SlM)
            .trigger_price(1510.0)
            .market_protection(-1.0);
        assert_eq!(check_place(Variety::Regular, &params), Ok(()));
    }

    #[test]
    fn a_modified_sl_order_keeps_its_trigger_on_the_side_of_the_open_order() {
        let open = |order_type, transaction_type| {
            Some(Existing {
                exchange: Exchange::Nse,
                order_type,
                transaction_type,
            })
        };
        let check = |params: &OrderParams, existing| {
            check_modify(params, existing)
                .err()
                .map(|issue| issue.message("trigger price"))
        };
        let into_sl = OrderParams::new()
            .order_type(OrderType::Sl)
            .price(100.0)
            .trigger_price(101.0);
        assert_eq!(
            check(&into_sl, open(OrderType::Limit, TransactionType::Buy)),
            Some("trigger price cannot be higher than the price of a BUY SL order".into())
        );
        assert_eq!(
            check(&into_sl, open(OrderType::Limit, TransactionType::Sell)),
            None
        );
        let reprice = OrderParams::new().price(100.0).trigger_price(99.0);
        assert_eq!(
            check(&reprice, open(OrderType::Sl, TransactionType::Sell)),
            Some("trigger price cannot be lower than the price of a SELL SL order".into())
        );
        assert_eq!(
            check(&reprice, None),
            None,
            "the side of an unknown order is unknown"
        );
    }
}
