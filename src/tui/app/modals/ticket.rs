use super::super::panes::holdings::{holding_key, holding_sell_quantity};
use super::super::panes::positions::position_key;
use super::super::{App, Modal, PRODUCTS};
use super::ticket_seed::known_order_type;
use crate::tui::data;
use crate::tui::form::{ControlIntent, FormIssue};
use crate::tui::ticket::{
    ClosingRow, PendingAction, SeenOrder, TicketIssue, TicketKind, TicketState, build_confirm,
    gtt_terms, refresh_modify_quantity, require_above_fill,
};
use crossterm::event::{KeyCode, KeyEvent};

impl App {
    pub(in crate::tui::app) fn choice_intent(code: KeyCode) -> Option<ControlIntent> {
        match code {
            KeyCode::Left | KeyCode::Char('h') => Some(ControlIntent::Previous),
            KeyCode::Right | KeyCode::Char('l' | ' ') => Some(ControlIntent::Next),
            _ => None,
        }
    }

    pub(super) fn ticket_ltp(&self, ticket: &TicketState) -> Option<f64> {
        if ticket.is_gtt() && !self.ltp_is_live(ticket.instrument_token) {
            return None;
        }
        self.live_ltp(ticket.instrument_token)
    }

    /// Compares a ticket with the order it changes, or with what it closes, as
    /// the last refresh left them. Its entries come from there, so once that has
    /// moved the ticket has to be read again before it can be sent.
    pub(super) fn ticket_source_unchanged(&self, state: &mut TicketState) -> bool {
        let Err(issue) = self.check_ticket_source(state) else {
            return true;
        };
        state.show_issue(issue);
        state.viewport.mark_unread();
        false
    }

    fn check_ticket_source(&self, state: &mut TicketState) -> Result<(), TicketIssue> {
        self.check_modified_order(state)?;
        self.check_modified_gtt(state)?;
        require_above_fill(state)?;
        self.check_closed_row(state)
    }

    fn check_modified_order(&self, state: &mut TicketState) -> Result<(), TicketIssue> {
        let (Some(target), Some(orders)) = (&mut state.modify, &self.orders) else {
            return Ok(());
        };
        let Some(order) = orders
            .iter()
            .find(|order| order.order_id == target.order_id)
        else {
            return Err(FormIssue::general(
                "the order is not in the order book now. Review again after the next refresh",
            ));
        };
        if !data::order_is_open(order) {
            return Err(FormIssue::general(format!(
                "the order is {} now, so it cannot be modified",
                order.status
            )));
        }
        let now = SeenOrder::of(order);
        let terms = now.terms();
        let changed = terms != target.seen.terms();
        target.seen = now;
        if !changed {
            return Ok(());
        }
        target.order_type = known_order_type(order);
        Err(FormIssue::general(format!(
            "the order is {terms} now. Check your entries and review again"
        )))
    }

    fn check_modified_gtt(&self, state: &mut TicketState) -> Result<(), TicketIssue> {
        let (TicketKind::Gtt { modify: Some(id) }, Some(gtts)) = (&state.kind, &self.gtts) else {
            return Ok(());
        };
        let Some(gtt) = gtts.iter().find(|gtt| gtt.id == *id) else {
            return Err(FormIssue::general(
                "the GTT is not in the list now. Review again after the next refresh",
            ));
        };
        if gtt.status != "active" {
            return Err(FormIssue::general(format!(
                "the GTT is {} now, so it cannot be modified",
                gtt.status
            )));
        }
        let terms = gtt_terms(gtt);
        if state.seen_gtt.as_ref() == Some(&terms) {
            return Ok(());
        }
        state.seen_gtt = Some(terms.clone());
        Err(FormIssue::general(format!(
            "the GTT is {terms} now. Check your entries and review again"
        )))
    }

    fn check_closed_row(&self, state: &mut TicketState) -> Result<(), TicketIssue> {
        let side = state.side;
        let product = PRODUCTS[state.product];
        let Some(closing) = state
            .closing
            .as_mut()
            .filter(|closing| closing.side == side)
        else {
            return Ok(());
        };
        // Another product than the row's does not touch it.
        let (name, seen, now) = match &mut closing.row {
            ClosingRow::Position { key, quantity } if key.product == product => (
                "position",
                quantity,
                self.positions.as_ref().map(|positions| {
                    let row = positions.net.iter().find(|row| position_key(row) == *key);
                    row.map_or(0, |row| row.quantity)
                }),
            ),
            ClosingRow::Holding { key, free, mtf } if matches!(product, "CNC" | "MTF") => {
                let is_mtf = product == "MTF";
                let now = self.holdings.as_ref().map(|holdings| {
                    let row = holdings.iter().find(|row| holding_key(row) == *key);
                    row.map_or(0, |row| holding_sell_quantity(row, is_mtf))
                });
                ("holding", if is_mtf { mtf } else { free }, now)
            }
            _ => return Ok(()),
        };
        let before = *seen;
        let Some(now) = now.filter(|now| *now != before) else {
            return Ok(());
        };
        *seen = now;
        Err(FormIssue::general(format!(
            "the {name} went from {before} to {now}. Check the quantity and review again"
        )))
    }

    /// Shows new fills in the review of a modify that is open.
    pub(in crate::tui::app) fn refresh_modify_review(&mut self) {
        let [.., Modal::Ticket(ticket), Modal::Confirm(review)] = self.modals.as_mut_slice() else {
            return;
        };
        if let PendingAction::Modify { order_id, .. } = &review.action
            && let Some(target) = &mut ticket.modify
            && let Some(order) = self
                .orders
                .iter()
                .flatten()
                .find(|order| order.order_id == *order_id)
        {
            target.seen.filled = SeenOrder::of(order).filled;
            refresh_modify_quantity(review, &ticket.qty, target.seen.filled);
        }
    }

    pub(in crate::tui::app) fn key_ticket(&mut self, key: KeyEvent, mut state: Box<TicketState>) {
        match key.code {
            KeyCode::Esc => return,
            _ if state.viewport.unread() => {}
            KeyCode::Enter => {
                if state.is_gtt() && self.auth_expired() {
                    self.modals.push(Modal::Ticket(state));
                    return;
                }
                if !self.ticket_source_unchanged(&mut state) {
                    self.modals.push(Modal::Ticket(state));
                    return;
                }
                let ltp = self.ticket_ltp(&state);
                self.preview_seq = self.preview_seq.wrapping_add(1);
                let seq = self.preview_seq;
                match build_confirm(&state, ltp, seq) {
                    Ok(confirm) => {
                        state.issue = None;
                        if let Some(request) = confirm.preview_request.clone() {
                            data::spawn_margin_preview(
                                self.client.clone(),
                                self.events_tx.clone(),
                                seq,
                                request,
                            );
                        }
                        self.modals.push(Modal::Ticket(state));
                        self.modals.push(Modal::Confirm(Box::new(confirm)));
                    }
                    Err(issue) => {
                        state.show_issue(issue);
                        self.modals.push(Modal::Ticket(state));
                    }
                }
                return;
            }

            KeyCode::Tab => state.move_focus(1),
            KeyCode::BackTab => state.move_focus(-1),
            KeyCode::PageUp => state.viewport.page(-1),
            KeyCode::PageDown => state.viewport.page(1),
            KeyCode::Up | KeyCode::Down => {
                let dir: i8 = if key.code == KeyCode::Up { 1 } else { -1 };
                let ltp = self.live_ltp(state.instrument_token).unwrap_or(0.0);
                let field = state.focused();
                state.step(field, dir, ltp);
            }
            code => {
                let field = state.focused();
                match Self::choice_intent(code) {
                    Some(intent) if field.is_choice() => state.select(field, intent),
                    _ => state.edit(field, code),
                }
            }
        }
        self.modals.push(Modal::Ticket(state));
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::test_support::{
        H, W, char_key, char_key_code, edit_ticket, holding, listed_app, ltp_tick, master_inst,
        open_and_review, open_ticket_state, position, render, sample_order, screen,
        set_non_default_fields, test_app,
    };
    use super::super::super::{App, ExecItem, Modal, PRODUCTS, Side, segment_class};
    use crate::instruments::{OptionLeg, OptionRow};
    use crate::tui::data::{DataEvent, Order};
    use crate::tui::instruments::{InstrumentStore, OptionChain};
    use crate::tui::marketwatch::{State as WatchState, WatchItem};
    use crate::tui::ticket::{ModifyTarget, SeenOrder, TicketState, build_confirm, wire_form};
    use crate::tui::workspace::PaneId;
    use crossterm::event::KeyCode;
    use std::sync::Arc;
    use teji_client::OrderType;

    #[tokio::test]
    async fn ticket_prefs_written_only_on_confirm_not_on_esc() {
        let mut app = listed_app();
        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key_code(KeyCode::Esc));
        assert!(
            app.ticket_prefs.is_empty(),
            "Esc must never write ticket prefs"
        );

        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key_code(KeyCode::Char('y')));
        assert!(
            app.ticket_prefs.contains_key(&segment_class("NSE")),
            "y must write ticket prefs"
        );
    }

    #[tokio::test]
    async fn ticket_prefs_written_on_enter_confirm_too() {
        let mut app = listed_app();
        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key_code(KeyCode::Enter));
        assert!(app.ticket_prefs.contains_key(&segment_class("NSE")));
    }

    #[tokio::test]
    async fn ticket_prefs_restore_on_next_fresh_ticket_same_segment() {
        let mut app = listed_app();
        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key_code(KeyCode::Char('y')));

        app.pending_action = false;

        app.open_ticket(Side::Buy, "NSE".to_string(), "TCS".to_string(), 2, 0, None);
        let Some(Modal::Ticket(state)) = app.modals.last() else {
            panic!("expected a ticket modal");
        };
        assert_eq!(
            state.product,
            PRODUCTS.iter().position(|p| *p == "MIS").unwrap()
        );
        assert!(state.autoslice);
        assert_eq!(state.order_type, OrderType::Market);
        assert_eq!(state.validity, 1);
    }

    fn fno_app(remember: bool) -> App {
        let mut app = test_app();
        app.remember_fno_quantity = remember;
        let contract = |symbol: &str, name: &str, token: u32, lot_size: u32| {
            let mut row = master_inst("NFO", "NFO-FUT", symbol, token);
            row.name = name.into();
            row.lot_size = lot_size;
            row
        };
        app.instruments = Some(Arc::new(InstrumentStore::new(vec![
            contract("NIFTY26DECFUT", "NIFTY", 1, 65),
            contract("NIFTY27JANFUT", "NIFTY", 2, 65),
            contract("NIFTY27FEBFUT", "NIFTY", 3, 50),
            contract("BANKNIFTY26DECFUT", "BANKNIFTY", 4, 30),
            master_inst("NSE", "NSE", "INFY", 5),
        ])));
        app
    }

    fn send_quantity(app: &mut App, exchange: &str, symbol: &str, token: u32, qty: &str) {
        open_and_review(app, exchange, symbol, token, |state| {
            state.qty = qty.to_string();
            state.price = "100.00".to_string();
        });
        app.on_key(char_key_code(KeyCode::Char('y')));
        app.pending_action = false;
        assert!(app.modals.is_empty(), "{symbol} {qty} was not sent");
    }

    fn seeded(app: &mut App, exchange: &str, token: u32, qty: i64) -> String {
        app.open_ticket(
            Side::Buy,
            exchange.to_string(),
            "ANY".to_string(),
            token,
            qty,
            None,
        );
        let Some(Modal::Ticket(state)) = app.modals.pop() else {
            panic!("expected a ticket modal");
        };
        state.qty
    }

    #[tokio::test]
    async fn a_sent_fno_quantity_seeds_the_same_underlying_only() {
        let mut app = fno_app(true);
        send_quantity(&mut app, "NFO", "NIFTY26DECFUT", 1, "195");
        send_quantity(&mut app, "NSE", "INFY", 5, "40");

        assert_eq!(seeded(&mut app, "NFO", 2, 0), "195", "next expiry");
        assert_eq!(
            seeded(&mut app, "NFO", 3, 0),
            "50",
            "195 is not a lot of 50"
        );
        assert_eq!(seeded(&mut app, "NFO", 4, 0), "30", "another underlying");
        assert_eq!(seeded(&mut app, "NSE", 5, 0), "1", "equity is not kept");
    }

    #[tokio::test]
    async fn exits_neither_use_nor_replace_the_kept_fno_quantity() {
        let mut app = fno_app(true);
        send_quantity(&mut app, "NFO", "NIFTY26DECFUT", 1, "130");
        assert_eq!(seeded(&mut app, "NFO", 1, 650), "650");

        app.open_ticket(
            Side::Sell,
            "NFO".to_string(),
            "NIFTY26DECFUT".to_string(),
            1,
            650,
            Some("NRML"),
        );
        edit_ticket(&mut app, |state| state.price = "100.00".to_string());
        app.on_key(char_key_code(KeyCode::Enter));
        render(&app, W, H);
        app.on_key(char_key_code(KeyCode::Char('y')));
        app.pending_action = false;
        assert!(app.modals.is_empty(), "the exit was not sent");

        assert_eq!(seeded(&mut app, "NFO", 1, 0), "130");
    }

    #[tokio::test]
    async fn fno_quantity_is_kept_only_when_enabled_and_sent() {
        let mut app = fno_app(false);
        send_quantity(&mut app, "NFO", "NIFTY26DECFUT", 1, "195");
        assert_eq!(seeded(&mut app, "NFO", 1, 0), "65", "off by default");

        let mut app = fno_app(true);
        open_and_review(&mut app, "NFO", "NIFTY26DECFUT", 1, |state| {
            state.qty = "195".to_string();
            state.price = "100.00".to_string();
        });
        app.on_key(char_key_code(KeyCode::Esc));
        app.on_key(char_key_code(KeyCode::Esc));
        assert!(app.modals.is_empty());
        assert_eq!(seeded(&mut app, "NFO", 1, 0), "65", "Esc keeps nothing");
    }

    #[tokio::test]
    async fn ticket_prefs_equity_does_not_leak_to_fno() {
        let mut app = listed_app();
        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key_code(KeyCode::Char('y')));

        app.pending_action = false;

        app.open_ticket(
            Side::Buy,
            "NFO".to_string(),
            "NIFTY24JULFUT".to_string(),
            3,
            0,
            None,
        );
        let Some(Modal::Ticket(state)) = app.modals.last() else {
            panic!("expected a ticket modal");
        };
        assert_ne!(
            state.product,
            PRODUCTS.iter().position(|p| *p == "MIS").unwrap()
        );
        assert!(!state.autoslice);
        assert_eq!(state.order_type, OrderType::Limit);
        assert_eq!(state.validity, 0);
    }

    const STRIKES: [(&str, u32); 2] = [("NIFTY26DEC27000CE", 11), ("NIFTY26DEC27050CE", 12)];

    /// Both strikes in the master, the watchlist and the Option Chain.
    fn strikes_app() -> App {
        let mut app = test_app();
        app.remember_fno_quantity = true;
        app.instruments = Some(Arc::new(InstrumentStore::new(
            STRIKES
                .iter()
                .map(|&(symbol, token)| {
                    let mut row = master_inst("NFO", "NFO-OPT", symbol, token);
                    row.name = "NIFTY".into();
                    row.lot_size = 65;
                    row
                })
                .collect(),
        )));
        app.set_watch_for_test(WatchState::test_loaded(
            STRIKES
                .iter()
                .map(|&(symbol, token)| WatchItem {
                    tradingsymbol: symbol.into(),
                    exchange: "NFO".into(),
                    instrument_token: token,
                    ..Default::default()
                })
                .collect(),
        ));
        app.set_chain_for_test(OptionChain {
            underlying: "NIFTY".into(),
            exchange: "NFO".into(),
            expiries: vec!["2026-12-29".into()],
            expiry: Some("2026-12-29".into()),
            rows: STRIKES
                .iter()
                .zip([27000.0, 27050.0])
                .map(|(&(symbol, token), strike)| OptionRow {
                    strike,
                    call: Some(OptionLeg {
                        instrument_token: token,
                        tradingsymbol: symbol.into(),
                        exchange: "NFO".into(),
                        lot_size: 65,
                        tick_size: 0.05,
                    }),
                    put: None,
                })
                .collect(),
        });
        app
    }

    fn buy_from_watch(app: &mut App, strike: usize) {
        app.set_pane(PaneId::TradingWatch);
        app.watch_pane.select(strike, &app.watch);
        app.on_key(char_key('b'));
    }

    fn buy_from_chain(app: &mut App, strike: usize) {
        app.set_pane(PaneId::DerivativesChain);
        app.derivatives_chain.set_call_focus(true);
        app.derivatives_chain.select(strike);
        app.on_key(char_key('b'));
    }

    fn buy_from_palette(app: &mut App, strike: usize, qty: Option<u32>) {
        let instrument = app
            .instruments
            .as_ref()
            .and_then(|store| store.by_token(STRIKES[strike].1))
            .cloned()
            .expect("the strike is in the master");
        app.exec_palette(ExecItem::Order {
            side: Side::Buy,
            instrument,
            qty,
            price: None,
        });
    }

    fn product(label: &str) -> usize {
        PRODUCTS.iter().position(|p| *p == label).unwrap()
    }

    fn send_ticket(app: &mut App, mutate: impl FnOnce(&mut TicketState)) {
        edit_ticket(app, mutate);
        app.on_key(char_key_code(KeyCode::Enter));
        render(app, W, H);
        app.on_key(char_key('y'));
        assert!(app.pending_action, "the order was not sent");
        app.pending_action = false;
    }

    fn mis_market(state: &mut TicketState) {
        state.product = product("MIS");
        state.order_type = OrderType::Market;
    }

    fn fields(app: &App) -> (&str, &str, OrderType, &str) {
        let state = open_ticket_state(app);
        (
            state.tradingsymbol.as_str(),
            PRODUCTS[state.product],
            state.order_type,
            state.qty.as_str(),
        )
    }

    #[tokio::test]
    async fn the_next_strike_reuses_what_was_sent() {
        type Open = fn(&mut App, usize);
        let openers: [(&str, Open); 3] = [
            ("Watch", buy_from_watch),
            ("Option Chain", buy_from_chain),
            ("palette", |app, strike| buy_from_palette(app, strike, None)),
        ];
        for (name, open) in openers {
            let mut app = strikes_app();
            open(&mut app, 0);
            send_ticket(&mut app, |state| {
                mis_market(state);
                state.qty = "195".to_string();
            });
            open(&mut app, 1);
            assert_eq!(
                fields(&app),
                ("NIFTY26DEC27050CE", "MIS", OrderType::Market, "195"),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn a_quantity_typed_in_the_palette_is_used_and_then_reused() {
        let mut app = strikes_app();
        buy_from_watch(&mut app, 0);
        send_ticket(&mut app, |state| {
            mis_market(state);
            state.qty = "195".to_string();
        });
        buy_from_palette(&mut app, 0, Some(130));
        assert_eq!(open_ticket_state(&app).qty, "130");
        send_ticket(&mut app, |_| {});
        buy_from_watch(&mut app, 1);
        assert_eq!(open_ticket_state(&app).qty, "130");
    }

    #[tokio::test]
    async fn a_cnc_default_product_opens_the_option_chain_with_nrml() {
        let mut app = strikes_app();
        app.default_product = Some(product("CNC"));
        buy_from_chain(&mut app, 0);
        assert_eq!(PRODUCTS[open_ticket_state(&app).product], "NRML");
    }

    #[tokio::test]
    async fn default_product_applies_to_the_option_chain_until_an_order_is_sent() {
        let mut app = strikes_app();
        buy_from_chain(&mut app, 0);
        assert_eq!(PRODUCTS[open_ticket_state(&app).product], "NRML");
        app.modals.clear();

        app.default_product = Some(product("MIS"));
        buy_from_chain(&mut app, 0);
        assert_eq!(PRODUCTS[open_ticket_state(&app).product], "MIS");
        send_ticket(&mut app, |state| {
            state.product = product("NRML");
            state.order_type = OrderType::Market;
        });
        buy_from_chain(&mut app, 1);
        assert_eq!(PRODUCTS[open_ticket_state(&app).product], "NRML");
    }

    #[tokio::test]
    async fn position_tickets_keep_the_position_product_over_the_sent_one() {
        for key in ['b', 's', 'x'] {
            let mut app = strikes_app();
            buy_from_chain(&mut app, 0);
            send_ticket(&mut app, mis_market);
            app.on_data(DataEvent::Positions(Ok({
                let mut book = crate::tui::data::test_models::positions();
                let mut row = position(STRIKES[0].0, STRIKES[0].1, 650, 0.0, 100.0, 100.0);
                row.exchange = "NFO".into();
                row.product = "NRML".into();
                book.net = vec![row];
                book
            })));
            app.set_pane(PaneId::PortfolioPositions);
            app.on_key(char_key(key));
            let state = open_ticket_state(&app);
            assert_eq!(PRODUCTS[state.product], "NRML", "{key}");
            assert_eq!(state.qty, "650", "{key}");
        }
    }

    #[tokio::test]
    async fn a_holding_sells_as_cnc_after_an_mis_order() {
        let mut app = listed_app();
        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key('y'));
        app.pending_action = false;
        app.holdings = Some(vec![holding("INFY", 1, 100.0, 110.0, 100.0, 7)]);
        app.set_pane(PaneId::PortfolioHoldings);
        app.on_key(char_key('s'));
        let state = open_ticket_state(&app);
        assert_eq!(PRODUCTS[state.product], "CNC");
        assert_eq!(state.qty, "7");
    }

    fn hold(app: &mut App, quantity: i64) {
        app.on_data(DataEvent::Positions(Ok({
            let mut row = crate::tui::data::test_models::positions();
            row.net = vec![position("INFY", 1, quantity, 0.0, 100.0, 100.0)];
            row
        })));
    }

    fn exit_ticket(quantity: i64) -> App {
        let mut app = listed_app();
        hold(&mut app, quantity);
        app.set_pane(PaneId::PortfolioPositions);
        app.set_selection(0);
        app.on_key(char_key('x'));
        edit_ticket(&mut app, |state| state.price = "100".to_string());
        app
    }

    fn enter(app: &mut App) {
        render(app, W, H);
        app.on_key(char_key_code(KeyCode::Enter));
    }

    /// The message on the open ticket, or `None` when a review is on top.
    fn ticket_issue(app: &App) -> Option<String> {
        match app.modals.last() {
            Some(Modal::Ticket(state)) => state.issue.as_ref().map(|issue| issue.message.clone()),
            _ => None,
        }
    }

    #[tokio::test]
    async fn a_gtt_changed_elsewhere_is_reviewed_again_before_it_is_modified() {
        let gtt = |status: &str, trigger: f64, price: f64| {
            let mut gtt = crate::tui::data::test_models::gtt();
            gtt.status = status.into();
            gtt.condition.trigger_values = vec![trigger];
            gtt.condition.instrument_token = Some(1);
            gtt.orders.truncate(1);
            gtt.orders[0].quantity = 1.0;
            gtt.orders[0].price = price;
            gtt
        };
        let reviewed = || {
            let mut app = listed_app();
            app.on_data(DataEvent::Gtts(Ok(vec![gtt("active", 90.0, 89.0)])));
            app.open_gtt_modify(&gtt("active", 90.0, 89.0));
            edit_ticket(&mut app, |state| state.qty = "2".to_string());
            enter(&mut app);
            assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));
            app
        };

        let mut app = reviewed();
        app.on_data(DataEvent::Gtts(Ok(vec![gtt("active", 90.0, 89.0)])));
        enter(&mut app);
        assert!(app.pending_action, "an unchanged GTT is sent");

        let mut app = reviewed();
        app.on_data(DataEvent::Gtts(Ok(vec![gtt("active", 95.0, 94.0)])));
        enter(&mut app);
        assert!(!app.pending_action, "the old trigger was sent");
        assert_eq!(
            ticket_issue(&app).as_deref(),
            Some("the GTT is 1 LIMIT @ 94 trg 95 now. Check your entries and review again")
        );
        enter(&mut app);
        assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));
        enter(&mut app);
        assert!(app.pending_action, "seen and confirmed again");

        for (now, why) in [
            (vec![gtt("triggered", 90.0, 89.0)], "triggered now"),
            (Vec::new(), "not in the list"),
        ] {
            let mut app = reviewed();
            app.on_data(DataEvent::Gtts(Ok(now)));
            enter(&mut app);
            assert!(!app.pending_action);
            assert!(ticket_issue(&app).unwrap().contains(why));
        }
    }

    #[tokio::test]
    async fn an_exit_is_reviewed_again_when_the_position_has_moved() {
        for (held, now) in [(10, 4), (10, 0), (10, -4), (-10, 0), (-10, -4)] {
            let moved = format!(
                "the position went from {held} to {now}. Check the quantity and review again"
            );

            let mut app = exit_ticket(held);
            enter(&mut app);
            hold(&mut app, now);
            enter(&mut app);
            assert!(
                !app.pending_action,
                "{held} to {now}: the old review was sent"
            );
            assert_eq!(ticket_issue(&app).as_deref(), Some(moved.as_str()));
            assert_eq!(open_ticket_state(&app).qty, "10", "an edit is kept");
            enter(&mut app);
            assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));
            enter(&mut app);
            assert!(app.pending_action, "the fresh review can be sent");

            let mut app = exit_ticket(held);
            hold(&mut app, now);
            enter(&mut app);
            assert_eq!(ticket_issue(&app).as_deref(), Some(moved.as_str()));
        }

        let mut app = exit_ticket(10);
        enter(&mut app);
        hold(&mut app, 10);
        enter(&mut app);
        assert!(
            app.pending_action,
            "a refresh that changes nothing is ignored"
        );

        let mut app = exit_ticket(10);
        edit_ticket(&mut app, |state| state.side = Side::Buy);
        hold(&mut app, 4);
        enter(&mut app);
        assert!(
            matches!(app.modals.last(), Some(Modal::Confirm(_))),
            "an order that adds to the position does not depend on its size"
        );
    }

    #[tokio::test]
    async fn a_holding_sold_elsewhere_stops_an_open_sell() {
        let mut app = listed_app();
        let held = |quantity| {
            DataEvent::Holdings(Ok(vec![holding("INFY", 1, 100.0, 110.0, 100.0, quantity)]))
        };
        app.on_data(held(7));
        app.set_pane(PaneId::PortfolioHoldings);
        app.on_key(char_key('s'));
        edit_ticket(&mut app, |state| state.price = "100".to_string());
        enter(&mut app);
        app.on_data(held(2));
        enter(&mut app);
        assert!(!app.pending_action);
        assert_eq!(
            ticket_issue(&app).as_deref(),
            Some("the holding went from 7 to 2. Check the quantity and review again")
        );
    }

    #[tokio::test]
    async fn a_modify_cannot_go_to_what_has_already_filled() {
        let order = |filled: f64| {
            let mut order = sample_order("OPEN");
            order.quantity = 10.0;
            order.filled_quantity = filled;
            order.pending_quantity = 10.0 - filled;
            order
        };
        let modify = |filled: f64, quantity: &str| {
            let mut app = listed_app();
            app.list_contracts_for_test(&[("NSE", "INFY", 408_065)]);
            app.on_data(DataEvent::Orders(Ok(vec![order(filled)])));
            app.open_modify_ticket(&order(filled));
            edit_ticket(&mut app, |state| state.qty = quantity.to_string());
            enter(&mut app);
            app
        };
        for quantity in ["7", "8"] {
            let app = modify(8.0, quantity);
            let issue = ticket_issue(&app).expect("the ticket says why");
            assert!(issue.starts_with("8 already filled"), "{issue}");
        }
        let app = modify(8.0, "9");
        let Some(Modal::Confirm(review)) = app.modals.last() else {
            panic!("one share is left to fill");
        };
        assert!(
            review
                .lines
                .contains(&("Qty".to_string(), "9 (8 filled, 1 left)".to_string())),
            "{:?}",
            review.lines
        );

        let mut app = modify(8.0, "9");
        app.on_data(DataEvent::Orders(Ok(vec![order(9.0)])));
        enter(&mut app);
        assert!(!app.pending_action, "the order filled during the review");
        assert!(ticket_issue(&app).unwrap().starts_with("9 already filled"));
    }

    #[tokio::test]
    async fn a_queued_enter_cannot_accept_a_change_nobody_has_seen() {
        let mut app = exit_ticket(10);
        enter(&mut app);
        render(&app, W, H);
        hold(&mut app, 4);
        for code in [KeyCode::Enter, KeyCode::Enter, KeyCode::Up, KeyCode::Enter] {
            app.on_key(char_key_code(code));
            assert!(ticket_issue(&app).is_some(), "{code:?} hid the change");
            assert_eq!(open_ticket_state(&app).qty, "10");
        }
        enter(&mut app);
        assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));

        let mut app = exit_ticket(10);
        hold(&mut app, 4);
        enter(&mut app);
        app.on_key(char_key_code(KeyCode::Esc));
        assert!(app.modals.is_empty(), "Esc always closes the ticket");
    }

    #[tokio::test]
    async fn a_sell_follows_the_part_of_the_holding_its_product_sells() {
        let app_after = |select: &str, free: i64, mtf: i64| {
            let mut app = listed_app();
            let held = |free, mtf| {
                let mut row = holding("INFY", 1, 100.0, 110.0, 100.0, free);
                let mut part = crate::tui::data::test_models::mtf();
                part.quantity = mtf;
                row.mtf = Some(part);
                DataEvent::Holdings(Ok(vec![row]))
            };
            app.on_data(held(7, 5));
            app.set_pane(PaneId::PortfolioHoldings);
            app.on_key(char_key('s'));
            edit_ticket(&mut app, |state| {
                state.price = "100".to_string();
                state.product = product(select);
            });
            app.on_data(held(free, mtf));
            enter(&mut app);
            app
        };
        for (select, free, mtf, moved) in [
            ("CNC", 7, 2, None),
            ("CNC", 3, 5, Some("7 to 3")),
            ("MTF", 3, 5, None),
            ("MTF", 7, 2, Some("5 to 2")),
            ("MIS", 3, 2, None),
        ] {
            let app = app_after(select, free, mtf);
            let issue = ticket_issue(&app);
            assert_eq!(issue.is_some(), moved.is_some(), "{select}: {issue:?}");
            if let (Some(issue), Some(moved)) = (issue, moved) {
                assert!(issue.contains(moved), "{select}: {issue}");
            }
        }
    }

    #[tokio::test]
    async fn an_exit_through_a_super_order_is_checked_again_too() {
        for now in [10, 4] {
            let mut app = exit_ticket(10);
            edit_ticket(&mut app, |state| {
                state.variety = 5;
                state.price2 = "90".to_string();
                state.trigger = "110".to_string();
            });
            enter(&mut app);
            assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));
            hold(&mut app, now);
            enter(&mut app);
            assert_eq!(app.pending_action, now == 10, "from 10 to {now}");
        }
    }

    #[tokio::test]
    async fn a_gtt_for_a_holding_is_checked_again_too() {
        let mut app = listed_app();
        app.on_ws(teji_client::ticker::TickerEvent::Connected);
        app.on_ws(teji_client::ticker::TickerEvent::Ticks(vec![ltp_tick(
            1, 110.0,
        )]));
        let held = |quantity| {
            DataEvent::Holdings(Ok(vec![holding("INFY", 1, 100.0, 110.0, 100.0, quantity)]))
        };
        app.on_data(held(7));
        app.set_pane(PaneId::PortfolioHoldings);
        app.on_key(char_key('g'));
        enter(&mut app);
        assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));
        app.on_data(held(2));
        enter(&mut app);
        assert!(!app.pending_action, "the GTT was saved for 7");
        assert!(ticket_issue(&app).unwrap().contains("from 7 to 2"));
    }

    /// A review that changes the price of an open order for 10 to 101.
    fn reviewed_modify() -> (App, Order) {
        let mut order = sample_order("OPEN");
        order.quantity = 10.0;
        order.price = 100.0;
        let mut app = listed_app();
        app.list_contracts_for_test(&[("NSE", "INFY", 408_065)]);
        app.on_data(DataEvent::Orders(Ok(vec![order.clone()])));
        app.open_modify_ticket(&order);
        edit_ticket(&mut app, |state| state.price = "101".to_string());
        enter(&mut app);
        assert!(matches!(app.modals.last(), Some(Modal::Confirm(_))));
        (app, order)
    }

    #[tokio::test]
    async fn a_modify_does_not_undo_a_change_made_elsewhere() {
        let (mut app, mut order) = reviewed_modify();
        order.quantity = 4.0;
        app.on_data(DataEvent::Orders(Ok(vec![order.clone()])));
        enter(&mut app);
        assert!(!app.pending_action, "a review for 10 was sent");
        assert_eq!(
            ticket_issue(&app).as_deref(),
            Some("the order is 4 LIMIT @ 100 now. Check your entries and review again")
        );
        enter(&mut app);
        enter(&mut app);
        assert!(app.pending_action, "the fresh review can be sent");

        let (mut app, mut order) = reviewed_modify();
        order.status = "CANCELLED".to_string();
        app.on_data(DataEvent::Orders(Ok(vec![order])));
        for _ in 0..3 {
            enter(&mut app);
            assert!(!app.pending_action);
            assert!(ticket_issue(&app).unwrap().contains("CANCELLED"));
        }
    }

    #[tokio::test]
    async fn an_order_changed_just_now_opens_only_after_a_refresh() {
        let (mut app, mut order) = reviewed_modify();
        enter(&mut app);
        assert!(app.pending_action && app.modals.is_empty());
        app.open_modify_ticket(&order);
        assert!(app.modals.is_empty(), "the change is on its way");
        app.on_data(DataEvent::OrderModified(Ok(order.order_id.clone())));
        app.open_modify_ticket(&order);
        assert!(app.modals.is_empty(), "the row is from before the change");
        order.price = 101.0;
        app.on_data(DataEvent::Refreshed {
            asked_at: std::time::Instant::now(),
            book: Box::new(DataEvent::Orders(Ok(vec![order.clone()]))),
        });
        app.open_modify_ticket(&order);
        assert!(matches!(app.modals.last(), Some(Modal::Ticket(_))));
    }

    #[tokio::test]
    async fn a_gtt_changed_just_now_opens_only_after_a_refresh() {
        let gtt = |price: f64| {
            let mut gtt = crate::tui::data::test_models::gtt();
            gtt.condition.trigger_values = vec![90.0];
            gtt.condition.instrument_token = Some(1);
            gtt.orders.truncate(1);
            gtt.orders[0].price = price;
            gtt
        };
        let read = |asked_at, gtts| DataEvent::Refreshed {
            asked_at,
            book: Box::new(DataEvent::Gtts(gtts)),
        };
        let refused = |app: &mut App| {
            app.open_gtt_modify(&gtt(89.0));
            assert!(app.modals.is_empty(), "the row is from before the change");
        };
        for reply in [Ok("1".to_string()), Err("timed out".to_string())] {
            let mut app = listed_app();
            app.on_data(DataEvent::Gtts(Ok(vec![gtt(89.0)])));
            app.open_gtt_modify(&gtt(89.0));
            edit_ticket(&mut app, |state| state.price = "88".to_string());
            enter(&mut app);
            let before = std::time::Instant::now();
            enter(&mut app);
            assert!(app.pending_action && app.modals.is_empty());
            refused(&mut app);
            app.on_data(DataEvent::GttModified(reply));
            refused(&mut app);
            app.on_data(read(before, Ok(vec![gtt(89.0)])));
            refused(&mut app);
            app.on_data(read(std::time::Instant::now(), Err("503".into())));
            refused(&mut app);
            app.on_data(read(std::time::Instant::now(), Ok(vec![gtt(88.0)])));
            app.open_gtt_modify(&gtt(88.0));
            assert!(matches!(app.modals.last(), Some(Modal::Ticket(_))));
        }
    }

    #[tokio::test]
    async fn a_failed_refresh_does_not_hide_an_earlier_answer() {
        let mut app = listed_app();
        let first = std::time::Instant::now();
        let later = first + std::time::Duration::from_millis(1);
        let orders = DataEvent::Orders(Ok(vec![sample_order("OPEN")]));
        for (asked_at, book) in [
            (later, DataEvent::Orders(Err("timed out".into()))),
            (first, orders),
        ] {
            app.on_data(DataEvent::Refreshed {
                asked_at,
                book: Box::new(book),
            });
        }
        assert_eq!(app.orders.as_ref().map(Vec::len), Some(1));
    }

    fn review_quantity(app: &App) -> &str {
        let Some(Modal::Confirm(review)) = app.modals.last() else {
            panic!("the review stays open");
        };
        let (_, value) = review.lines.iter().find(|(row, _)| row == "Qty").unwrap();
        value
    }

    #[tokio::test]
    async fn an_answer_that_comes_late_does_not_undo_a_newer_one() {
        // Two overlapping reads of the positions.
        let mut app = exit_ticket(10);
        enter(&mut app);
        let asked_at = std::time::Instant::now();
        let later = asked_at + std::time::Duration::from_millis(1);
        for (asked_at, quantity) in [(later, 0), (asked_at, 10)] {
            let mut book = app.positions.clone().unwrap();
            book.net[0].quantity = quantity;
            app.on_data(DataEvent::Refreshed {
                asked_at,
                book: Box::new(DataEvent::Positions(Ok(book))),
            });
        }
        enter(&mut app);
        assert!(!app.pending_action, "the older answer brought 10 back");
        assert!(ticket_issue(&app).unwrap().contains("from 10 to 0"));
    }

    #[tokio::test]
    async fn an_order_that_left_the_book_is_not_modified() {
        let (mut app, _) = reviewed_modify();
        app.on_data(DataEvent::Orders(Ok(Vec::new())));
        enter(&mut app);
        assert!(!app.pending_action);
        assert!(
            ticket_issue(&app)
                .unwrap()
                .contains("not in the order book")
        );
    }

    #[tokio::test]
    async fn a_modify_shows_a_change_made_elsewhere_and_the_fill() {
        let mut order = sample_order("OPEN");
        order.quantity = 10.0;
        order.price = 100.0;
        let mut app = listed_app();
        app.list_contracts_for_test(&[("NSE", "INFY", 408_065)]);
        app.on_data(DataEvent::Orders(Ok(vec![order.clone()])));
        app.open_modify_ticket(&order);
        edit_ticket(&mut app, |state| state.price = "101".to_string());
        enter(&mut app);
        assert_eq!(review_quantity(&app), "10");
        order.filled_quantity = 3.0;
        app.on_data(DataEvent::Orders(Ok(vec![order.clone()])));
        assert_eq!(review_quantity(&app), "10 (3 filled, 7 left)");

        order.quantity = 7.0;
        order.price = 102.0;
        app.on_data(DataEvent::Orders(Ok(vec![order])));
        enter(&mut app);
        for (width, height) in [(80, 10), (W, H)] {
            let text = screen(&app, width, height);
            assert!(
                text.contains("the order is 7 LIMIT @ 102 now."),
                "{width}x{height}:\n{text}"
            );
        }
        enter(&mut app);
        // The entered quantity stays, as the refusal above asked for a check.
        assert_eq!(review_quantity(&app), "10 (3 filled, 7 left)");
    }

    #[tokio::test]
    async fn ticket_prefs_fno_does_not_leak_to_equity() {
        let mut app = strikes_app();
        buy_from_chain(&mut app, 0);
        send_ticket(&mut app, mis_market);
        app.list_contracts_for_test(&[("NSE", "INFY", 5)]);
        app.open_ticket(Side::Buy, "NSE".into(), "INFY".into(), 5, 0, None);
        assert_eq!(fields(&app), ("INFY", "CNC", OrderType::Limit, "1"));
    }

    #[tokio::test]
    async fn ticket_prefs_explicit_product_wins_over_remembered() {
        let mut app = listed_app();
        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key_code(KeyCode::Char('y')));

        app.pending_action = false;

        app.open_ticket(
            Side::Sell,
            "NSE".to_string(),
            "TCS".to_string(),
            2,
            0,
            Some("CNC"),
        );
        let Some(Modal::Ticket(state)) = app.modals.last() else {
            panic!("expected a ticket modal");
        };
        assert_eq!(
            state.product,
            PRODUCTS.iter().position(|p| *p == "CNC").unwrap()
        );
    }

    #[tokio::test]
    async fn ticket_prefs_modify_ticket_ignores_remembered_prefs() {
        let mut app = listed_app();
        open_and_review(&mut app, "NSE", "INFY", 1, set_non_default_fields);
        app.on_key(char_key_code(KeyCode::Char('y')));

        app.pending_action = false;

        let order = sample_order("OPEN");
        app.instruments = Some(Arc::new(InstrumentStore::new(vec![master_inst(
            "NSE",
            "NSE",
            "INFY",
            order.instrument_token,
        )])));
        app.open_modify_ticket(&order);
        let Some(Modal::Ticket(state)) = app.modals.last() else {
            panic!("expected a ticket modal");
        };
        assert_eq!(
            state.modify.as_ref().unwrap().product,
            order.product,
            "modify must keep the order's own product, not the remembered MIS"
        );
        assert!(!state.autoslice, "modify never carries autoslice");
    }

    #[test]
    fn ticket_prefs_confirm_state_none_for_modify_and_gtt() {
        let mut app = listed_app();
        app.open_ticket(Side::Buy, "NSE".to_string(), "INFY".to_string(), 1, 0, None);
        edit_ticket(&mut app, |state| {
            state.order_type = OrderType::Market;
            state.modify = Some(ModifyTarget {
                parent_order_id: None,
                order_id: "OID1".to_string(),
                variety: "regular".to_string(),
                seen: SeenOrder::default(),
                order_type: OrderType::Limit,
                product: "CNC".to_string(),
                validity: "DAY".to_string(),
            });
        });
        app.on_key(char_key_code(KeyCode::Enter));
        let Some(Modal::Confirm(state)) = app.modals.last() else {
            panic!("expected a confirm modal");
        };
        assert!(state.ticket_prefs.is_none());
        app.modals.clear();

        app.open_gtt_ticket(
            Side::Buy,
            "NSE".to_string(),
            "INFY".to_string(),
            1,
            0,
            None,
            Some(1500.0),
            Some(1490.0),
            None,
        );
        app.on_ws(teji_client::ticker::TickerEvent::Connected);
        app.on_ws(teji_client::ticker::TickerEvent::Ticks(vec![ltp_tick(
            1, 1500.0,
        )]));
        app.on_key(char_key_code(KeyCode::Enter));
        let Some(Modal::Confirm(state)) = app.modals.last() else {
            panic!("expected a confirm modal");
        };
        assert!(state.ticket_prefs.is_none());
    }

    fn cds_app() -> App {
        let mut app = test_app();
        let mut future = master_inst("CDS", "CDS-FUT", "USDINR26SEPFUT", 7001);
        future.tick_size = 0.0025;
        app.instruments = Some(Arc::new(InstrumentStore::new(vec![future])));
        app
    }

    fn cds_order() -> Order {
        {
            let mut row = sample_order("TRIGGER PENDING");
            row.exchange = "CDS".into();
            row.tradingsymbol = "USDINR26SEPFUT".into();
            row.instrument_token = 7001;
            row.order_type = "SL".into();
            row.product = "NRML".into();
            row.price = 83.1275;
            row.trigger_price = 83.1225;
            row
        }
    }

    #[test]
    fn an_untouched_cds_modify_sends_back_the_exact_price_and_trigger() {
        let mut app = cds_app();
        app.open_modify_ticket(&cds_order());
        let Some(Modal::Ticket(state)) = app.modals.last() else {
            panic!("expected a ticket modal");
        };
        assert_eq!(state.price, "83.1275");
        assert_eq!(state.trigger, "83.1225");

        let confirm = build_confirm(state, None, 0).expect("the untouched modify is valid");
        assert_eq!(
            wire_form(&confirm.action),
            [
                ("order_type", "SL"),
                ("price", "83.1275"),
                ("quantity", "1"),
                ("trigger_price", "83.1225"),
            ]
            .map(|(key, value)| (key.to_string(), value.to_string()))
        );
    }
}
