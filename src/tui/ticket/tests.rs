use super::{
    ConversionField, ModifyTarget, PendingAction, PositionConversionState, SeenOrder, TicketField,
    TicketKind, TicketState, build_confirm, build_position_conversion_confirm, conversion_target,
    edit_numeric, edit_signed_numeric, gtt_default_trigger_percent, gtt_seed_trigger,
    gtt_wire_form, position_conversion_choices, step_price, step_qty, step_signed_number,
    wire_form,
};
use crate::tui::app::Side;
use crate::tui::data::Position;
use crate::tui::form::{ControlIntent, FormViewport};
use crossterm::event::KeyCode;
use proptest::prelude::*;
use teji_client::{OrderType, Variety};

fn ticket() -> TicketState {
    TicketState {
        side: Side::Buy,
        exchange: "NSE".to_string(),
        tradingsymbol: "INFY".to_string(),
        instrument_token: 408_065,
        modify: None,
        kind: TicketKind::Regular,
        qty: "10".to_string(),
        price: "1523.40".to_string(),
        trigger: String::new(),
        trailing_points: String::new(),
        price2: String::new(),
        order_type: OrderType::Limit,
        product: 0,  // CNC
        validity: 0, // DAY
        focus: TicketField::Quantity,
        issue: None,
        viewport: FormViewport::default(),
        tick_size: 0.05,
        lot_size: 1,
        freeze_quantity: None,
        max_order_quantity: None,
        autoslice: false,
        variety: 0,
        fno_quantity_key: None,
        closing: None,
        seen_gtt: None,
        kept_stop: None,
    }
}

fn conversion_position() -> Position {
    {
        let mut row = crate::tui::data::test_models::position();
        row.tradingsymbol = "INFY".to_string();
        row.exchange = "NSE".to_string();
        row.instrument_token = 408_065;
        row.product = "CNC".to_string();
        row.overnight_quantity = -30;
        row.day_buy_quantity = 10;
        row.day_sell_quantity = 40;
        row.quantity = -60;
        row.average_price = 1500.0;
        row.last_price = 1523.4;
        row.close_price = 1510.0;
        row.pnl = 0.0;
        row.realised = 0.0;
        row.multiplier = 1.0;
        row
    }
}

#[test]
fn conversion_uses_the_selected_bucket_sign_and_web_payload() {
    let position = conversion_position();
    let choices = position_conversion_choices(&position);
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].signed_quantity, -30);
    assert_eq!(choices[1].signed_quantity, -30);

    let mut state = PositionConversionState::new(&position, 1).expect("convertible");
    state.selected = 1;
    state.qty = "20".to_string();
    let confirm = build_position_conversion_confirm(&state).expect("valid conversion");
    let PendingAction::ConvertPosition { form } = confirm.action else {
        panic!("expected conversion action");
    };
    assert_eq!(
        form,
        vec![
            ("exchange".to_string(), "NSE".to_string()),
            ("tradingsymbol".to_string(), "INFY".to_string()),
            ("transaction_type".to_string(), "SELL".to_string()),
            ("position_type".to_string(), "overnight".to_string()),
            ("quantity".to_string(), "20".to_string()),
            ("old_product".to_string(), "CNC".to_string()),
            ("new_product".to_string(), "MIS".to_string()),
        ]
    );
}

#[test]
fn conversion_target_matches_cash_and_derivative_products() {
    assert_eq!(conversion_target("CNC", "NSE"), "MIS");
    assert_eq!(conversion_target("MIS", "BSE"), "CNC");
    assert_eq!(conversion_target("MIS", "NFO"), "NRML");
}

#[test]
fn builds_limit_order_form() {
    let confirm = build_confirm(&ticket(), None, 0).unwrap();
    let form = wire_form(&confirm.action);
    let get = |key: &str| form.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    assert_eq!(get("exchange"), Some("NSE"));
    assert_eq!(get("transaction_type"), Some("BUY"));
    assert_eq!(get("order_type"), Some("LIMIT"));
    assert_eq!(get("quantity"), Some("10"));
    assert_eq!(get("price"), Some("1523.4"));
    assert_eq!(get("trigger_price"), None);
}

#[test]
fn a_plain_ticket_is_a_regular_order() {
    let confirm = build_confirm(&ticket(), None, 0).unwrap();
    assert!(matches!(
        confirm.action,
        PendingAction::Place {
            variety: Variety::Regular,
            ..
        }
    ));
}

#[test]
fn a_review_shows_every_value_the_request_sends_and_nothing_else() {
    const ROWS: [(&str, &str); 10] = [
        ("exchange", "Symbol"),
        ("tradingsymbol", "Symbol"),
        ("transaction_type", "Side"),
        ("quantity", "Qty"),
        ("order_type", "Type"),
        ("price", "Type"),
        ("trigger_price", "Type"),
        ("product", "Product"),
        ("validity", "Validity"),
        ("autoslice", "Autoslice"),
    ];
    let mut states = Vec::new();
    for order_type in crate::tui::app::ORDER_TYPES {
        for side in [Side::Buy, Side::Sell] {
            for (validity, autoslice) in [(0, true), (1, false)] {
                let mut state = ticket();
                state.side = side;
                state.order_type = order_type;
                state.trigger = "1523.40".into();
                state.validity = validity;
                state.autoslice = autoslice;
                states.push(state);
            }
            for from in crate::tui::app::ORDER_TYPES {
                let mut state = ticket();
                state.side = side;
                state.order_type = order_type;
                state.trigger = "1523.40".into();
                state.modify = Some(ModifyTarget {
                    parent_order_id: None,
                    order_id: "1".into(),
                    variety: "regular".into(),
                    seen: SeenOrder::default(),
                    order_type: from,
                    product: "MTF".into(),
                    validity: "IOC".into(),
                });
                states.push(state);
            }
        }
    }

    for state in states {
        let review = build_confirm(&state, None, 0).unwrap();
        let form = wire_form(&review.action);
        let shown = |row: &str| {
            let line = review.lines.iter().find(|(key, _)| key == row);
            line.map(|(_, value)| value.as_str())
        };
        for (key, value) in &form {
            let row = ROWS
                .iter()
                .find(|(field, _)| field == key)
                .unwrap_or_else(|| panic!("the review has no row for {key}"))
                .1;
            let expected = match key.as_str() {
                "autoslice" => "on",
                _ => value,
            };
            let text = shown(row).unwrap_or_else(|| panic!("{key} is sent but not shown"));
            assert!(text.contains(expected), "{key}={value} shown as {text:?}");
        }
        for row in ["Qty", "Product", "Validity", "Autoslice"] {
            let sent = ROWS
                .iter()
                .any(|(field, name)| *name == row && form.iter().any(|(key, _)| key == field));
            if let Some(text) = shown(row) {
                assert_ne!(sent, text.ends_with("(unchanged)"), "{row} {text:?}");
            }
        }
    }
}

#[test]
fn a_quantity_too_large_to_send_is_refused() {
    let mut state = ticket();
    state.qty = u64::MAX.to_string();
    assert_eq!(
        build_confirm(&state, None, 0).unwrap_err().message,
        "quantity must be a positive integer"
    );
}

#[test]
fn existing_amo_order_keeps_amo_modify_endpoint() {
    let mut state = ticket();
    state.modify = Some(ModifyTarget {
        parent_order_id: None,
        order_id: "AMO-1".to_string(),
        variety: "amo".to_string(),
        seen: SeenOrder::default(),
        order_type: OrderType::Limit,
        product: "CNC".to_string(),
        validity: "DAY".to_string(),
    });
    let confirm = build_confirm(&state, None, 0).expect("AMO modify remains valid");
    let PendingAction::Modify {
        variety, order_id, ..
    } = confirm.action
    else {
        panic!("expected AMO modify action");
    };
    assert_eq!(variety, Variety::Amo);
    assert_eq!(order_id, "AMO-1");
}

#[test]
fn modify_form_omits_validity_and_field_is_locked() {
    let mut state = ticket();
    state.modify = Some(ModifyTarget {
        parent_order_id: None,
        order_id: "241010000123456".to_string(),
        variety: "regular".to_string(),
        seen: SeenOrder::default(),
        order_type: OrderType::Limit,
        product: "CNC".to_string(),
        validity: "DAY".to_string(),
    });
    state.validity = 1; // IOC
    assert_eq!(
        state.visible_fields(),
        [
            TicketField::Quantity,
            TicketField::OrderType,
            TicketField::Price
        ]
    );
    let confirm = build_confirm(&state, None, 0).unwrap();
    let form = wire_form(&confirm.action);
    assert!(
        !form.iter().any(|(k, _)| k == "validity"),
        "modify form must not send validity"
    );
    assert!(
        !form.iter().any(|(k, _)| k == "product"),
        "modify form must not send product"
    );
}

#[test]
fn modify_locks_product_and_keeps_original() {
    let mut state = ticket();
    state.exchange = "NFO".to_string();
    state.modify = Some(ModifyTarget {
        parent_order_id: None,
        order_id: "241010000123456".to_string(),
        variety: "regular".to_string(),
        seen: SeenOrder::default(),
        order_type: OrderType::Limit,
        product: "NRML".to_string(),
        validity: "DAY".to_string(),
    });
    let confirm = build_confirm(&state, None, 0).unwrap();
    assert!(
        confirm
            .lines
            .iter()
            .any(|(k, v)| k == "Product" && v == "NRML (unchanged)"),
        "modify review must show the original product"
    );
    let form = wire_form(&confirm.action);
    assert!(!form.iter().any(|(k, _)| k == "product"));
}

#[test]
fn rejects_limit_without_price() {
    let mut state = ticket();
    state.price = String::new();
    assert!(build_confirm(&state, None, 0).is_err());
}

#[test]
fn market_order_omits_price() {
    let mut state = ticket();
    state.order_type = OrderType::Market;
    state.price = "999".to_string();
    let confirm = build_confirm(&state, None, 0).unwrap();
    let form = wire_form(&confirm.action);
    assert!(!form.iter().any(|(k, _)| k == "price"));
}

#[test]
fn market_and_sl_m_focus_skip_disabled_price_fields() {
    let mut market = ticket();
    market.order_type = OrderType::Market;
    market.focus = TicketField::OrderType;
    market.move_focus(1);
    assert_eq!(
        market.focus,
        TicketField::Product,
        "MARKET skips price and trigger"
    );

    let mut sl_m = ticket();
    sl_m.order_type = OrderType::SlM;
    sl_m.focus = TicketField::OrderType;
    sl_m.move_focus(1);
    assert_eq!(
        sl_m.focus,
        TicketField::Trigger,
        "SL-M skips price but keeps trigger"
    );
}

#[test]
fn rejects_qty_not_multiple_of_lot() {
    let mut state = ticket();
    state.lot_size = 400;
    state.qty = "500".to_string();
    let err = build_confirm(&state, None, 0).unwrap_err().message;
    assert_eq!(err, "quantity must be a multiple of lot size 400");
    state.qty = "800".to_string();
    assert!(build_confirm(&state, None, 0).is_ok());
}

#[test]
fn rejects_price_off_tick() {
    let mut state = ticket();
    state.price = "1523.43".to_string(); // not a 0.05 multiple
    let err = build_confirm(&state, None, 0).unwrap_err().message;
    assert_eq!(err, "price must be a multiple of tick size 0.05");
}

#[test]
fn seeds_qty_one_lot_when_unspecified() {
    assert_eq!(super::seed_qty(0, 1), "1");
    assert_eq!(super::seed_qty(0, 75), "75");
    assert_eq!(super::seed_qty(-5, 50), "50");
    assert_eq!(super::seed_qty(0, 0), "1");
    assert_eq!(super::seed_qty(150, 75), "150");
}

#[test]
fn rejects_exchange_invalid_product() {
    let mut state = ticket();
    state.product = 2; // NRML
    let err = build_confirm(&state, None, 0).unwrap_err().message;
    assert!(err.contains("NRML"), "unexpected error: {err}");
    state.product = 0;
    assert!(build_confirm(&state, None, 0).is_ok());
    let mut gtt = gtt_ticket();
    gtt.exchange = "NFO".to_string();
    gtt.product = 3; // MTF
    assert!(build_confirm(&gtt, Some(1523.40), 0).is_err());
}

#[test]
fn steps_qty_by_lot() {
    assert_eq!(step_qty("", 400, 1), "400"); // empty seeds one lot
    assert_eq!(step_qty("", 400, -1), "400"); // never below one lot
    assert_eq!(step_qty("400", 400, 1), "800");
    assert_eq!(step_qty("800", 400, -1), "400");
    assert_eq!(step_qty("400", 400, -1), "400"); // clamps at one lot
    assert_eq!(step_qty("10", 1, 1), "11");
}

#[test]
fn steps_price_by_tick() {
    assert_eq!(step_price("1523.40", 0.05, 1, 0.0), "1523.45");
    assert_eq!(step_price("1523.40", 0.05, -1, 0.0), "1523.35");
    assert_eq!(step_price("1523.43", 0.05, 1, 0.0), "1523.50");
    assert_eq!(step_price("", 0.05, 1, 1071.72), "1071.70");
    assert_eq!(step_price("", 0.05, 1, 0.0), "0.05");
    assert_eq!(step_price("95.0000", 0.0025, 1, 0.0), "95.0025");
    assert_eq!(step_price("95.0000", 0.0025, -1, 0.0), "94.9975");
}

#[test]
fn signed_alert_steps_cross_zero_without_clamping() {
    assert_eq!(step_signed_number("-50", 0.05, 1, 0.0), "-49.95");
    assert_eq!(step_signed_number("-50", 0.05, -1, 0.0), "-50.05");
    assert_eq!(step_signed_number("-0.05", 0.05, 1, 0.0), "0.00");
}

fn gtt_ticket() -> TicketState {
    let mut state = ticket();
    state.kind = TicketKind::Gtt { modify: None };
    state.trigger = "1500.00".to_string();
    state
}

#[test]
fn gtt_builds_wire_format_form() {
    let confirm = build_confirm(&gtt_ticket(), Some(1523.40), 0).unwrap();
    assert!(matches!(confirm.action, PendingAction::PlaceGtt { .. }));
    let (kind, condition, orders) = gtt_wire_form(&confirm.action);
    assert_eq!(kind, "single");
    assert_eq!(condition["exchange"], "NSE");
    assert_eq!(condition["tradingsymbol"], "INFY");
    assert_eq!(condition["trigger_values"][0], 1500.0);
    assert_eq!(condition["last_price"], 1523.40);

    assert_eq!(orders[0]["transaction_type"], "BUY");
    assert_eq!(orders[0]["quantity"], 10);
    assert_eq!(orders[0]["order_type"], "LIMIT");
    assert_eq!(orders[0]["price"], 1523.40);
    assert!(confirm.preview_request.is_none());
}

#[test]
fn gtt_rejects_intraday_product_and_emits_delivery() {
    let mut state = gtt_ticket();
    state.product = 1; // MIS
    let err = build_confirm(&state, Some(1523.40), 0).unwrap_err().message;
    assert!(err.contains("MIS"), "unexpected error: {err}");
    state.product = 0; // CNC
    let confirm = build_confirm(&state, Some(1523.40), 0).unwrap();
    assert!(matches!(confirm.action, PendingAction::PlaceGtt { .. }));
    let (_, _, orders) = gtt_wire_form(&confirm.action);
    assert_eq!(orders[0]["product"], "CNC");
}

#[test]
fn gtt_requires_trigger() {
    let mut state = gtt_ticket();
    state.trigger = String::new();
    assert!(build_confirm(&state, None, 0).is_err());
}

#[test]
fn gtt_modify_targets_trigger_id() {
    let mut state = gtt_ticket();
    state.kind = TicketKind::Gtt {
        modify: Some(123_456_789),
    };
    let confirm = build_confirm(&state, Some(1523.40), 0).unwrap();
    match confirm.action {
        super::PendingAction::ModifyGtt { trigger_id, .. } => {
            assert_eq!(trigger_id, 123_456_789);
        }
        _ => panic!("expected modify-GTT action"),
    }
}

#[test]
fn build_confirm_stamps_preview_seq_only_for_place() {
    let confirm = build_confirm(&ticket(), None, 42).unwrap();
    assert!(matches!(confirm.action, PendingAction::Place { .. }));
    assert_eq!(confirm.preview_seq, Some(42));
    assert!(confirm.preview_request.is_some());

    let mut modify = ticket();
    modify.modify = Some(super::ModifyTarget {
        parent_order_id: None,
        order_id: "X1".to_string(),
        variety: "regular".to_string(),
        seen: SeenOrder::default(),
        order_type: OrderType::Limit,
        product: "CNC".to_string(),
        validity: "DAY".to_string(),
    });
    let confirm = build_confirm(&modify, None, 42).unwrap();
    assert!(matches!(confirm.action, PendingAction::Modify { .. }));
    assert_eq!(confirm.preview_seq, None);

    let confirm = build_confirm(&gtt_ticket(), Some(1523.40), 42).unwrap();
    assert!(matches!(confirm.action, PendingAction::PlaceGtt { .. }));
    assert_eq!(confirm.preview_seq, None);
}

#[test]
fn a_gtt_needs_no_live_price() {
    for ltp in [None, Some(0.0), Some(f64::NAN), Some(f64::INFINITY)] {
        let review = build_confirm(&gtt_ticket(), ltp, 0).unwrap();
        assert!(!review.lines.iter().any(|(label, _)| label == "LTP"));
        assert_eq!(gtt_wire_form(&review.action).1["last_price"], 0.0);
    }
}

#[test]
fn a_gtt_trigger_at_the_last_price_is_refused_on_its_own_field() {
    let issue = build_confirm(&gtt_ticket(), Some(1500.0), 0).unwrap_err();
    assert_eq!(issue.field, Some(TicketField::Trigger));
    assert_eq!(issue.message, "trigger cannot equal the LTP (1500)");
}

#[test]
fn a_gtt_refresh_keeps_the_order_and_refuses_a_crossed_trigger() {
    let mut review = build_confirm(&gtt_ticket(), Some(1523.40), 0).unwrap();
    let (kind, mut condition, orders) = gtt_wire_form(&review.action);
    let PendingAction::PlaceGtt { params } = &mut review.action else {
        panic!("expected a new GTT");
    };
    for latest in [1499.0, 1500.0] {
        assert!(super::refresh_gtt_price(params, Some(latest)).is_err());
    }
    super::refresh_gtt_price(params, Some(1525.0)).unwrap();
    condition["last_price"] = serde_json::json!(1525.0);
    assert_eq!(gtt_wire_form(&review.action), (kind, condition, orders));
}

#[test]
fn an_existing_gtt_keeps_its_product() {
    let mut state = gtt_ticket();
    assert!(state.visible_fields().contains(&TicketField::Product));
    state.exchange = "NFO".into();
    assert!(
        !state.visible_fields().contains(&TicketField::Product),
        "NRML only"
    );
    state.exchange = "BSE".into();
    state.kind = TicketKind::Gtt { modify: Some(1) };
    assert!(!state.visible_fields().contains(&TicketField::Product));
}

#[test]
fn autoslice_param_only_when_enabled() {
    let mut state = ticket();
    let form = wire_form(&build_confirm(&state, None, 0).unwrap().action);
    assert!(!form.iter().any(|(k, _)| k == "autoslice"));
    state.autoslice = true;
    let form = wire_form(&build_confirm(&state, None, 0).unwrap().action);
    assert_eq!(
        form.iter()
            .find(|(k, _)| k == "autoslice")
            .map(|(_, v)| v.as_str()),
        Some("true")
    );
}

#[test]
fn ticket_prefs_normalize_sl_and_sl_m_to_limit_but_keep_market() {
    let mut state = ticket();
    state.order_type = OrderType::Sl; // SL
    state.trigger = "1520.00".to_string();
    let confirm = build_confirm(&state, None, 0).unwrap();
    let (_, prefs) = confirm.ticket_prefs.expect("place ticket must store prefs");
    assert_eq!(
        prefs.order_type,
        OrderType::Limit,
        "SL must normalize to LIMIT"
    );

    let mut state = ticket();
    state.order_type = OrderType::SlM; // SL-M
    state.trigger = "1520.00".to_string();
    let confirm = build_confirm(&state, None, 0).unwrap();
    let (_, prefs) = confirm.ticket_prefs.expect("place ticket must store prefs");
    assert_eq!(
        prefs.order_type,
        OrderType::Limit,
        "SL-M must normalize to LIMIT"
    );

    let mut state = ticket();
    state.order_type = OrderType::Market; // MARKET
    let confirm = build_confirm(&state, None, 0).unwrap();
    let (_, prefs) = confirm.ticket_prefs.expect("place ticket must store prefs");
    assert_eq!(
        prefs.order_type,
        OrderType::Market,
        "MARKET must be remembered as-is"
    );

    let state = ticket();
    let confirm = build_confirm(&state, None, 0).unwrap();
    let (_, prefs) = confirm.ticket_prefs.expect("place ticket must store prefs");
    assert_eq!(
        prefs.order_type,
        OrderType::Limit,
        "LIMIT must be remembered as-is"
    );
}

#[test]
fn gtt_trigger_seeds_the_way_kite_web_does() {
    assert_eq!(
        (gtt_default_trigger_percent("NFO-OPT")).to_bits(),
        10.0_f64.to_bits()
    );
    assert_eq!(
        (gtt_default_trigger_percent("MCX-OPT")).to_bits(),
        10.0_f64.to_bits()
    );
    assert_eq!(
        (gtt_default_trigger_percent("NFO-FUT")).to_bits(),
        2.0_f64.to_bits()
    );
    assert_eq!(
        (gtt_default_trigger_percent("NSE")).to_bits(),
        5.0_f64.to_bits()
    );
    assert_eq!(
        (gtt_default_trigger_percent("")).to_bits(),
        5.0_f64.to_bits()
    );

    assert_eq!(
        gtt_seed_trigger(39.95, 10.0, 0.05).as_deref(),
        Some("43.90")
    );
    assert_eq!(
        gtt_seed_trigger(1000.0, 5.0, 0.05).as_deref(),
        Some("1050.00")
    );
    assert_eq!(
        gtt_seed_trigger(1000.0, -5.0, 0.05).as_deref(),
        Some("950.00")
    );
    assert_eq!(gtt_seed_trigger(0.0, 10.0, 0.05), None);
    assert_eq!(gtt_seed_trigger(0.05, -95.0, 0.05), None);
}

#[test]
fn gtt_trigger_below_the_floor_quotes_kites_message() {
    let mut state = ticket();
    state.kind = TicketKind::Gtt { modify: None };
    state.exchange = "BFO".to_string();
    state.product = 2; // NRML
    state.price = "0.05".to_string();
    state.trigger = String::new();
    assert_eq!(
        build_confirm(&state, Some(0.05), 0).unwrap_err().message,
        "trigger price is required"
    );
    state.trigger = "0".to_string();
    assert_eq!(
        build_confirm(&state, Some(0.05), 0).unwrap_err().message,
        "Trigger cannot be created with trigger price less than 0.05"
    );
    state.trigger = "0.05".to_string();
    assert!(build_confirm(&state, Some(0.10), 0).is_ok());
}

#[test]
fn visible_fields_track_mode_and_variety() {
    use TicketField as F;
    let mut state = ticket();
    assert_eq!(
        state.visible_fields(),
        [
            F::Quantity,
            F::OrderType,
            F::Price,
            F::Product,
            F::Validity,
            F::Autoslice,
            F::Variety
        ]
    );
    state.modify = Some(ModifyTarget {
        parent_order_id: None,
        order_id: "X1".to_string(),
        variety: "regular".to_string(),
        seen: SeenOrder::default(),
        order_type: OrderType::Limit,
        product: "CNC".to_string(),
        validity: "DAY".to_string(),
    });
    assert_eq!(
        state.visible_fields(),
        [F::Quantity, F::OrderType, F::Price]
    );
}

#[test]
fn only_a_new_order_above_freeze_is_sliced() {
    let mut state = ticket();
    state.freeze_quantity = Some(100);
    state.autoslice = false;
    state.qty = "50".to_string();
    assert!(!state.effective_autoslice());

    state.autoslice = true;
    assert!(state.effective_autoslice());

    state.autoslice = false;
    state.qty = "150".to_string();
    assert!(state.effective_autoslice());

    state.variety = 5; // super
    assert!(!state.effective_autoslice());

    let gtt = gtt_ticket();
    assert!(!gtt.effective_autoslice());

    let mut modify = ticket();
    modify.modify = Some(ModifyTarget {
        parent_order_id: None,
        order_id: "X1".to_string(),
        variety: "regular".to_string(),
        seen: SeenOrder::default(),
        order_type: OrderType::Limit,
        product: "CNC".to_string(),
        validity: "DAY".to_string(),
    });
    assert!(!modify.effective_autoslice());
}

#[test]
fn sliced_orders_allow_total_quantity_above_exchange_limit() {
    let mut regular = ticket();
    regular.freeze_quantity = Some(100);
    regular.max_order_quantity = Some(100);
    regular.qty = "200".to_string();
    let form = wire_form(&build_confirm(&regular, None, 0).unwrap().action);
    assert_eq!(
        form.iter()
            .find(|(name, _)| name == "autoslice")
            .map(|(_, value)| value.as_str()),
        Some("true")
    );
}

#[test]
fn max_order_quantity_rejected_regular_and_gtt() {
    let mut state = ticket();
    state.max_order_quantity = Some(5);
    state.qty = "10".to_string();
    let err = build_confirm(&state, None, 0).unwrap_err().message;
    assert!(err.contains("exceeds max order quantity"), "got: {err}");

    state.qty = "5".to_string();
    assert!(build_confirm(&state, None, 0).is_ok());

    let mut gtt = gtt_ticket();
    gtt.max_order_quantity = Some(5);
    gtt.qty = "10".to_string();
    let err = build_confirm(&gtt, Some(100.0), 0).unwrap_err().message;
    assert!(err.contains("exceeds max order quantity"), "got: {err}");
}

#[test]
fn edit_numeric_rejects_second_dot() {
    let mut buffer = String::new();
    for ch in "12.3.4".chars() {
        edit_numeric(&mut buffer, KeyCode::Char(ch));
    }
    assert_eq!(buffer, "12.34");
    edit_numeric(&mut buffer, KeyCode::Backspace);
    assert_eq!(buffer, "12.3");
    edit_numeric(&mut buffer, KeyCode::Backspace); // "12."
    edit_numeric(&mut buffer, KeyCode::Backspace); // "12"
    edit_numeric(&mut buffer, KeyCode::Char('.'));
    assert_eq!(buffer, "12.");
}

#[test]
fn signed_numeric_accepts_only_a_leading_minus() {
    let mut buffer = String::new();
    for code in [
        KeyCode::Char('-'),
        KeyCode::Char('3'),
        KeyCode::Char('.'),
        KeyCode::Char('5'),
        KeyCode::Char('-'),
    ] {
        edit_signed_numeric(&mut buffer, code);
    }
    assert_eq!(buffer, "-3.5");
}

fn type_str(buffer: &mut String, s: &str) {
    for ch in s.chars() {
        super::edit_quantity(buffer, KeyCode::Char(ch));
    }
}

#[test]
fn edit_quantity_rejects_dot() {
    let mut buffer = String::new();
    type_str(&mut buffer, "12");
    super::edit_quantity(&mut buffer, KeyCode::Char('.'));
    assert_eq!(buffer, "12");
}

#[test]
fn edit_quantity_collapses_leading_zeros() {
    let mut buffer = String::new();
    type_str(&mut buffer, "007");
    assert_eq!(buffer, "7");
    let mut buffer = String::new();
    type_str(&mut buffer, "0");
    assert_eq!(buffer, "0");
}

#[test]
fn edit_quantity_backspace_deletes() {
    let mut buffer = String::new();
    type_str(&mut buffer, "123");
    super::edit_quantity(&mut buffer, KeyCode::Backspace);
    assert_eq!(buffer, "12");
}

#[test]
fn edit_quantity_caps_at_ten_digits_and_u32_max() {
    let mut buffer = String::new();
    type_str(&mut buffer, "99999999999999"); // far more than 10 digits typed
    assert!(
        buffer.chars().count() <= 10,
        "buffer grew past 10 digits: {buffer}"
    );
    assert!(
        buffer.parse::<u32>().is_ok(),
        "buffer must stay a valid u32: {buffer}"
    );

    let mut buffer = "4294967295".to_string();
    super::edit_quantity(&mut buffer, KeyCode::Char('1'));
    assert_eq!(buffer, "4294967295");
}

#[test]
fn step_qty_overflowed_buffer_is_clamped_not_reset() {
    let huge = "99999999999999"; // all digits, overflows u32::MAX
    assert_eq!(step_qty(huge, 10, 1), u32::MAX.to_string());
    assert_eq!(step_qty(huge, 10, -1), (u32::MAX - 10).to_string());
}

proptest! {
    #[test]
    fn edit_quantity_property_never_exceeds_bounds(keys in prop::collection::vec(prop::sample::select(vec!['0','1','2','3','4','5','6','7','8','9','.','\u{8}']), 0..40)) {
        let mut buffer = String::new();
        for ch in keys {
            let code = if ch == '\u{8}' { KeyCode::Backspace } else { KeyCode::Char(ch) };
            super::edit_quantity(&mut buffer, code);
            prop_assert!(buffer.chars().all(|c| c.is_ascii_digit()));
            prop_assert!(buffer.chars().count() <= 10);
            prop_assert!(buffer.is_empty() || buffer.parse::<u32>().is_ok());
        }
    }
}
#[test]
fn an_exact_mouse_choice_and_a_keyboard_walk_agree() {
    let mut walked = ticket();
    walked.order_type = OrderType::Market;
    for _ in 0..3 {
        walked.select(TicketField::OrderType, ControlIntent::Next);
    }
    let mut clicked = ticket();
    clicked.order_type = OrderType::Market;
    clicked.select(TicketField::OrderType, ControlIntent::Option(3));
    assert_eq!(walked.order_type, clicked.order_type);
    assert_eq!(walked.price, clicked.price);
    assert_eq!(walked.trigger, clicked.trigger);
    assert_eq!(
        build_confirm(&walked, None, 0).unwrap_err().message,
        build_confirm(&clicked, None, 0).unwrap_err().message
    );
}

#[test]
fn clicking_the_selected_option_changes_nothing() {
    let mut state = ticket();
    state.order_type = OrderType::Limit; // LIMIT
    state.price = "1523.40".to_string();
    state.select(TicketField::OrderType, ControlIntent::Option(1));
    assert_eq!(state.order_type, OrderType::Limit);
    assert_eq!(
        state.price, "1523.40",
        "re-selecting LIMIT must not clear its own price"
    );
    assert_eq!(state.focused(), TicketField::OrderType);
}

#[path = "regressions.rs"]
mod regressions;

#[test]
fn an_sl_ticket_refuses_a_trigger_past_its_price() {
    for (side, trigger, message) in [
        (
            Side::Buy,
            "1510.00",
            "trigger price cannot be higher than the price of a BUY SL order",
        ),
        (
            Side::Sell,
            "1490.00",
            "trigger price cannot be lower than the price of a SELL SL order",
        ),
    ] {
        let mut state = ticket();
        state.side = side;
        state.order_type = OrderType::Sl;
        state.price = "1500.00".into();
        state.trigger = trigger.into();
        let issue = build_confirm(&state, Some(1505.0), 0).unwrap_err();
        assert_eq!(issue.field, Some(TicketField::Trigger), "{side:?}");
        assert_eq!(issue.message, message, "{side:?}");

        state.trigger = "1500.00".into();
        assert!(
            build_confirm(&state, Some(1505.0), 0).is_ok(),
            "{side:?}: a trigger at the price is accepted"
        );
    }
}

#[test]
fn a_modify_into_sl_refuses_a_trigger_past_its_price() {
    let mut state = ticket();
    state.side = Side::Sell;
    state.modify = Some(ModifyTarget {
        parent_order_id: None,
        order_id: "1".into(),
        variety: "regular".into(),
        seen: SeenOrder::default(),
        order_type: OrderType::Limit,
        product: "CNC".into(),
        validity: "DAY".into(),
    });
    state.order_type = OrderType::Sl;
    state.price = "1500.00".into();
    state.trigger = "1490.00".into();
    let issue = build_confirm(&state, None, 0).unwrap_err();
    assert_eq!(issue.field, Some(TicketField::Trigger));
    assert_eq!(
        issue.message,
        "trigger price cannot be lower than the price of a SELL SL order"
    );
}

#[test]
fn a_pasted_number_goes_in_whole_or_not_at_all() {
    use super::{NumberEdit, edit_numeric, edit_quantity, pasted_number};
    let quantity: NumberEdit = edit_quantity;
    let price: NumberEdit = edit_numeric;
    let level: NumberEdit = edit_signed_numeric;
    for (edit, current, text, number) in [
        (quantity, "", "1,000", "1000"),
        (quantity, "", " 1,00,000\r\n", "100000"),
        (quantity, "", "007", "007"),
        (quantity, "0", "10", "10"),
        (price, "", "₹1,234.50", "1234.50"),
        (price, "", "Rs. 1,234.50", "1234.50"),
        (price, "", "Rs.50", "50"),
        (price, "", "Rs 0.50", "0.50"),
        (quantity, "", "+10", "10"),
        (price, "", ".5", ".5"),
        (price, "15", "20.5", "20.5"),
        (level, "", "-1,250.5", "-1250.5"),
    ] {
        assert_eq!(
            pasted_number(current, edit, text).as_deref(),
            Some(number),
            "{text:?}"
        );
    }
    for (edit, current, text) in [
        (quantity, "", "10.00"),
        (quantity, "", "10.5"),
        (quantity, "", "10 @ 1520.50"),
        (quantity, "", "10\t20"),
        (quantity, "", "10\n20"),
        (quantity, "", "-10"),
        (quantity, "", "99999999999"),
        (quantity, "999999999", "99"),
        (quantity, "", ""),
        (price, "", "100-105"),
        (price, "", "1e3"),
        (price, "", "1.234,50"),
        (price, "", "1,5"),
        (price, "", "1,23,45"),
        (price, "", "."),
        (price, "", "1.2.3"),
        (price, "", "-5"),
        (price, "10.5", "1.5"),
        (level, "5", "-3"),
    ] {
        assert_eq!(pasted_number(current, edit, text), None, "{text:?}");
    }
}

#[test]
fn a_look_at_super_orders_gives_the_stop_loss_back() {
    let stop_loss = || {
        let mut state = ticket();
        state.order_type = OrderType::Sl;
        state.price = "98".into();
        state.trigger = "99".into();
        state.select(TicketField::Variety, ControlIntent::Previous);
        assert!(state.variety_is_super());
        assert_eq!(state.order_type, OrderType::Limit);
        assert_eq!(
            state.trigger, "",
            "a super order asks for its own stop loss"
        );
        state
    };

    let mut state = stop_loss();
    state.trigger = "90".into();
    state.select(TicketField::Variety, ControlIntent::Next);
    assert_eq!(state.active_variety(), "regular");
    assert_eq!(state.order_type, OrderType::Sl);
    assert_eq!((state.price.as_str(), state.trigger.as_str()), ("98", "99"));

    let mut state = stop_loss();
    state.select(TicketField::OrderType, ControlIntent::Next);
    assert_eq!(state.order_type, OrderType::Market);
    state.select(TicketField::Variety, ControlIntent::Next);
    assert_eq!(state.order_type, OrderType::Market, "chosen since");
    assert_eq!(state.trigger, "");
}
