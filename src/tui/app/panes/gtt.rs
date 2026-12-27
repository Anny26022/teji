use super::super::modals::cancellation::batch_review_lines;
use super::super::{App, Modal, PRODUCTS, Side, ToastLevel};
use crate::cli::StreamMode;
use crate::tui::data::{self, Gtt};
use crate::tui::subscriptions::{Demands, Reserve};
use crate::tui::ticket::{ConfirmState, PendingAction, gtt_terms};
use crossterm::event::{KeyCode, KeyEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GttSort {
    #[default]
    Created,
    Status,
    Symbol,
    Type,
}

impl GttSort {
    pub const ALL: [Self; 4] = [Self::Created, Self::Status, Self::Symbol, Self::Type];

    pub(in crate::tui::app) fn next(self) -> Self {
        match self {
            GttSort::Created => GttSort::Status,
            GttSort::Status => GttSort::Symbol,
            GttSort::Symbol => GttSort::Type,
            GttSort::Type => GttSort::Created,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GttSort::Created => "created ▼",
            GttSort::Status => "status ▲",
            GttSort::Symbol => "symbol ▲",
            GttSort::Type => "type ▲",
        }
    }
}

pub(in crate::tui::app) fn gtt_key(gtt: &Gtt) -> i64 {
    gtt.id
}

pub fn gtts_order(gtts: &[Gtt], mode: GttSort) -> Vec<usize> {
    let mut order: Vec<usize> = (0..gtts.len()).collect();
    match mode {
        GttSort::Created => order.sort_by(|&a, &b| {
            gtts[b]
                .created_at
                .cmp(&gtts[a].created_at)
                .then_with(|| gtts[b].id.cmp(&gtts[a].id))
        }),
        GttSort::Status => {
            order.sort_by(|&a, &b| gtts[a].status.cmp(&gtts[b].status));
        }
        GttSort::Symbol => order.sort_by(|&a, &b| {
            gtts[a]
                .condition
                .tradingsymbol
                .cmp(&gtts[b].condition.tradingsymbol)
        }),
        GttSort::Type => {
            order.sort_by(|&a, &b| gtts[a].trigger_type.cmp(&gtts[b].trigger_type));
        }
    }
    order
}

impl App {
    fn resolve_token(&self, exchange: &str, tradingsymbol: &str) -> u32 {
        let Some(store) = &self.instruments else {
            return 0;
        };
        store
            .by_exact_symbol(tradingsymbol)
            .into_iter()
            .find(|inst| inst.exchange == exchange && inst.tradingsymbol == tradingsymbol)
            .map_or(0, |inst| inst.instrument_token)
    }

    /// Finds the instrument of each active GTT, so that the pane can show its live price.
    /// An exchange can give the token of an expired contract to another one, so this looks
    /// up the symbol, as the modify ticket does, and leaves out a GTT that has ended. Dhan
    /// names the instrument itself, which serves until the list has it.
    pub(in crate::tui::app) fn link_gtts(&mut self) {
        self.gtt_tokens = self
            .gtts
            .iter()
            .flatten()
            .filter(|gtt| gtt.status == "active")
            .map(|gtt| {
                let condition = &gtt.condition;
                let token = match self.resolve_token(&condition.exchange, &condition.tradingsymbol)
                {
                    0 if self.client.is_dhan() => condition.instrument_token.unwrap_or(0),
                    token => token,
                };
                (gtt.id, token)
            })
            .filter(|(_, token)| *token != 0)
            .collect();
        self.sync_subscriptions();
    }

    pub(in crate::tui::app) fn gtt_demands(&self) -> Demands {
        let mut demands = Demands::default();
        for token in self.gtt_tokens.values() {
            demands.want(Reserve::Visible, *token, StreamMode::Ltp);
        }
        demands
    }

    pub fn gtt_ltp(&self, gtt: &Gtt) -> Option<f64> {
        self.live_ltp(*self.gtt_tokens.get(&gtt.id)?)
    }

    pub(in crate::tui::app) fn on_gtt_result(
        &mut self,
        verb: &str,
        result: Result<String, String>,
    ) {
        self.pending_action = false;
        match result {
            Ok(trigger_id) => {
                self.toast(ToastLevel::Success, format!("GTT {verb}: {trigger_id}"));
                data::spawn_refresh_gtts(self.client.clone(), self.events_tx.clone());
            }
            Err(err) => {
                self.toast(
                    ToastLevel::Error,
                    format!("GTT {verb} request failed: {err}"),
                );
                data::spawn_refresh_gtts(self.client.clone(), self.events_tx.clone());
            }
        }
    }

    pub(in crate::tui::app) fn key_gtt(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char(' ') => {
                if let Some(gtt) = self.selected_gtt() {
                    self.books.gtt_marks.toggle(gtt.id);
                }
                return;
            }
            KeyCode::Char('x') if !self.books.gtt_marks.is_empty() => {
                if !self.cancelling_disabled() {
                    self.open_gtts_delete_confirm();
                }
                return;
            }
            KeyCode::Char('x' | 'm') => {}
            _ => return,
        }
        let Some(gtt) = self.selected_gtt() else {
            return;
        };
        match key.code {
            KeyCode::Char('x') => {
                if self.cancelling_disabled() {
                    return;
                }
                let triggers = gtt
                    .condition
                    .trigger_values
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                let order_line = if gtt.orders.is_empty() {
                    ".".to_string()
                } else {
                    gtt.orders
                        .iter()
                        .map(|order| {
                            format!(
                                "{} {} @ {}",
                                order.transaction_type, order.quantity, order.price
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" / ")
                };
                self.modals
                    .push(Modal::Confirm(Box::new(ConfirmState::plain(
                        "Delete GTT".to_string(),
                        vec![
                            ("Trigger".to_string(), gtt.id.to_string()),
                            (
                                "Symbol".to_string(),
                                format!(
                                    "{}:{}",
                                    gtt.condition.exchange, gtt.condition.tradingsymbol
                                ),
                            ),
                            ("Trigger at".to_string(), triggers),
                            ("Order".to_string(), order_line),
                            ("Status".to_string(), gtt.status.clone()),
                        ],
                        PendingAction::DeleteGtt { trigger_id: gtt.id },
                    ))));
            }
            KeyCode::Char('m') => {
                if gtt.status != "active" {
                    self.toast(ToastLevel::Error, format!("GTT {} is not active", gtt.id));
                    return;
                }
                if gtt.orders.len() > 1 {
                    self.toast(
                        ToastLevel::Info,
                        "teji cannot change a two-leg forever order. Use Dhan's app, or delete it with x",
                    );
                    return;
                }
                self.open_gtt_modify(&gtt);
                // Nothing tells teji of a change made elsewhere since the last poll.
                data::spawn_refresh_gtts(self.client.clone(), self.events_tx.clone());
            }
            _ => {}
        }
    }

    pub(in crate::tui::app) fn open_gtt_modify(&mut self, gtt: &Gtt) {
        if self.still_changing("GTT", self.gtt_writes.contains(&gtt.id)) {
            return;
        }
        let Some(order) = gtt.orders.first() else {
            self.toast(ToastLevel::Error, "GTT has no order leg");
            return;
        };
        let side = if order.transaction_type == "SELL" {
            Side::Sell
        } else {
            Side::Buy
        };
        let token = self.resolve_token(&gtt.condition.exchange, &gtt.condition.tradingsymbol);

        let product = order.product.as_str();
        if !PRODUCTS.contains(&product) {
            self.toast(
                ToastLevel::Error,
                format!(
                    "GTT {} has products the TUI cannot edit; modify it on Dhan Web",
                    gtt.id
                ),
            );
            return;
        }

        // The ticket writes LIMIT legs only, so another type would be lost.
        if order.order_type != "LIMIT" {
            self.toast(
                ToastLevel::Error,
                format!(
                    "GTT {} places a {} order, which the TUI cannot edit; change it in Dhan's app",
                    gtt.id, order.order_type
                ),
            );
            return;
        }

        #[expect(
            clippy::cast_possible_truncation,
            reason = "GTT wire quantity uses f64 and keeps the existing integer conversion"
        )]
        let quantity = order.quantity as i64;
        self.open_gtt_ticket(
            side,
            gtt.condition.exchange.clone(),
            gtt.condition.tradingsymbol.clone(),
            token,
            quantity,
            Some(product),
            Some(order.price),
            gtt.condition.trigger_values.first().copied(),
            Some(gtt.id),
        );
        if let Some(Modal::Ticket(state)) = self.modals.last_mut() {
            state.seen_gtt = Some(gtt_terms(gtt));
        }
    }

    pub fn gtts_display_order(&self) -> Vec<usize> {
        let Some(gtts) = self.gtts.as_deref() else {
            return Vec::new();
        };
        self.books
            .gtt
            .cached_order(self.gtts_gen, |sort| gtts_order(gtts, sort))
    }

    pub fn gtts_display_row(&self, display: &[usize]) -> usize {
        let gtts = self.gtts.as_deref().unwrap_or_default();
        self.books
            .gtt
            .display_row(display, |i| gtts.get(i).map(gtt_key))
    }

    pub(in crate::tui::app) fn toggle_all_gtt_marks(&mut self) {
        let ids = self
            .gtts
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(gtt_key)
            .collect();
        self.books.gtt_marks.toggle_all(ids);
    }

    pub fn is_gtt_marked(&self, trigger_id: i64) -> bool {
        self.books.gtt_marks.contains(&trigger_id)
    }

    /// The marked GTTs in the order the pane lists them.
    pub(in crate::tui::app) fn marked_gtts(&self) -> Vec<Gtt> {
        let gtts = self.gtts.as_deref().unwrap_or_default();
        self.gtts_display_order()
            .into_iter()
            .filter_map(|index| gtts.get(index))
            .filter(|gtt| self.is_gtt_marked(gtt.id))
            .cloned()
            .collect()
    }

    fn open_gtts_delete_confirm(&mut self) {
        let gtts = self.marked_gtts();
        if gtts.is_empty() {
            return;
        }
        let lines = batch_review_lines(
            "GTTs",
            "GTT",
            gtts.iter().map(|gtt| {
                format!(
                    "{} · {}:{} · {}",
                    gtt.id, gtt.condition.exchange, gtt.condition.tradingsymbol, gtt.status
                )
            }),
        );
        let noun = if gtts.len() == 1 { "GTT" } else { "GTTs" };
        self.modals
            .push(Modal::Confirm(Box::new(ConfirmState::plain(
                format!("Delete {} {noun}", gtts.len()),
                lines,
                PendingAction::DeleteGtts {
                    trigger_ids: gtts.iter().map(|gtt| gtt.id).collect(),
                },
            ))));
    }

    fn selected_gtt(&self) -> Option<Gtt> {
        let order = self.gtts_display_order();
        let gtts = self.gtts.as_deref().unwrap_or_default();
        self.books
            .gtt
            .target(&order, |i| gtts.get(i).map(gtt_key))
            .and_then(|natural| gtts.get(natural))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::test_support::{
        H, W, char_key, click, ltp_tick, master_inst, mock_app, open_ticket_state, region_of,
        render, screen, test_app,
    };
    use super::super::super::{App, GttSort, Modal, Side, ui};
    use super::gtts_order;
    use crate::tui::data::{DataEvent, Gtt};
    use crate::tui::event::AppEvent;
    use crate::tui::instruments::InstrumentStore;
    use crate::tui::ticket::{PendingAction, TicketField, build_confirm, gtt_wire_form};
    use crate::tui::workspace::Preset;
    use crossterm::event::{KeyCode, KeyEvent};
    use std::sync::Arc;
    use std::time::Duration;
    use teji_client::ticker::TickerEvent;

    fn gtt(id: i64, created: &str, status: &str, symbol: &str, trigger_type: &str) -> Gtt {
        {
            let mut row = crate::tui::data::test_models::gtt();
            row.id = id;
            row.trigger_type = trigger_type.into();
            row.status = status.into();
            row.created_at = created.replace(' ', "T").parse().ok();
            row.condition = {
                let mut row = crate::tui::data::test_models::gtt_condition();
                row.exchange = "NSE".into();
                row.tradingsymbol = symbol.into();
                row.trigger_values = vec![100.0];
                row.last_price = 95.0;
                row.trailing_points = Vec::new();
                row
            };
            row.orders = vec![];
            row
        }
    }

    #[test]
    fn gtt_sort_supports_created_status_symbol_and_type() {
        let gtts = [
            gtt(1, "2026-07-20 10:00:00", "triggered", "ZZZ", "single"),
            gtt(2, "2026-07-22 10:00:00", "active", "AAA", "two-leg"),
            gtt(3, "2026-07-21 10:00:00", "disabled", "MMM", "trailing"),
        ];
        assert_eq!(gtts_order(&gtts, GttSort::Created), vec![1, 2, 0]);
        assert_eq!(gtts_order(&gtts, GttSort::Status), vec![1, 2, 0]);
        assert_eq!(gtts_order(&gtts, GttSort::Symbol), vec![1, 2, 0]);
        assert_eq!(gtts_order(&gtts, GttSort::Type), vec![0, 2, 1]);
    }

    #[test]
    fn the_ltp_column_shows_the_live_price_and_not_the_one_saved_with_the_trigger() {
        const INFY: u32 = 408_065;
        let gtts = || {
            let mut row = gtt(42, "2026-12-01 10:00:00", "active", "INFY", "single");
            row.condition.trigger_values = vec![1400.0];
            row.condition.last_price = 1500.0;
            AppEvent::Data(DataEvent::Gtts(Ok(vec![row])))
        };
        let instruments = || {
            let store = InstrumentStore::new(vec![
                master_inst("BSE", "BSE", "INFY", 128_083_204),
                master_inst("NSE", "NSE", "INFY", INFY),
            ]);
            AppEvent::Data(DataEvent::Instruments(Ok(Arc::new(store))))
        };
        let subscribed = |app: &App| app.desired_subscriptions().into_keys().collect::<Vec<_>>();
        for events in [[gtts(), instruments()], [instruments(), gtts()]] {
            let mut app = test_app();
            app.set_workspace(Preset::Orders);
            for event in events {
                app.on_event(event);
            }
            assert_eq!(subscribed(&app), vec![INFY]);
            let row = |app: &App| {
                let text = screen(app, W, H);
                let row = text.lines().find(|line| line.contains("1,400.00"));
                row.expect("the GTT row").to_string()
            };
            assert!(!row(&app).contains("1,500.00"), "{}", row(&app));

            app.on_ws(TickerEvent::Ticks(vec![ltp_tick(INFY, 1405.0)]));
            assert!(row(&app).contains("1,405.00"), "{}", row(&app));

            app.set_workspace(Preset::Portfolio);
            assert!(subscribed(&app).is_empty(), "the pane is off screen");

            app.set_workspace(Preset::Orders);
            app.on_ws(TickerEvent::Ticks(vec![ltp_tick(INFY, 1405.0)]));
            let mut ended = app.gtts.clone().unwrap();
            ended[0].status = "triggered".into();
            app.on_event(AppEvent::Data(DataEvent::Gtts(Ok(ended))));
            assert!(subscribed(&app).is_empty(), "the GTT has ended");
            assert!(!row(&app).contains("1,405.00"), "{}", row(&app));
        }
    }

    /// An active GTT to sell INFY with one leg for each of `products`.
    fn sell_gtt(exchange: &str, products: &[&str]) -> Gtt {
        let mut row = gtt(42, "", "active", "INFY", "single");
        row.condition.exchange = exchange.into();
        row.condition.last_price = 1100.0;
        row.condition.trigger_values = vec![1000.0, 1150.0];
        row.condition.trigger_values.truncate(products.len());
        if products.len() == 2 {
            row.trigger_type = "two-leg".into();
        }
        row.orders = products
            .iter()
            .zip([990.0, 1150.0])
            .map(|(product, price)| {
                let mut leg = crate::tui::data::test_models::gtt_order();
                leg.exchange = exchange.into();
                leg.tradingsymbol = "INFY".into();
                leg.transaction_type = "SELL".into();
                leg.quantity = 50.0;
                leg.price = price;
                leg.product = (*product).into();
                leg
            })
            .collect();
        row
    }

    #[test]
    fn editing_a_gtt_trigger_keeps_its_product() {
        for (exchange, segment, product) in [
            ("NSE", "NSE", "MTF"),
            ("NSE", "NSE", "CNC"),
            ("NFO", "NFO-OPT", "NRML"),
            ("NFO", "NFO-OPT", "MIS"),
        ] {
            let mut app = test_app();
            app.instruments = Some(Arc::new(InstrumentStore::new(vec![master_inst(
                exchange, segment, "INFY", 1001,
            )])));
            app.open_gtt_modify(&sell_gtt(exchange, &[product]));
            let Some(Modal::Ticket(state)) = app.modals.last_mut() else {
                panic!("{exchange} {product}: the ticket opens");
            };
            state.trigger = "1010".into();
            assert!(!state.visible_fields().contains(&TicketField::Product));
            let confirm = build_confirm(state, Some(1100.0), 0).unwrap();
            assert!(matches!(
                confirm.action,
                PendingAction::ModifyGtt { trigger_id: 42, .. }
            ));
            let (_, _, orders) = gtt_wire_form(&confirm.action);
            assert_eq!(orders[0]["product"], product, "{exchange}");
        }
    }

    #[test]
    fn a_gtt_with_products_the_ticket_cannot_hold_is_not_opened() {
        for product in ["CO", ""] {
            let mut app = test_app();
            app.instruments = Some(Arc::new(InstrumentStore::new(vec![master_inst(
                "NSE", "NSE", "INFY", 1001,
            )])));
            app.open_gtt_modify(&sell_gtt("NSE", &[product]));
            assert!(app.modals.is_empty(), "{product:?}");
            assert!(
                app.toasts()
                    .iter()
                    .any(|toast| toast.text.contains("modify it on Dhan Web")),
                "{product:?}"
            );
        }
    }

    #[test]
    fn a_gtt_that_places_a_market_order_is_not_turned_into_a_limit_one() {
        let mut app = test_app();
        app.instruments = Some(Arc::new(InstrumentStore::new(vec![master_inst(
            "NSE", "NSE", "INFY", 1001,
        )])));
        let mut gtt = sell_gtt("NSE", &["CNC"]);
        gtt.orders[0].order_type = "MARKET".into();
        gtt.orders[0].price = 0.0;
        app.open_gtt_modify(&gtt);
        assert!(app.modals.is_empty());
        let text = &app.toasts().back().unwrap().text;
        assert!(
            text.contains("MARKET") && text.contains("Dhan's app"),
            "{text}"
        );
    }

    fn review_stop(app: &mut App, modify: Option<i64>) {
        app.instruments = Some(Arc::new(InstrumentStore::new(vec![master_inst(
            "NSE", "NSE", "INFY", 408_065,
        )])));
        app.on_ws(TickerEvent::Connected);
        app.open_gtt_ticket(
            Side::Sell,
            "NSE".into(),
            "INFY".into(),
            408_065,
            10,
            Some("CNC"),
            Some(1445.0),
            Some(1450.0),
            modify,
        );
        app.on_ws(TickerEvent::Ticks(vec![ltp_tick(408_065, 1500.0)]));
        app.press(KeyCode::Enter);
        render(app, W, H);
    }

    #[tokio::test]
    async fn gtt_sends_the_price_at_confirmation_for_both_create_and_modify() {
        use httpmock::Method::{POST, PUT};
        for (id, method, path) in [
            (None, POST, "/gtt/triggers"),
            (Some(42), PUT, "/gtt/triggers/42"),
        ] {
            let server = httpmock::MockServer::start_async().await;
            let condition = serde_json::json!({
                "exchange": "NSE", "tradingsymbol": "INFY",
                "last_price": 1490.0, "trigger_values": [1450.0],
            });
            let orders = serde_json::json!([{
                "exchange": "NSE", "tradingsymbol": "INFY", "transaction_type": "SELL",
                "order_type": "LIMIT", "price": 1445.0, "product": "CNC", "quantity": 10,
            }]);
            let write = server
                .mock_async(|when, then| {
                    when.method(method)
                        .path(path)
                        .form_urlencoded_tuple("type", "single")
                        .form_urlencoded_tuple("condition", condition.to_string())
                        .form_urlencoded_tuple("orders", orders.to_string());
                    then.json_body(
                        serde_json::json!({"status":"success","data":{"trigger_id":42}}),
                    );
                })
                .await;
            let (mut app, mut events) = mock_app(&server);
            review_stop(&mut app, id);
            app.on_ws(TickerEvent::Ticks(vec![
                ltp_tick(408_065, 1490.0),
                ltp_tick(123, 999.0),
            ]));
            if id.is_some() {
                let yes = region_of(&app, |action| action == ui::HitAction::Key(char_key('y')));
                click(&mut app, W, H, yes.rect.x, yes.rect.y);
            } else {
                app.press(KeyCode::Enter);
            }
            assert!(app.pending_action);
            let reply = tokio::time::timeout(Duration::from_secs(5), events.recv())
                .await
                .expect("GTT reply");
            write.assert_calls_async(1).await;
            match (id, reply) {
                (None, Some(AppEvent::Data(DataEvent::GttPlaced(Ok(id)))))
                | (Some(_), Some(AppEvent::Data(DataEvent::GttModified(Ok(id))))) => {
                    assert_eq!(id, "42");
                }
                other => panic!("unexpected reply: {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn gtt_reopens_the_ticket_if_the_price_reaches_or_passes_the_trigger() {
        let server = httpmock::MockServer::start_async().await;
        for price in [1450.0, 1430.0] {
            let (mut app, _events) = mock_app(&server);
            review_stop(&mut app, Some(42));
            app.on_ws(TickerEvent::Ticks(vec![ltp_tick(408_065, price)]));
            app.press(KeyCode::Char('y'));
            assert!(!app.pending_action);
            let ticket = open_ticket_state(&app);
            assert_eq!(
                (
                    ticket.qty.as_str(),
                    ticket.price.as_str(),
                    ticket.trigger.as_str()
                ),
                ("10", "1445.00", "1450.00")
            );
            let text = screen(&app, 80, 16);
            assert!(text.contains("reached or crossed"), "{text}");

            app.press(KeyCode::Enter);
            let text = screen(&app, 80, 24);
            if price < 1450.0 {
                assert!(text.contains("Product  CNC | LTP 1430"), "{text}");
            } else {
                assert!(matches!(app.modals.last(), Some(Modal::Ticket(_))));
                assert!(
                    text.contains("! trigger cannot equal the LTP (1450)"),
                    "{text}"
                );
            }
        }
    }

    #[tokio::test]
    async fn gtt_after_a_fatal_close_says_why_not_try_again() {
        let server = httpmock::MockServer::start_async().await;
        let (mut app, _events) = mock_app(&server);
        review_stop(&mut app, None);
        app.on_ws(TickerEvent::Closed(
            teji_client::CloseReason::HandshakeRejected("endpoint refused".to_string()),
        ));
        app.toasts.clear();
        app.press(KeyCode::Enter);
        assert!(!app.pending_action);
        assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));
        assert_eq!(app.toasts().back().unwrap().text, "endpoint refused");

        app.press(KeyCode::Esc);
        app.toasts.clear();
        app.press(KeyCode::Enter);
        assert_eq!(open_ticket_state(&app).issue, None);
        assert_eq!(app.toasts().back().unwrap().text, "endpoint refused");
    }

    fn oco_with_uneven_legs() -> Gtt {
        let mut row = crate::tui::data::test_models::gtt();
        row.id = 200_001;
        row.trigger_type = "two-leg".into();
        row.status = "active".into();
        row.condition = {
            let mut row = crate::tui::data::test_models::gtt_condition();
            row.exchange = "NSE".into();
            row.tradingsymbol = "INFY".into();
            row.trigger_values = vec![1000.0, 1150.0];
            row.last_price = 1100.0;
            row.trailing_points = Vec::new();
            row
        };
        let leg = |quantity: f64, price: f64| {
            let mut row = crate::tui::data::test_models::gtt_order();
            row.transaction_type = "SELL".into();
            row.quantity = quantity;
            row.price = price;
            row.product = "CNC".into();
            row
        };
        row.orders = vec![leg(100.0, 995.0), leg(50.0, 1155.0)];
        row
    }

    #[test]
    fn bse_gtt_modify_preserves_mtf() {
        let mut app = test_app();
        app.instruments = Some(Arc::new(InstrumentStore::new(vec![master_inst(
            "BSE", "BSE", "INFY", 1001,
        )])));
        let mut trigger = oco_with_uneven_legs();
        trigger.trigger_type = "single".into();
        trigger.condition.exchange = "BSE".into();
        trigger.condition.trigger_values.truncate(1);
        trigger.orders.truncate(1);
        trigger.orders[0].product = "MTF".into();

        app.open_gtt_modify(&trigger);
        let Some(Modal::Ticket(state)) = app.modals.last_mut() else {
            panic!("expected modify ticket");
        };
        assert_eq!(crate::tui::app::PRODUCTS[state.product], "MTF");
        state.trigger = "1010".into();

        app.on_ws(TickerEvent::Connected);
        app.on_ws(TickerEvent::Ticks(vec![ltp_tick(1001, 1100.0)]));
        app.press(KeyCode::Enter);
        let text = screen(&app, W, H);
        assert!(text.contains("Product  MTF"), "{text}");
        let Some(Modal::Confirm(confirm)) = app.modals.last() else {
            panic!("expected GTT review");
        };
        assert!(matches!(confirm.action, PendingAction::ModifyGtt { .. }));
        let (kind, condition, orders) = gtt_wire_form(&confirm.action);
        assert_eq!(kind, "single");
        assert_eq!(condition["trigger_values"][0], 1010.0);
        assert_eq!(orders[0]["product"], "MTF");
    }

    #[test]
    fn oco_delete_confirmation_names_both_legs() {
        let mut app = test_app();
        app.gtts = Some(vec![oco_with_uneven_legs()]);
        app.gtts_gen += 1;
        app.key_gtt(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Char('x'),
        ));
        let Some(Modal::Confirm(confirm)) = app.modals.last() else {
            panic!("expected delete confirmation");
        };
        let order = &confirm.lines.iter().find(|(k, _)| k == "Order").unwrap().1;
        assert_eq!(order, "SELL 100 @ 995 / SELL 50 @ 1155");
    }

    #[test]
    fn simplification_regression_exact_gtt_symbol_survives_normalized_aliases() {
        let mut app = crate::tui::app::test_support::test_app();
        let mut rows = (0..11)
            .map(|token| master_inst("NSE", "NSE", "NIFTY50", token))
            .collect::<Vec<_>>();
        rows.push(master_inst("NSE", "NSE", "NIFTY 50", 256_265));
        app.instruments = Some(Arc::new(InstrumentStore::new(rows)));
        assert_eq!(app.resolve_token("NSE", "NIFTY 50"), 256_265);
        assert_eq!(app.resolve_token("BSE", "NIFTY 50"), 0);
    }

    fn marking_app() -> App {
        let mut app = test_app();
        app.set_workspace(crate::tui::workspace::Preset::Orders);
        app.focus_pane_for_test(crate::tui::workspace::PaneId::OrdersGtt);
        app.on_data(DataEvent::Gtts(Ok(vec![
            gtt(11, "2026-07-22 10:00:00", "active", "INFY", "single"),
            gtt(12, "2026-07-21 10:00:00", "triggered", "TCS", "single"),
            gtt(13, "2026-07-20 10:00:00", "active", "SBIN", "two-leg"),
        ])));
        app
    }

    fn ctrl_a() -> KeyEvent {
        KeyEvent::new(KeyCode::Char('a'), crossterm::event::KeyModifiers::CONTROL)
    }

    #[test]
    fn marked_gtts_are_deleted_together_after_one_review() {
        let mut app = marking_app();
        app.on_key(char_key(' '));
        app.on_key(char_key('j'));
        app.on_key(char_key('j'));
        app.on_key(char_key(' '));
        assert!(app.is_gtt_marked(11) && app.is_gtt_marked(13));
        assert!(!app.is_gtt_marked(12));

        app.on_key(char_key('x'));
        let Some(Modal::Confirm(confirm)) = app.modals.pop() else {
            panic!("x with marks reviews the batch");
        };
        assert_eq!(confirm.title, "Delete 2 GTTs");
        assert_eq!(
            confirm.lines,
            vec![
                ("GTTs".to_string(), "2".to_string()),
                ("GTT".to_string(), "11 · NSE:INFY · active".to_string()),
                ("GTT".to_string(), "13 · NSE:SBIN · active".to_string()),
            ]
        );
        assert!(matches!(
            confirm.action,
            PendingAction::DeleteGtts { ref trigger_ids } if *trigger_ids == [11, 13]
        ));
    }

    #[test]
    fn ctrl_a_marks_every_gtt_and_then_clears_them() {
        let mut app = marking_app();
        app.on_key(ctrl_a());
        assert!([11, 12, 13].iter().all(|id| app.is_gtt_marked(*id)));
        app.on_key(ctrl_a());
        assert!(![11, 12, 13].iter().any(|id| app.is_gtt_marked(*id)));
        app.on_key(char_key('x'));
        let Some(Modal::Confirm(confirm)) = app.modals.pop() else {
            panic!("x without marks deletes the selected GTT");
        };
        assert!(matches!(
            confirm.action,
            PendingAction::DeleteGtt { trigger_id: 11 }
        ));
    }

    #[test]
    fn a_gtt_that_leaves_the_list_leaves_the_batch() {
        let mut app = marking_app();
        app.on_key(ctrl_a());
        app.on_data(DataEvent::Gtts(Ok(vec![gtt(
            13,
            "2026-07-20 10:00:00",
            "active",
            "SBIN",
            "two-leg",
        )])));
        assert!(!app.is_gtt_marked(11) && !app.is_gtt_marked(12));
        app.on_key(char_key('x'));
        let Some(Modal::Confirm(confirm)) = app.modals.pop() else {
            panic!("the remaining mark is reviewed");
        };
        assert!(matches!(
            confirm.action,
            PendingAction::DeleteGtts { ref trigger_ids } if *trigger_ids == [13]
        ));
        assert_eq!(confirm.title, "Delete 1 GTT");
    }

    #[test]
    fn marked_gtts_are_not_deleted_while_trading_is_disabled() {
        let mut app = marking_app();
        app.on_key(ctrl_a());
        app.ws_fatal = Some("access token expired".to_string());
        app.on_key(char_key('x'));
        assert!(app.modals.is_empty());
    }

    #[test]
    fn the_checkbox_column_appears_once_a_gtt_is_marked() {
        let mut app = marking_app();
        let before = screen(&app, W, H);
        assert!(!before.contains("SEL"), "{before}");
        app.on_key(char_key(' '));
        let after = screen(&app, W, H);
        assert!(after.contains("SEL"), "{after}");
        assert!(after.contains("[x]") && after.contains("[ ]"), "{after}");
    }

    #[tokio::test]
    async fn a_partly_failed_gtt_batch_is_reported_as_an_error() {
        let mut app = marking_app();
        app.on_data(DataEvent::GttsDeleted(crate::tui::data::BatchResult {
            done: vec![11],
            failures: vec![(12, "Trigger not found".into())],
        }));
        let toast = app.toasts().back().expect("a toast");
        assert_eq!(
            toast.text,
            "1 GTT deleted; 1 failed: 12 (Trigger not found)"
        );
        assert_eq!(toast.level, crate::tui::app::ToastLevel::Error);
    }
}
