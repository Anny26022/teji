#[cfg(test)]
use super::ChartTarget;
use super::panes::alerts::alert_key;
use super::panes::gtt::gtt_key;
use super::panes::holdings::holding_key;
use super::panes::orders::order_key;
use super::panes::positions::position_key;
use super::{App, Book, ToastLevel};
use crate::tui::data;
#[cfg(test)]
use crate::tui::pane_state::ChartBinding;
use crate::tui::workspace::PaneId;
use std::time::{Duration, Instant};

const CIRCUITS_TTL: Duration = Duration::from_mins(5);

impl App {
    pub(in crate::tui::app) fn expire_circuits(&mut self) {
        self.circuits_expired_at = Instant::now();
        self.circuits_stale.extend(self.circuits.keys());
    }

    /// Asks for the circuit limits of the open list in one request. The timer
    /// picks up rows that have to wait.
    pub(in crate::tui::app) fn ensure_circuits(&mut self) {
        if self.circuits_expired_at.elapsed() >= CIRCUITS_TTL {
            self.expire_circuits();
        }
        // Dhan allows one quote request a second. After a failure, wait longer each time.
        let wait = Duration::from_secs(match self.circuit_failures {
            0 => 1,
            failures => 2 * 5_u64.pow((failures - 1).min(3)),
        });
        if self.ws_state.has_no_prices()
            || !self.pane_on_screen(PaneId::TradingDepth)
            || self.circuits_at.is_some_and(|at| at.elapsed() < wait)
        {
            return;
        }
        let mut tokens: Vec<_> = self
            .watch_pane
            .rows(&self.watch)
            .iter()
            .filter(|row| !row.is_index() && row.instrument_token != 0)
            .map(|row| row.instrument_token)
            .filter(|token| {
                (!self.circuits.contains_key(token) || self.circuits_stale.contains(token))
                    && !self.circuits_inflight.contains(token)
            })
            .collect();
        tokens.sort_unstable();
        tokens.dedup();
        tokens.truncate(data::MAX_QUOTES);
        if tokens.is_empty() {
            return;
        }
        self.circuits_at = Some(Instant::now());
        self.circuits_inflight.extend(&tokens);
        data::spawn_fetch_circuits(self.client.clone(), self.events_tx.clone(), tokens);
    }

    pub(in crate::tui::app) fn on_circuits(
        &mut self,
        tokens: &[u32],
        result: Result<data::CircuitLimits, String>,
    ) {
        for token in tokens {
            self.circuits_inflight.remove(token);
        }
        match result {
            Ok(limits) => {
                self.circuit_failures = 0;
                self.circuits_stale.retain(|token| !tokens.contains(token));
                // A row the reply left out has no limits.
                self.circuits.extend(
                    tokens
                        .iter()
                        .map(|token| (*token, limits.get(token).copied())),
                );
            }
            Err(err) => {
                self.circuit_failures += 1;
                self.circuits_at = Some(Instant::now());
                self.handle_data_error(err);
            }
        }
    }

    #[cfg(test)]
    pub fn link_target(&self, source: PaneId) -> Option<ChartTarget> {
        self.resolve_chart_binding(ChartBinding::SelectionOf(source))
    }

    pub fn pane_row(&self, pane: PaneId) -> usize {
        match pane {
            PaneId::TradingWatch => self.watch_pane.display_row(&self.watch),
            PaneId::TradingOrders | PaneId::OrdersBook => {
                let order = self.orders_order_in(pane);
                let orders = self.orders.as_deref().unwrap_or_default();
                self.orders_pane_of(pane).map_or(0, |instance| {
                    instance
                        .list
                        .display_row(&order, |i| orders.get(i).map(order_key))
                })
            }
            PaneId::PortfolioPositions => {
                let order = self.positions_order_in(pane);
                let net = self.positions_net();
                self.books
                    .portfolio_positions
                    .display_row(&order, |i| net.get(i).map(position_key))
            }
            PaneId::PortfolioHoldings => {
                let order = self.holdings_order_in(pane);
                let holdings = self.holdings.as_deref().unwrap_or_default();
                self.books
                    .portfolio_holdings
                    .display_row(&order, |i| holdings.get(i).map(holding_key))
            }
            PaneId::OverviewPositions => self.overview_positions_row(),
            PaneId::OverviewHoldings => {
                self.overview_holdings_row(&self.overview_holdings_display_order())
            }
            PaneId::DerivativesChain => self.derivatives_chain.display_row(),
            PaneId::OrdersGtt => self.gtts_display_row(&self.gtts_display_order()),
            PaneId::OrdersAlerts => self.alerts_display_row(&self.alerts_display_order()),
            PaneId::Trades => self.statement_pane.display_row(self.statement_rows()),
            PaneId::OverviewIndices
            | PaneId::OverviewMovers
            | PaneId::TradingChart
            | PaneId::TradingDepth
            | PaneId::PortfolioFunds
            | PaneId::DerivativesChart
            | PaneId::DerivativesLeg => 0,
        }
    }

    pub(in crate::tui::app) fn links_read(&self, source: PaneId) -> bool {
        self.workspaces
            .panes(self.workspace)
            .iter()
            .any(|pane| match pane {
                PaneId::TradingDepth => source == PaneId::TradingWatch,
                _ if pane.is_chart() => self
                    .chart_of(*pane)
                    .is_some_and(|chart| chart.binding().source() == Some(source)),
                _ => false,
            })
    }

    pub(in crate::tui::app) fn reconcile_book(&mut self, book: Book) {
        match book {
            Book::Positions => {
                let portfolio = self.positions_order_in(PaneId::PortfolioPositions);
                let natural = self.natural_positions_order();
                let net = self
                    .positions
                    .as_ref()
                    .map(|positions| positions.net.as_slice())
                    .unwrap_or_default();
                self.books
                    .portfolio_positions
                    .reconcile(&portfolio, |i| net.get(i).map(position_key));
                self.books
                    .overview_positions
                    .reconcile(&natural, |i| net.get(i).map(position_key));
            }
            Book::Orders => {
                let order = self.orders_order_in(PaneId::OrdersBook);
                let trading = self.orders_order_in(PaneId::TradingOrders);
                let orders = self.orders.as_deref().unwrap_or_default();
                self.books
                    .orders
                    .reconcile(&order, |i| orders.get(i).map(order_key));
                self.books
                    .trading_orders
                    .reconcile(&trading, |i| orders.get(i).map(order_key));
            }
            Book::Holdings => {
                let portfolio = self.holdings_order_in(PaneId::PortfolioHoldings);
                let overview = self.overview_holdings_display_order();
                let holdings = self.holdings.as_deref().unwrap_or_default();
                self.books
                    .portfolio_holdings
                    .reconcile(&portfolio, |i| holdings.get(i).map(holding_key));
                self.books
                    .overview_holdings
                    .reconcile(&overview, |i| holdings.get(i).map(holding_key));
            }
            Book::Gtt => {
                let order = self.gtts_display_order();
                let gtts = self.gtts.as_deref().unwrap_or_default();
                self.books
                    .gtt
                    .reconcile(&order, |i| gtts.get(i).map(gtt_key));
            }
            Book::Alerts => {
                let order = self.alerts_display_order();
                let alerts = self.alerts.as_deref().unwrap_or_default();
                self.books
                    .alerts
                    .reconcile(&order, |i| alerts.get(i).map(alert_key));
            }
        }
    }

    pub(in crate::tui::app) fn reconcile_watch(&mut self) {
        self.watch_pane.reconcile(&self.watch);
    }

    pub(in crate::tui::app) fn reconcile_statement(&mut self) {
        let rows = self.statement_rows();
        self.statement_pane.reconcile(rows);
    }

    pub(in crate::tui::app) fn refresh_active(&mut self) {
        let client = self.client.clone();
        let tx = self.events_tx.clone();

        match self.focused_pane() {
            PaneId::TradingWatch => {
                self.expire_circuits();
                self.reload_catalog();

                if !self.reload_watch_detail()
                    && let Some(pending) = self.watch.pending()
                {
                    self.toast(
                        ToastLevel::Info,
                        format!("still {pending}, the rows re-read when it lands"),
                    );
                }
            }

            PaneId::OverviewPositions
            | PaneId::OverviewHoldings
            | PaneId::OverviewIndices
            | PaneId::OverviewMovers => {
                data::spawn_refresh_positions(client.clone(), tx.clone());
                data::spawn_refresh_holdings(client.clone(), tx.clone());
                data::spawn_refresh_orders(client.clone(), tx.clone());

                self.refresh_movers();
            }
            PaneId::PortfolioPositions => {
                data::spawn_refresh_positions(client.clone(), tx.clone());
            }
            PaneId::TradingOrders | PaneId::OrdersBook => {
                data::spawn_refresh_orders(client.clone(), tx.clone());
            }
            PaneId::PortfolioHoldings | PaneId::PortfolioFunds => {
                data::spawn_refresh_holdings(client.clone(), tx.clone());
            }
            PaneId::Trades => self.refresh_statement(),
            PaneId::OrdersGtt => data::spawn_refresh_gtts(client.clone(), tx.clone()),

            PaneId::OrdersAlerts => {
                data::spawn_refresh_alerts(
                    client.clone(),
                    tx.clone(),
                    self.alert_fetch_requests.clone(),
                );
            }

            PaneId::DerivativesChain
            | PaneId::DerivativesChart
            | PaneId::DerivativesLeg
            | PaneId::TradingChart => {}
            PaneId::TradingDepth => self.expire_circuits(),
        }
        data::spawn_refresh_margins(client, tx);
        self.toast(ToastLevel::Info, "refreshing…");
    }
}

#[cfg(test)]
mod tests {
    use super::super::App;
    use super::super::panes::positions::tests::positions_book_app;
    use super::super::test_support::{char_key, mock_app, position};
    use super::CIRCUITS_TTL;
    use crate::tui::data::DataEvent;
    use crate::tui::event::AppEvent;

    use crate::tui::marketwatch::WatchItem;
    use crate::tui::workspace::{PaneId, Preset};
    use std::time::{Duration, Instant};
    use teji_client::ticker::TickerEvent;
    use tokio::sync::mpsc;

    #[test]
    fn a_refresh_keeps_each_order_books_own_record() {
        use super::super::test_support::sample_order;
        let order = |id: &str, ts: &str| {
            let mut order = sample_order("OPEN");
            order.order_id = id.to_string();
            order.order_timestamp = ts.replace(' ', "T").parse().expect("timestamp");
            order
        };
        let mut app = positions_book_app();
        app.on_data(DataEvent::Orders(Ok(vec![
            order("A", "2026-09-25 09:15:00"),
            order("B", "2026-09-25 09:16:00"),
            order("C", "2026-09-25 09:17:00"),
        ])));
        app.set_workspace(Preset::Orders);
        app.set_selection_in(PaneId::OrdersBook, 0);
        app.set_selection_in(PaneId::TradingOrders, 2);
        let chosen = |app: &App, pane| {
            app.selected_order_in(pane)
                .map(|order| order.order_id.clone())
        };
        let (book, trading) = (
            chosen(&app, PaneId::OrdersBook),
            chosen(&app, PaneId::TradingOrders),
        );
        assert_ne!(book, trading, "two cursors on two records");

        app.on_data(DataEvent::Orders(Ok(vec![
            order("D", "2026-09-25 09:18:00"),
            order("C", "2026-09-25 09:17:00"),
            order("B", "2026-09-25 09:16:00"),
            order("A", "2026-09-25 09:15:00"),
        ])));
        assert_eq!(chosen(&app, PaneId::OrdersBook), book);
        assert_eq!(chosen(&app, PaneId::TradingOrders), trading);
    }

    #[test]
    fn a_refresh_keeps_the_selected_record_not_its_row() {
        let mut app = positions_book_app();

        app.set_selection(2);
        assert_eq!(
            app.selected_position_in(PaneId::PortfolioPositions)
                .map(|p| p.tradingsymbol.clone()),
            Some("BBB".to_string())
        );

        app.on_data(DataEvent::Positions(Ok({
            let mut row = crate::tui::data::test_models::positions();
            row.net = vec![
                position("AAA", 1, 10, 100.0, 100.0, 100.0),
                position("BBB", 2, 10, 900.0, 100.0, 100.0),
                position("CCC", 3, 10, 300.0, 100.0, 100.0),
            ];
            row
        })));
        assert_eq!(
            app.pane_row(PaneId::PortfolioPositions),
            0,
            "BBB moved to the top"
        );
        assert_eq!(
            app.selected_position_in(PaneId::PortfolioPositions)
                .map(|p| p.tradingsymbol.clone()),
            Some("BBB".to_string()),
            "the record, not row 2"
        );
    }

    #[test]
    fn a_vanished_record_clears_the_action_selection() {
        let mut app = positions_book_app();

        app.set_selection(0);
        assert_eq!(
            app.selected_position_in(PaneId::PortfolioPositions)
                .map(|p| p.tradingsymbol.clone()),
            Some("CCC".to_string())
        );

        app.on_data(DataEvent::Positions(Ok({
            let mut row = crate::tui::data::test_models::positions();
            row.net = vec![
                position("AAA", 1, 10, 100.0, 100.0, 100.0),
                position("BBB", 2, 10, -50.0, 100.0, 100.0),
            ];
            row
        })));
        assert_eq!(
            app.positions_order_in(PaneId::PortfolioPositions),
            vec![0, 1],
            "AAA, BBB"
        );
        assert!(
            app.selected_position_in(PaneId::PortfolioPositions)
                .is_none(),
            "the pane must not adopt AAA just because it took the row"
        );
        app.on_key(char_key('s'));
        assert!(app.modals.is_empty(), "and no key may open a ticket for it");

        assert_eq!(app.pane_row(PaneId::PortfolioPositions), 0);
        app.on_key(char_key('s'));
        assert!(app.modals.is_empty(), "still nothing chosen");
        app.set_selection(0);
        assert_eq!(
            app.selected_position_in(PaneId::PortfolioPositions)
                .map(|p| p.tradingsymbol.clone()),
            Some("AAA".to_string()),
            "an explicit row choice brings the pane back"
        );
    }

    /// A Trading workspace with `count` watch rows, tokens from 1.
    fn trading_app(server: &httpmock::MockServer, count: u32) -> (App, mpsc::Receiver<AppEvent>) {
        let (mut app, events_rx) = mock_app(server);
        for token in 1..=count {
            app.watch.test_push(WatchItem {
                exchange: "NSE".into(),
                tradingsymbol: format!("ROW{token}"),
                instrument_token: token,
                ..WatchItem::default()
            });
        }
        app.set_workspace(Preset::Trading);
        app.focus_pane_for_test(PaneId::TradingWatch);
        (app, events_rx)
    }

    #[tokio::test]
    async fn browsing_a_watchlist_asks_for_circuit_limits_once() {
        let server = httpmock::MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(httpmock::Method::GET).path("/quote");
                then.status(200)
                    .json_body(serde_json::json!({"status": "success", "data": {}}));
            })
            .await;
        let (mut app, mut events_rx) = trading_app(&server, 20);

        app.sync_subscriptions();
        for _ in 1..20 {
            app.move_selection(1);
        }
        assert_eq!(app.pane_row(PaneId::TradingWatch), 19);

        drop(app);
        while events_rx.recv().await.is_some() {}
        mock.assert_calls_async(1).await;
    }

    /// Makes the last request or failure `seconds` old.
    fn let_circuits_wait_pass(app: &mut App, seconds: u64) {
        app.circuits_at = Some(
            Instant::now()
                .checked_sub(Duration::from_secs(seconds))
                .expect("the clock started earlier"),
        );
    }

    async fn deliver_circuits(app: &mut App, events_rx: &mut mpsc::Receiver<AppEvent>) {
        loop {
            let event = tokio::time::timeout(Duration::from_secs(5), events_rx.recv())
                .await
                .expect("circuit limits arrive within the deadline")
                .expect("the app holds a sender");
            if matches!(event, AppEvent::Data(DataEvent::Circuits { .. })) {
                app.on_event(event);
                return;
            }
        }
    }

    #[tokio::test]
    async fn failed_circuit_limits_are_asked_for_again_and_missing_ones_are_not() {
        let server = httpmock::MockServer::start_async().await;
        let busy = server
            .mock_async(|when, then| {
                when.method(httpmock::Method::GET).path("/quote");
                then.status(429).json_body(serde_json::json!({
                    "status": "error",
                    "message": "Too many requests",
                    "error_type": "NetworkException",
                }));
            })
            .await;
        let (mut app, mut events_rx) = trading_app(&server, 3);

        app.sync_subscriptions();
        deliver_circuits(&mut app, &mut events_rx).await;
        for (waited, wait) in [(1, 2), (9, 10)] {
            let_circuits_wait_pass(&mut app, waited);
            app.move_selection(1);
            assert!(app.circuits_inflight.is_empty(), "retried after {waited} s");
            let_circuits_wait_pass(&mut app, wait);
            app.on_event(AppEvent::Timer);
            deliver_circuits(&mut app, &mut events_rx).await;
        }
        busy.assert_calls_async(3).await;
        busy.delete_async().await;

        let quotes = server
            .mock_async(|when, then| {
                when.method(httpmock::Method::GET).path("/quote");
                then.status(200).json_body(serde_json::json!({
                    "status": "success",
                    "data": {
                        "1": {"instrument_token": 1, "lower_circuit_limit": 90.0, "upper_circuit_limit": 110.5},
                        "2": {"instrument_token": 2, "timestamp": null},
                    },
                }));
            })
            .await;
        let_circuits_wait_pass(&mut app, 50);
        app.on_event(AppEvent::Timer);
        deliver_circuits(&mut app, &mut events_rx).await;
        assert_eq!(app.circuits.get(&1), Some(&Some((90.0, 110.5))));
        assert_eq!(app.circuits.get(&2), Some(&None), "a row without limits");
        assert_eq!(app.circuits.get(&3), Some(&None), "not in the reply");

        let_circuits_wait_pass(&mut app, 60);
        app.on_event(AppEvent::Timer);
        assert!(
            app.circuits_inflight.is_empty(),
            "nothing is left to ask for"
        );
        quotes.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn circuit_limits_are_read_again_and_the_old_ones_stay_until_then() {
        let server = httpmock::MockServer::start_async().await;
        let quotes = server
            .mock_async(|when, then| {
                when.method(httpmock::Method::GET).path("/quote");
                then.status(200).json_body(serde_json::json!({
                    "status": "success",
                    "data": {"1": {"instrument_token": 1, "lower_circuit_limit": 80.0, "upper_circuit_limit": 120.0}},
                }));
            })
            .await;
        let (mut app, mut events_rx) = trading_app(&server, 1);
        app.sync_subscriptions();
        deliver_circuits(&mut app, &mut events_rx).await;

        let refresh = |app: &mut App| {
            app.focus_pane_for_test(PaneId::TradingDepth);
            app.on_key(char_key('r'));
        };
        let reconnect = |app: &mut App| app.on_event(AppEvent::Ws(TickerEvent::Connected));
        let wait = |app: &mut App| {
            app.circuits_expired_at = Instant::now().checked_sub(CIRCUITS_TTL).unwrap();
        };
        for (what, read_again) in [
            ("r", &refresh as &dyn Fn(&mut App)),
            ("a reconnect", &reconnect),
            ("5 minutes", &wait),
        ] {
            app.circuits.insert(1, Some((90.0, 110.0)));
            let_circuits_wait_pass(&mut app, 1);
            app.on_event(AppEvent::Timer);
            assert!(app.circuits_inflight.is_empty(), "asked before {what}");
            read_again(&mut app);
            app.on_event(AppEvent::Timer);
            assert_eq!(app.circuits.get(&1), Some(&Some((90.0, 110.0))), "{what}");
            deliver_circuits(&mut app, &mut events_rx).await;
            assert_eq!(app.circuits.get(&1), Some(&Some((80.0, 120.0))), "{what}");
        }
        quotes.assert_calls_async(4).await;
    }

    #[tokio::test]
    async fn a_long_list_asks_for_circuit_limits_1000_at_a_time() {
        let server = httpmock::MockServer::start_async().await;
        let (mut app, _events_rx) = trading_app(&server, 1_001);
        app.sync_subscriptions();
        app.on_event(AppEvent::Timer);
        assert_eq!(app.circuits_inflight.len(), 1_000);
        let_circuits_wait_pass(&mut app, 1);
        app.on_event(AppEvent::Timer);
        assert_eq!(app.circuits_inflight.len(), 1_001);
    }
}
