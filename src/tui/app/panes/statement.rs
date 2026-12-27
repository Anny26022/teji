use super::super::{App, Modal, PaneId, ToastLevel};
use crate::tui::pane_state;
use crate::tui::statement;
use crate::tui::ticket::{ConfirmState, PendingAction};
use crossterm::event::{KeyCode, KeyEvent};

impl App {
    pub(in crate::tui::app) fn set_statement_section(&mut self, section: statement::Section) {
        if self.statement.section != section {
            self.statement.section = section;
            self.statement_pane = pane_state::StatementPane::default();
            self.refresh_due_statement();
        }
    }

    /// Reads the section on screen when it was never read, or is due again.
    pub(in crate::tui::app) fn refresh_due_statement(&mut self) {
        if self.pane_on_screen(PaneId::Trades) && self.statement.due() {
            self.refresh_statement();
        }
    }

    fn open_super_cancel(&mut self) {
        let Some(row) = self.selected_statement_row().cloned() else {
            return;
        };
        let text = |key: &str| row[key].as_str().unwrap_or_default().to_owned();
        let order_id = text("order_id");
        if !crate::orders::is_open_status(&text("status")) {
            self.toast(
                ToastLevel::Info,
                format!(
                    "the entry no longer waits. `teji super cancel {order_id} target` or `stoploss` removes an exit"
                ),
            );
            return;
        }
        if self.cancelling_disabled() {
            return;
        }
        let lines = vec![
            ("Order ID".to_owned(), order_id.clone()),
            (
                "Instrument".to_owned(),
                format!("{}:{}", text("exchange"), text("tradingsymbol")),
            ),
            ("Side".to_owned(), text("transaction_type")),
            ("Quantity".to_owned(), row["quantity"].to_string()),
        ];
        self.modals
            .push(Modal::Confirm(Box::new(ConfirmState::plain(
                "Cancel super order".to_owned(),
                lines,
                PendingAction::CancelSuper { order_id },
            ))));
    }

    pub(in crate::tui::app) fn cycle_statement_section(&mut self, delta: isize) {
        self.set_statement_section(self.statement.section.step(delta));
    }

    pub(in crate::tui::app) fn key_statement(&mut self, key: KeyEvent) {
        use statement::Section::{Supers, UsHoldings, UsOrders};
        match (key.code, self.statement.section) {
            (KeyCode::Char(side @ ('b' | 's')), UsHoldings | UsOrders) => {
                self.open_us_ticket(side == 's');
            }
            (KeyCode::Char('d'), Supers) => self.open_super_cancel(),
            (KeyCode::Char('d'), UsOrders) => self.open_us_cancel(),
            (KeyCode::Char('d'), section) if section.has_range() => {
                self.statement.next_range();
                self.statement_pane = pane_state::StatementPane::default();
                self.refresh_statement();
            }
            _ => {}
        }
    }

    pub(in crate::tui::app) fn refresh_statement(&mut self) {
        self.statement.load(&self.client, &self.events_tx);
    }

    pub fn statement_rows(&self) -> usize {
        self.statement.report().rows.as_ref().map_or(0, Vec::len)
    }
}
