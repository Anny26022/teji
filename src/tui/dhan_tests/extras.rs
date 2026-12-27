//! Alerts, super orders, movers, Greeks, news and company details.

use super::*;
use httpmock::Method::{DELETE, GET};

/// 28 December 2026 at 10:00 in India, a Monday, and at 20:00.
const OPEN: u64 = 1_798_432_200;
const CLOSED: u64 = OPEN + 10 * 3_600;

fn contains(app: &App, texts: &[&str]) {
    let shown = screen(app);
    for text in texts {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
}

async fn ready(server: &MockServer) -> (App, mpsc::Receiver<AppEvent>) {
    ip_mock(server, true);
    let (mut app, mut rx) = trading_app(server);
    app.on_event(tick(INFY, 110.0, 100.0));
    app.check_order_ip();
    settle(&mut app, &mut rx, App::order_ip_known).await;
    (app, rx)
}

#[tokio::test]
async fn a_simple_alert_is_kept_here_and_rings_once() {
    let server = MockServer::start_async().await;
    let (mut app, mut rx) = trading_app(&server);
    app.on_event(tick(INFY, 110.0, 100.0));
    app.set_workspace(Preset::Trading);
    press(&mut app, 'a');
    contains(&app, &["while teji is open"]);
    let Some(super::super::app::Modal::Alert(form)) = app.modals.last_mut() else {
        panic!("no alert form");
    };
    form.level = "115".into();
    key(&mut app, KeyCode::Enter);
    settle(&mut app, &mut rx, |app| app.watched_alerts_for_test() == 1).await;
    // Dhan's own list failed, as nothing answers for it here.
    app.ring_alerts_for_test(&[INFY], OPEN);
    assert_eq!(app.watched_alerts_for_test(), 1, "110 is below 115");
    assert!(!app.has_writes_in_flight(), "its result was counted");
    app.on_event(tick(INFY, 115.5, 100.0));
    app.ring_alerts_for_test(&[INFY], CLOSED);
    // The wall clock may have rung it already, when these tests run in market hours.
    app.ring_alerts_for_test(&[INFY], OPEN);
    assert_eq!(app.watched_alerts_for_test(), 0);
    settle(&mut app, &mut rx, |app| said(app, "triggered")).await;
    let saved = std::fs::read_to_string(alerts_file(&server)).unwrap();
    std::fs::remove_file(alerts_file(&server)).unwrap();
    app.set_workspace(Preset::Orders);
    let shown = screen(&app);
    assert!(
        shown.contains("Alerts") && !shown.contains("Kite"),
        "{shown}"
    );
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["alerts"][0]["enabled"], false);
    assert_eq!(saved["alerts"][0]["fired"].as_array().unwrap().len(), 1);
    assert_eq!(saved["alerts"][0]["fired"][0]["value"], 115.5);
}

fn open_super(app: &mut App) {
    open_buy(app);
    let Some(super::super::app::Modal::Ticket(ticket)) = app.modals.last_mut() else {
        panic!("no order form");
    };
    ticket.variety = 5;
    assert!(ticket.variety_is_super());
}

#[tokio::test]
async fn an_after_market_order_can_wait_for_the_market_to_settle() {
    let server = MockServer::start_async().await;
    let (mut app, _rx) = ready(&server).await;
    open_super(&mut app);
    let Some(super::super::app::Modal::Ticket(ticket)) = app.modals.last_mut() else {
        panic!("no ticket");
    };
    ticket.variety = 3;
    assert_eq!(ticket.active_variety(), "amo");
    contains(
        &app,
        &["regular", "amo pre-open", "amo +30m", "amo +60m", "super"],
    );
    let Some(super::super::app::Modal::Ticket(ticket)) = app.modals.last_mut() else {
        panic!("no ticket");
    };
    ticket.order_type = teji_client::OrderType::Market;
    ticket.qty = "1".into();
    let review = crate::tui::ticket::build_confirm(ticket, Some(100.0), 1).unwrap();
    assert!(
        review
            .lines
            .iter()
            .any(|(_, value)| value == "AMO, 30 minutes after the open"),
        "{:?}",
        review.lines
    );
}

#[tokio::test]
async fn a_super_order_is_checked_reviewed_and_sent_once() {
    let server = MockServer::start_async().await;
    let place = server.mock(|when, then| {
        when.method(POST)
            .path("/v2/super/orders")
            .json_body_includes(
                json!({ "transactionType": "BUY", "securityId": "1594", "orderType": "LIMIT",
                        "price": 110.0, "targetPrice": 120.0, "stopLossPrice": 105.0,
                        "trailingJump": 1.0 })
                .to_string(),
            );
        then.json_body(json!({ "orderId": "552211", "orderStatus": "PENDING" }));
    });
    let (mut app, mut rx) = ready(&server).await;
    open_super(&mut app);
    contains(&app, &["super", "Target", "Stop loss", "Trail by"]);
    let set = |app: &mut App, stop: &str| {
        let Some(super::super::app::Modal::Ticket(ticket)) = app.modals.last_mut() else {
            panic!("no order form");
        };
        ticket.order_type = teji_client::OrderType::Limit;
        ticket.price = "110".into();
        ticket.price2 = "120".into();
        ticket.trigger = stop.into();
        ticket.trailing_points = "1".into();
    };
    set(&mut app, "111");
    key(&mut app, KeyCode::Enter);
    contains(&app, &["stop loss must be below"]);
    set(&mut app, "105");
    key(&mut app, KeyCode::Enter);
    contains(
        &app,
        &[
            "Review super order",
            "LIMIT at 110",
            "120",
            "105",
            "follows by 1",
            "Dhan account",
        ],
    );
    place.assert_calls_async(0).await;
    press(&mut app, 'y');
    press(&mut app, 'y');
    settle(&mut app, &mut rx, |app| said(app, "552211")).await;
    place.assert_calls_async(1).await;
}

#[tokio::test]
async fn super_orders_and_news_are_listed_and_a_waiting_one_is_cancelled() {
    let server = MockServer::start_async().await;
    let row = |id: &str, status: &str| {
        json!({
            "orderId": id, "orderStatus": status, "transactionType": "BUY",
            "exchangeSegment": "NSE_EQ", "productType": "INTRADAY", "orderType": "LIMIT",
            "validity": "DAY", "tradingSymbol": "INFY", "securityId": "1594", "quantity": 10,
            "price": 110.0, "triggerPrice": 0.0, "createTime": "2026-12-28 10:00:00",
            "updateTime": "2026-12-28 10:00:00", "remainingQuantity": 10, "filledQty": 0,
            "trailingJump": 1.0,
            "legDetails": [
                { "legName": "TARGET_LEG", "price": 120.0, "orderStatus": "PENDING", "quantity": 0, "remainingQuantity": 10 },
                { "legName": "STOP_LOSS_LEG", "triggerPrice": 105.0, "orderStatus": "PENDING", "quantity": 0, "remainingQuantity": 10 }
            ]
        })
    };
    server.mock(|when, then| {
        when.method(GET).path("/v2/super/orders");
        then.json_body(json!([row("771", "PENDING")]));
    });
    let cancel = server.mock(|when, then| {
        when.method(DELETE).path("/v2/super/orders/771/ENTRY_LEG");
        then.json_body(json!({ "orderId": "771", "orderStatus": "CANCELLED" }));
    });
    server.mock(|when, then| {
        when.method(POST).path("/v2/data/newsheadline");
        then.status(401)
            .json_body(json!({ "errorCode": "DH-902", "errorMessage": "Not subscribed" }));
    });
    let (mut app, mut rx) = ready(&server).await;
    app.set_workspace(Preset::Trades);
    press(&mut app, ']');
    press(&mut app, ']');
    contains(&app, &["Loading…"]);
    settle(&mut app, &mut rx, |app| screen(app).contains("1 in all")).await;
    contains(
        &app,
        &[
            "2026-12-28 10:00",
            "NSE:INFY",
            "120.00",
            "105.00",
            "pending / pending",
        ],
    );
    press(&mut app, 'd');
    contains(&app, &["771", "Cancels the entry"]);
    press(&mut app, 'y');
    settle(&mut app, &mut rx, |app| said(app, "cancelled")).await;
    cancel.assert_calls_async(1).await;

    press(&mut app, ']');
    let before = app.toasts().len();
    settle(&mut app, &mut rx, |app| screen(app).contains("₹999")).await;
    let new: Vec<_> = app
        .toasts()
        .iter()
        .skip(before)
        .map(|toast| toast.text.clone())
        .collect();
    let news = new.iter().filter(|text| text.contains("News")).count();
    assert!(
        news <= 1 && !new.iter().any(|text| text.contains("kite")),
        "{new:?}"
    );
}

#[tokio::test]
async fn company_details_open_over_the_watchlist() {
    let server = MockServer::start_async().await;
    let (mut app, _rx) = trading_app(&server);
    app.set_workspace(Preset::Trading);
    press(&mut app, 'D');
    contains(&app, &["NSE:INFY", "Loading…"]);
    let facts = |result| {
        AppEvent::Data(DataEvent::Company(super::super::company::Event {
            name: "NSE:INFY".into(),
            result,
        }))
    };
    app.on_event(facts(Ok(vec![("52-week high", "1,953.90".to_owned())])));
    contains(&app, &["52-week high", "1,953.90"]);
    app.on_event(facts(Err("needs Dhan's paid data plan".into())));
    contains(&app, &["needs Dhan's paid data plan"]);
    key(&mut app, KeyCode::Esc);
    assert!(app.modals.is_empty());
}

#[tokio::test]
async fn the_chain_shows_the_greeks_on_request() {
    use crate::instruments::{OptionChain, OptionLeg, OptionRow};
    let server = MockServer::start_async().await;
    let greeks =
        server.mock(|when, then| {
            when.method(POST).path("/v2/optionchain");
            then.json_body(json!({ "status": "success", "data": { "last_price": 25_812.4, "oc": {
            "25000.000000": { "ce": { "security_id": 42_528, "implied_volatility": 13.7, "oi": 60_000, "previous_oi": 45_000,
                "greeks": { "delta": 0.52, "theta": -14.8, "gamma": 0.0011, "vega": 12.6 } } }
        }}}));
        });
    let (mut app, mut rx) = trading_app(&server);
    app.set_workspace(Preset::Derivatives);
    let leg = OptionLeg {
        instrument_token: 42_528 * 16 + 2,
        tradingsymbol: "NIFTY26DEC25000CE".into(),
        exchange: "NFO".into(),
        lot_size: 75,
        tick_size: 0.05,
    };
    app.set_priced_chain_for_test(
        OptionChain {
            underlying: "NIFTY".into(),
            exchange: "NFO".into(),
            expiries: vec!["2026-12-29".into()],
            expiry: Some("2026-12-29".into()),
            rows: vec![OptionRow {
                strike: 25_000.0,
                call: Some(leg),
                put: None,
            }],
        },
        13 * 16,
    );
    assert!(!screen(&app).contains("DELTA"));
    greeks.assert_calls_async(0).await;
    press(&mut app, 'i');
    settle(&mut app, &mut rx, |app| screen(app).contains("0.52")).await;
    contains(&app, &["DELTA", "IV", "13.7", "-14.8", "12.6"]);
    press(&mut app, 'i');
    contains(
        &app,
        &[
            "OI CHG",
            "+15,000",
            "60,000",
            "███",
            "max pain 25,000",
            "by teji",
        ],
    );
    press(&mut app, 'i');
    assert!(!screen(&app).contains("DELTA"));
    greeks.assert_calls_async(1).await;
}

#[tokio::test]
async fn the_depth_pane_shows_twenty_levels_on_request() {
    use teji_client::ticker::{MarketDepth, Tick, TickerEvent};
    let mut app = ready(&MockServer::start_async().await).await.0;
    let token = app
        .watch_pane
        .selected(&app.watch)
        .expect("a watched share")
        .instrument_token;
    let mut tick = Tick::default();
    (tick.instrument_token, tick.last_price) = (token, Some(100.0));
    let level = |at: u32| crate::tui::data::test_models::depth_entry(5, 100.0 - f64::from(at), 1);
    let mut book = MarketDepth::default();
    book.buy = (0..20).map(level).collect();
    let mut five = book.clone();
    five.buy.truncate(5);
    tick.depth = Some(five);
    app.on_event(AppEvent::Ws(TickerEvent::Ticks(vec![tick])));
    app.set_workspace(Preset::Trading);
    app.focus_pane_for_test(PaneId::TradingDepth);
    key(&mut app, KeyCode::Char('z'));
    contains(&app, &["96.00", "20 levels"]);
    assert!(!screen(&app).contains("85.00"));
    // The book itself comes from a feed of its own, which this test stands in for.
    app.deep_depth.set_for_test(token, Ok(Some(book.clone())));
    contains(&app, &["96.00", "85.00"]);
    app.deep_depth.set_for_test(token, Ok(None));
    assert!(
        !screen(&app).contains("85.00"),
        "a lost feed leaves an old book"
    );
    app.deep_depth.set_for_test(token, Ok(Some(book)));
    let refusal = app.deep_depth.set_for_test(token, Err("no plan".into()));
    assert_eq!(refusal.as_deref(), Some("no plan"));
    assert!(!screen(&app).contains("85.00") && !app.deep_depth.on);
}
