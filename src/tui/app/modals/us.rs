use super::super::{App, Modal, ToastLevel};
use crate::instruments::UsStocks;
use crate::tui::ticket::{ConfirmState, PendingAction};
use crate::tui::us_ticket::{UsField, UsTicket};
use crossterm::event::{KeyCode, KeyEvent};
use serde_json::Value;

impl App {
    /// Opens the ticket for the selected US stock, or for one to type.
    pub(in crate::tui::app) fn open_us_ticket(&mut self, sale: bool) {
        if self.cancelling_disabled() {
            return;
        }
        load_stocks();
        let row = self.selected_statement_row();
        let symbol = row.and_then(|row| row["tradingSymbol"].as_str());
        // Only a holding has what can be sold.
        let held = row
            .filter(|row| row["avgCostPrice"].is_number())
            .and_then(|row| row["quantity"].as_f64());
        let ticket = UsTicket::new(symbol.unwrap_or_default().to_owned(), sale, held);
        self.modals.push(Modal::UsTicket(Box::new(ticket)));
    }

    pub(in crate::tui::app) fn open_us_cancel(&mut self) {
        let Some(row) = self.selected_statement_row() else {
            return;
        };
        let text = |key: &str| row[key].as_str().unwrap_or_default().to_owned();
        if matches!(
            row["orderStatus"].as_str(),
            Some("TRADED" | "REJECTED" | "CANCELLED" | "EXPIRED")
        ) {
            let why = format!("the order is {}", text("orderStatus").to_lowercase());
            self.toast(ToastLevel::Info, why);
            return;
        }
        let order_id = text("orderId");
        let size = if row["orderType"] == "AMOUNT" {
            &row["amount"]
        } else {
            &row["quantity"]
        };
        let lines = vec![
            ("Order ID".to_owned(), order_id.clone()),
            ("Stock".to_owned(), text("tradingSymbol")),
            ("Side".to_owned(), text("transactionType")),
            ("Size".to_owned(), size.to_string()),
        ];
        if !self.cancelling_disabled() {
            self.modals
                .push(Modal::Confirm(Box::new(ConfirmState::plain(
                    "Cancel US order".to_owned(),
                    lines,
                    PendingAction::CancelUs { order_id },
                ))));
        }
    }

    pub(in crate::tui::app) fn key_us_ticket(&mut self, key: KeyEvent, mut state: Box<UsTicket>) {
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter => match UsStocks::loaded() {
                None => {
                    load_stocks();
                    self.toast(
                        ToastLevel::Info,
                        "still loading Dhan's list of US stocks; try again in a moment",
                    );
                }
                Some(stocks) => match state.review(stocks) {
                    Ok(confirm) => {
                        state.issue = None;
                        self.modals.push(Modal::UsTicket(state));
                        self.modals.push(Modal::Confirm(Box::new(confirm)));
                        return;
                    }
                    Err(issue) => {
                        state.focus = issue.field.unwrap_or(state.focus);
                        state.viewport.request_reveal();
                        state.issue = Some(issue);
                    }
                },
            },
            KeyCode::Tab => state.move_focus(1),
            KeyCode::BackTab => state.back(),
            KeyCode::PageUp => state.viewport.page(-1),
            KeyCode::PageDown => state.viewport.page(1),
            code => match (state.focus, Self::choice_intent(code)) {
                (field @ (UsField::Side | UsField::Unit), Some(intent)) => {
                    state.select(field, intent);
                }
                _ => state.edit(code),
            },
        }
        self.modals.push(Modal::UsTicket(state));
    }

    /// The row that is selected in the Trades workspace.
    pub(in crate::tui::app) fn selected_statement_row(&self) -> Option<&Value> {
        let row = self.statement_pane.target(self.statement_rows())?;
        self.statement.report().rows.as_ref()?.get(row)
    }
}

/// Gets the list in the background. A failure is tried again when the ticket needs it.
fn load_stocks() {
    if UsStocks::loaded().is_none() {
        tokio::spawn(UsStocks::load());
    }
}
