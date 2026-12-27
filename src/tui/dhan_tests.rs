//! What differs in the full screen app for a Dhan account.

use super::app::{App, Side};
use super::data::DataEvent;
use super::event::{AppEvent, WsState};
use super::marketwatch::{State as WatchState, WatchItem};
use super::notes::Pad;
use super::settings::Settings;
use super::workspace::{PaneId, Preset};
use crossterm::event::{KeyCode, KeyEvent};
use httpmock::Method::POST;
use httpmock::MockServer;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::{Value, json};
use std::sync::Arc;
use teji_client::dhan::{DhanInstrument, DhanInstrumentLoader, DhanInstruments, TradingSwitch};
use teji_client::ticker::{CloseReason, Tick, TickerEvent};
use teji_client::{AccessToken, TejiClient};
use tokio::sync::mpsc;

mod extras;

const INFY: u32 = 1_594 * 16 + 1;

/// Nothing listens at its address, so a request that slips out only fails.
fn app() -> App {
    let client = TejiClient::builder("1000000132")
        .dhan()
        .base_url("http://127.0.0.1:1")
        .access_token(AccessToken::new("jwt").unwrap())
        .build()
        .unwrap();
    let watch = WatchState::test_loaded(vec![WatchItem {
        exchange: "NSE".into(),
        tradingsymbol: "INFY".into(),
        instrument_token: INFY,
        ..WatchItem::default()
    }]);
    let (tx, _rx) = mpsc::channel(64);
    App::new(
        client,
        tx,
        watch,
        Pad::default(),
        false,
        &Settings::default(),
    )
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(160, 48)).unwrap();
    terminal.draw(|frame| super::ui::draw(frame, app)).unwrap();
    let buffer = terminal.backend().buffer();
    buffer
        .content()
        .chunks(160)
        .map(|row| {
            row.iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>()
                + "\n"
        })
        .collect()
}

fn press(app: &mut App, key: char) {
    app.on_event(AppEvent::Key(KeyEvent::from(KeyCode::Char(key))));
}

fn tick(token: u32, last_price: f64, close: f64) -> AppEvent {
    let mut tick = Tick::default();
    tick.instrument_token = token;
    tick.last_price = Some(last_price);
    tick.close = Some(close);
    AppEvent::Ws(TickerEvent::Ticks(vec![tick]))
}

fn positions(change: &Value) -> AppEvent {
    let mut row = json!({
        "tradingsymbol": "INFY", "exchange": "NSE", "instrument_token": INFY, "product": "NRML",
        "quantity": 10, "overnight_quantity": 10, "multiplier": 1.0, "average_price": 90.0,
        "close_price": 0.0, "last_price": 110.0, "value": 0.0, "pnl": 200.0, "unrealised": 200.0,
        "realised": 0.0, "buy_quantity": 10, "buy_price": 90.0, "buy_value": 900.0, "buy_m2m": 0.0,
        "sell_quantity": 0, "sell_price": 0.0, "sell_value": 0.0, "sell_m2m": 0.0,
        "day_buy_quantity": 0, "day_buy_price": 0.0, "day_buy_value": 0.0,
        "day_sell_quantity": 0, "day_sell_price": 0.0, "day_sell_value": 0.0
    });
    row.as_object_mut()
        .unwrap()
        .extend(change.as_object().unwrap().clone());
    let reply = serde_json::from_value(json!({ "net": [row], "day": [] })).unwrap();
    AppEvent::Data(DataEvent::Positions(Ok(reply)))
}

/// The day's profit of the only position, at its live price.
fn day_pnl(app: &App) -> Option<f64> {
    let position = &app.positions.as_ref().unwrap().net[0];
    super::data::position_live_day_pnl(position, app.live_ltp(position.instrument_token))
}

#[tokio::test]
async fn the_live_previous_close_gives_a_carried_position_its_day_profit() {
    let mut app = app();
    app.on_event(positions(&json!({})));
    assert_eq!(day_pnl(&app), None, "Dhan alone does not say");
    app.on_event(tick(INFY, 112.0, 100.0));
    assert_eq!(day_pnl(&app), Some(120.0), "ten shares up twelve");
    // The next refresh brings the position again, without a new price.
    app.on_event(positions(&json!({})));
    assert_eq!(day_pnl(&app), Some(120.0));

    // Four of the ten were sold today at 105, and ten more bought at 108.
    app.on_event(positions(&json!({
        "quantity": 16, "day_sell_quantity": 4, "day_sell_value": 420.0,
        "day_buy_quantity": 10, "day_buy_value": 1080.0
    })));
    let by_hand = 6.0 * 12.0 + 4.0 * 5.0 + 10.0 * 4.0;
    assert_eq!(day_pnl(&app), Some(by_hand));

    // All ten sold at 105: the price no longer matters.
    app.on_event(positions(&json!({
        "quantity": 0, "last_price": 0.0, "day_sell_quantity": 10, "day_sell_value": 1050.0
    })));
    assert_eq!(day_pnl(&app), Some(50.0));

    // How many units an MCX lot has is not known, so neither is the profit.
    app.on_event(positions(&json!({ "exchange": "MCX" })));
    assert_eq!(day_pnl(&app), None);
}

#[tokio::test]
async fn an_account_without_the_data_plan_keeps_working() {
    let mut app = app();
    app.set_workspace(Preset::Trading);
    app.on_event(AppEvent::Ws(TickerEvent::Connected));
    let refused = format!(
        "Dhan API error DH-902{}",
        teji_client::dhan::NEEDS_DATA_PLAN
    );
    let before = app.toasts().len();
    app.on_event(AppEvent::Data(DataEvent::Circuits {
        tokens: vec![INFY],
        result: Err(refused),
    }));
    app.on_event(AppEvent::Ws(TickerEvent::Connected));
    app.on_event(AppEvent::Ws(TickerEvent::Closed(CloseReason::NoDataPlan)));
    assert_eq!(app.ws_state, WsState::NoDataPlan);
    assert_eq!(app.toasts().len(), before + 1, "it is said once");
    assert!(app.ws_fatal.is_none(), "nothing is blocked");
    let shown = screen(&app);
    assert!(shown.contains("○ no live prices"), "{shown}");
    assert!(shown.contains("Needs Dhan's paid data plan"), "{shown}");
}

#[tokio::test]
async fn practice_mode_is_marked_and_asks_for_no_prices() {
    let mut app = app();
    app.set_workspace(Preset::Trading);
    app.practise();
    let shown = screen(&app);
    assert!(shown.contains("○ PRACTICE"), "{shown}");
    assert!(shown.contains("Not in practice mode"), "{shown}");
    assert!(app.ticker.is_none());
    let mut narrow = Terminal::new(TestBackend::new(80, 24)).unwrap();
    narrow.draw(|frame| super::ui::draw(frame, &app)).unwrap();
    let top: String = (0..80)
        .map(|x| narrow.backend().buffer()[(x, 0)].symbol())
        .collect();
    assert!(top.contains("PRACTICE"), "{top}");
}

#[tokio::test]
async fn an_order_update_names_the_instrument_and_the_reason() {
    let mut app = app();
    let update = |data: Value| {
        // The crate builds updates from Dhan's messages only.
        teji_client::ticker::DhanOrderUpdate::parse(
            &json!({ "Type": "order_alert", "Data": data }).to_string(),
        )
        .unwrap()
    };
    app.on_event(AppEvent::DhanOrder(update(json!({
        "DisplayName": "Infosys", "Status": "Traded"
    }))));
    assert_eq!(
        app.toasts().back().unwrap().text,
        "order update: Infosys COMPLETE"
    );
    app.on_event(AppEvent::DhanOrder(update(json!({
        "DisplayName": "Infosys", "Status": "REJECTED", "ReasonDescription": "RMS: margin"
    }))));
    assert_eq!(
        app.toasts().back().unwrap().text,
        "order update: Infosys REJECTED: RMS: margin"
    );
}

#[tokio::test]
async fn every_workspace_draws_without_kite_or_its_features() {
    let mut app = app();
    app.on_event(positions(&json!({})));
    for preset in Preset::ALL {
        app.set_workspace(preset);
        let shown = screen(&app);
        for word in ["Kite", "IPO", "Bids", "MF"] {
            assert!(
                !shown.contains(word),
                "{word} in {}:\n{shown}",
                preset.title()
            );
        }
    }
    let words: Vec<&str> = super::palette::catalog().map(|kw| kw.word).collect();
    assert!(
        words.contains(&"trades") && !words.contains(&"bids"),
        "{words:?}"
    );
}

#[tokio::test]
async fn the_trades_workspace_shows_past_trades_and_the_ledger() {
    let mut app = app();
    app.set_workspace(Preset::Trades);
    assert!(screen(&app).contains("Loading…"));
    let trades = json!([
        {"time": "2026-12-24 10:15:03", "transaction_type": "SELL", "exchange": "NSE",
         "tradingsymbol": "INFY", "product": "CNC", "quantity": 10, "price": 1520.5,
         "value": 15205.0, "charges": 18.4},
        {"time": "2026-12-22 09:20:00", "transaction_type": "BUY", "exchange": "NSE",
         "tradingsymbol": "IDEA", "product": "MIS", "quantity": 100, "price": 12.97,
         "value": 1297.0, "charges": 1.6}
    ]);
    let ledger = json!([{"date": "2026-12-23", "description": "FUNDS DEPOSITED", "type": "PAYIN",
        "debit": 0.0, "credit": 25000.0, "balance": 25000.0}]);
    let rows = |rows: &Value| serde_json::from_value(rows.clone()).unwrap();
    for (section, reply) in super::statement::Section::ALL
        .into_iter()
        .zip([&trades, &ledger])
    {
        let event = super::statement::Event::test(section, 30, Ok(rows(reply)));
        app.on_event(AppEvent::Data(DataEvent::Statement(event)));
    }
    let shown = screen(&app);
    for text in [
        "last 30 days",
        "2 in all",
        "₹15,205.00",
        "₹20.00",
        "2026-12-24 10:15",
    ] {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
    press(&mut app, 'j');
    assert_eq!(app.pane_row(PaneId::Trades), 1);
    press(&mut app, ']');
    assert_eq!(
        app.pane_row(PaneId::Trades),
        0,
        "a new section starts at the top"
    );
    let shown = screen(&app);
    for text in ["1 in all", "FUNDS DEPOSITED", "25,000.00"] {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
    press(&mut app, 'd');
    let shown = screen(&app);
    assert!(
        shown.contains("last 90 days") && shown.contains("Loading…"),
        "{shown}"
    );
}

#[tokio::test]
async fn an_unknown_price_is_blank_until_the_live_one_comes() {
    let mut app = app();
    app.on_event(positions(&json!({ "last_price": 0.0 })));
    let shown = screen(&app);
    assert!(!shown.contains("-100.00%"), "{shown}");
    let gtts = json!([{
        "id": 7, "user_id": "1000000132", "type": "single", "status": "active",
        "created_at": null, "updated_at": null, "orders": [],
        "condition": {"exchange": "NSE", "tradingsymbol": "SBIN", "instrument_token": 3_045 * 16 + 1,
                      "last_price": 0.0, "trigger_values": [900.0]}
    }]);
    let gtts = serde_json::from_value(gtts).unwrap();
    app.set_workspace(Preset::Orders);
    app.on_event(AppEvent::Data(DataEvent::Gtts(Ok(gtts))));
    let row = |app: &App| {
        let shown = screen(app);
        let row = shown
            .lines()
            .find(|line| line.contains("SBIN"))
            .map(str::to_owned);
        row.unwrap_or_else(|| panic!("{shown}"))
    };
    assert!(!row(&app).contains(" 0.00"), "{}", row(&app));
    assert!(app.desired_subscriptions().contains_key(&(3_045 * 16 + 1)));
    app.on_event(tick(3_045 * 16 + 1, 987.65, 980.0));
    assert!(row(&app).contains("987.65"), "{}", row(&app));
}

/// An app that knows its instruments and may trade, on a mock Dhan.
fn trading_app(server: &MockServer) -> (App, mpsc::Receiver<AppEvent>) {
    let loader =
        DhanInstrumentLoader::new(|| async { Ok(Arc::new(OnlyInfy) as Arc<dyn DhanInstruments>) });
    let client = TejiClient::builder("1000000132")
        .dhan()
        .base_url(server.base_url())
        .access_token(AccessToken::new("jwt").unwrap())
        .dhan_instruments(loader)
        .trading(TradingSwitch::new(|| true))
        .local_alerts(crate::local_alerts::local(alerts_file(server)))
        .build()
        .unwrap();
    let mut app = app();
    let (tx, rx) = mpsc::channel(64);
    app.connect_for_test(client, tx);
    app.list_contracts_for_test(&[("NSE", "INFY", INFY), ("MCX", "GOLDM", 5)]);
    (app, rx)
}

/// Its own for each test, as each has a server of its own.
fn alerts_file(server: &MockServer) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "teji-alerts-{}-{}.json",
        std::process::id(),
        server.port()
    ))
}

struct OnlyInfy;

impl DhanInstruments for OnlyInfy {
    fn by_token(&self, _: u32) -> Option<DhanInstrument> {
        None
    }
    fn token(&self, name: &str) -> Option<u32> {
        (name == "NSE:INFY").then_some(INFY)
    }
}

/// Feeds the app its replies until one leaves it with `done`.
async fn settle(app: &mut App, rx: &mut mpsc::Receiver<AppEvent>, done: impl Fn(&App) -> bool) {
    while !done(app) {
        let event = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv());
        app.on_event(event.await.expect("a reply").unwrap());
    }
}

fn ip_mock(server: &MockServer, allowed: bool) -> httpmock::Mock<'_> {
    server.mock(|when, then| {
        when.path("/v2/ip/getIP");
        then.json_body(json!({
            "primaryIP": "10.0.0.1", "detectedIP": "10.0.0.9", "ordersAllowed": allowed
        }));
    })
}

fn said(app: &App, text: &str) -> bool {
    app.toasts().iter().any(|toast| toast.text.contains(text))
}

fn key(app: &mut App, code: KeyCode) {
    app.on_event(AppEvent::Key(KeyEvent::from(code)));
}

fn open_buy(app: &mut App) {
    app.open_ticket(Side::Buy, "NSE".into(), "INFY".into(), INFY, 0, None);
}

#[tokio::test]
async fn nothing_opens_a_form_while_teji_is_read_only() {
    let mut app = app();
    app.on_event(positions(&json!({})));
    app.on_event(tick(INFY, 110.0, 100.0));
    for (preset, keys) in [
        (Preset::Trading, "bsg"),
        (Preset::Portfolio, "xbsc"),
        (Preset::Derivatives, "bs"),
        (Preset::Orders, "xm"),
    ] {
        app.set_workspace(preset);
        for key in keys.chars() {
            press(&mut app, key);
            let shown = screen(&app);
            assert!(
                app.modals.is_empty(),
                "{key} in {}:\n{shown}",
                preset.title()
            );
        }
    }
    assert!(said(&app, "teji trading on"));
}

#[tokio::test]
async fn an_order_form_waits_for_dhans_yes_to_this_address() {
    let server = MockServer::start_async().await;
    let ip = ip_mock(&server, false);
    let (mut app, mut rx) = trading_app(&server);
    open_buy(&mut app);
    assert!(app.modals.is_empty());
    assert!(said(&app, "checking with Dhan"));
    settle(&mut app, &mut rx, App::order_ip_known).await;
    open_buy(&mut app);
    assert!(app.modals.is_empty(), "{}", screen(&app));
    assert!(said(&app, "this computer's address is 10.0.0.9"));
    // Taking an order back does not wait for our check.
    assert!(!app.cancelling_disabled_for_test());
    settle(&mut app, &mut rx, App::order_ip_known).await;
    ip.assert_calls_async(2).await;
}

#[tokio::test]
async fn an_order_is_reviewed_and_sent_once() {
    let server = MockServer::start_async().await;
    ip_mock(&server, true);
    let margin = server.mock(|when, then| {
        when.method(POST)
            .path("/v2/margincalculator")
            .json_body_includes(json!({ "price": 110.0 }).to_string());
        then.json_body(json!({ "totalMargin": 1111.0, "brokerage": 20.0 }));
    });
    let place = server.mock(|when, then| {
        when.method(POST).path("/v2/orders").json_body_includes(
            json!({ "transactionType": "BUY", "securityId": "1594", "orderType": "MARKET",
                    "price": 0.0, "afterMarketOrder": false })
            .to_string(),
        );
        then.json_body(json!({ "orderId": "112111182198", "orderStatus": "TRANSIT" }));
    });
    let (mut app, mut rx) = trading_app(&server);
    app.on_event(tick(INFY, 110.0, 100.0));
    app.check_order_ip();
    settle(&mut app, &mut rx, App::order_ip_known).await;

    open_buy(&mut app);
    let shown = screen(&app);
    for text in ["amo", "DAY", "IOC"] {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
    for text in ["iceberg", "TTL", "Protection", "Kite"] {
        assert!(!shown.contains(text), "{text} in:\n{shown}");
    }
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Left);
    key(&mut app, KeyCode::Enter);
    settle(&mut app, &mut rx, |app| screen(app).contains("Brokerage")).await;
    let shown = screen(&app);
    for text in [
        "price-protection",
        "on your Dhan account",
        "1,111.00",
        "20.00",
    ] {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
    assert!(!shown.contains("Kite"), "{shown}");
    place.assert_calls_async(0).await;

    press(&mut app, 'y');
    press(&mut app, 'y');
    settle(&mut app, &mut rx, |app| said(app, "112111182198")).await;
    margin.assert_calls_async(1).await;
    place.assert_calls_async(1).await;
}

#[tokio::test]
async fn a_forever_order_needs_no_live_price_and_has_one_leg() {
    let server = MockServer::start_async().await;
    ip_mock(&server, true);
    server.mock(|when, then| {
        when.path("/v2/profile");
        then.json_body(json!({ "ddpi": "Active" }));
    });
    let place = server.mock(|when, then| {
        when.method(POST)
            .path("/v2/forever/orders")
            .json_body_includes(
                json!({ "orderFlag": "SINGLE", "price": 90.0, "triggerPrice": 91.0,
                        "transactionType": "SELL" })
                .to_string(),
            );
        then.json_body(json!({ "orderId": "77", "orderStatus": "PENDING" }));
    });
    let (mut app, mut rx) = trading_app(&server);
    app.check_order_ip();
    settle(&mut app, &mut rx, App::order_ip_known).await;
    app.open_gtt_ticket_for_test("INFY", INFY, 5, 90.0, 91.0);
    let shown = screen(&app);
    for text in ["OCO", "Trailing", "Kite"] {
        assert!(!shown.contains(text), "{text} in:\n{shown}");
    }
    key(&mut app, KeyCode::Enter);
    let shown = screen(&app);
    assert!(shown.contains("DDPI"), "{shown}");
    for text in ["LTP", "Fires", "Kite"] {
        assert!(!shown.contains(text), "{text} in:\n{shown}");
    }
    press(&mut app, 'y');
    settle(&mut app, &mut rx, |app| said(app, "77")).await;
    place.assert_calls_async(1).await;
}

#[tokio::test]
async fn what_dhan_or_teji_cannot_trade_says_so() {
    let server = MockServer::start_async().await;
    ip_mock(&server, true);
    let (mut app, mut rx) = trading_app(&server);
    app.check_order_ip();
    settle(&mut app, &mut rx, App::order_ip_known).await;
    app.open_ticket(Side::Buy, "MCX".into(), "GOLDM".into(), 5, 0, None);
    assert!(app.modals.is_empty());
    assert!(said(&app, "lots or units"));
}

#[tokio::test]
async fn us_shares_are_sold_from_the_trades_workspace_after_a_review() {
    crate::instruments::UsStocks::load_for_test();
    let server = MockServer::start_async().await;
    let place = server
        .mock_async(|when, then| {
            when.method(httpmock::Method::POST)
                .path("/v2/globalstocks/orders")
                .json_body_includes(
                    json!({ "securityId": "10000025", "transactionType": "SELL",
                            "orderType": "MARKET", "quantity": 0.25 })
                    .to_string(),
                );
            then.json_body(json!({ "orderId": "12", "orderStatus": "TRANSIT" }));
        })
        .await;
    let (mut app, mut events) = trading_app(&server);
    app.set_workspace(Preset::Trades);
    press(&mut app, '[');
    press(&mut app, '[');
    let rows = json!([{
        "tradingSymbol": "AAPL", "displayName": "Apple", "quantity": 0.25,
        "avgCostPrice": 200.0, "currentValue": 1062.5, "gainValue": 12.5, "ltp": 250.0
    }]);
    let section = super::statement::Section::UsHoldings;
    let rows = serde_json::from_value(rows).unwrap();
    let event = super::statement::Event::test(section, 30, Ok(rows));
    app.on_event(AppEvent::Data(DataEvent::Statement(event)));
    let shown = screen(&app);
    for text in ["AAPL Apple", "value $1,062.50", "gain $12.50"] {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
    press(&mut app, 's');
    let shown = screen(&app);
    for text in ["US stock", "AAPL", "0.25", "Limit price"] {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
    app.on_event(AppEvent::Key(KeyEvent::from(KeyCode::Enter)));
    let shown = screen(&app);
    for text in ["AAPL (Apple)", "0.25 shares", "Market"] {
        assert!(shown.contains(text), "{text} is not in:\n{shown}");
    }
    place.assert_calls_async(0).await;
    app.on_event(AppEvent::Key(KeyEvent::from(KeyCode::Enter)));
    loop {
        if let AppEvent::Data(DataEvent::OrderPlaced(result)) = events.recv().await.unwrap() {
            assert_eq!(result.unwrap().order_id, "12");
            break;
        }
    }
    place.assert_calls_async(1).await;
}
