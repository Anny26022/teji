//! The ticket for US stocks, which takes dollars or a number of shares.

use crate::instruments::UsStocks;
use crate::tui::form::{ControlIntent, FormIssue, FormViewport};
use crate::tui::format::usd;
use crate::tui::ticket::{ConfirmState, NumberEdit, PendingAction, edit_numeric};
use crossterm::event::KeyCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsField {
    Symbol,
    Side,
    Unit,
    Size,
    Price,
}

const FIELDS: [UsField; 5] = [
    UsField::Symbol,
    UsField::Side,
    UsField::Unit,
    UsField::Size,
    UsField::Price,
];

type Issue = FormIssue<UsField>;

#[derive(Debug)]
pub struct UsTicket {
    pub symbol: String,
    pub sell: bool,
    /// Whether the size is a number of shares, and not dollars.
    pub shares: bool,
    pub size: String,
    /// The limit. A market order has none.
    pub price: String,
    pub focus: UsField,
    pub issue: Option<Issue>,
    pub viewport: FormViewport,
}

impl UsTicket {
    /// A sale starts with all the shares that are held.
    pub fn new(symbol: String, sell: bool, held: Option<f64>) -> Self {
        let held = held.filter(|_| sell);
        Self {
            focus: if symbol.is_empty() {
                UsField::Symbol
            } else {
                UsField::Size
            },
            symbol,
            sell,
            shares: held.is_some(),
            size: held.map(|shares| shares.to_string()).unwrap_or_default(),
            price: String::new(),
            issue: None,
            viewport: FormViewport::default(),
        }
    }

    pub fn move_focus(&mut self, step: usize) {
        let at = FIELDS.iter().position(|field| *field == self.focus);
        self.focus = FIELDS[(at.unwrap_or(0) + step) % FIELDS.len()];
        self.viewport.request_reveal();
    }

    pub fn back(&mut self) {
        self.move_focus(FIELDS.len() - 1);
    }

    pub fn select(&mut self, field: UsField, intent: ControlIntent) {
        self.focus = field;
        self.issue = None;
        self.viewport.request_reveal();
        let choice = match field {
            UsField::Side => &mut self.sell,
            UsField::Unit => &mut self.shares,
            _ => return,
        };
        if let Some(next) = intent.pick(usize::from(*choice), 2) {
            *choice = next == 1;
        }
    }

    pub fn focused_number(&mut self) -> Option<(&mut String, NumberEdit)> {
        let buffer = match self.focus {
            UsField::Size => &mut self.size,
            UsField::Price => &mut self.price,
            _ => return None,
        };
        Some((buffer, edit_numeric as NumberEdit))
    }

    pub fn edit(&mut self, code: KeyCode) {
        self.issue = None;
        self.viewport.request_reveal();
        if let Some((buffer, edit)) = self.focused_number() {
            edit(buffer, code);
        } else if self.focus == UsField::Symbol {
            match code {
                KeyCode::Backspace => {
                    self.symbol.pop();
                }
                KeyCode::Char(letter)
                    if (letter.is_ascii_alphanumeric() || letter == '.')
                        && self.symbol.len() < 12 =>
                {
                    self.symbol.push(letter.to_ascii_uppercase());
                }
                _ => {}
            }
        }
    }

    /// The order to look at before it is sent.
    pub fn review(&self, stocks: &UsStocks) -> Result<ConfirmState, Issue> {
        let above_zero = |text: &str, field| {
            text.parse()
                .ok()
                .filter(|number: &f64| number.is_finite() && *number > 0.0)
                .ok_or_else(|| FormIssue::at(field, "enter a number above zero"))
        };
        let stock = stocks
            .find(&self.symbol)
            .map_err(|_| FormIssue::at(UsField::Symbol, "Dhan has no US stock with this symbol"))?;
        let size = above_zero(&self.size, UsField::Size)?;
        let price = (!self.price.is_empty())
            .then(|| above_zero(&self.price, UsField::Price))
            .transpose()?;
        if price.is_some() && !self.shares {
            return Err(FormIssue::at(
                UsField::Price,
                "an order for dollars takes no price. Choose Shares to set one",
            ));
        }
        let action = if self.sell { "SELL" } else { "BUY" };
        let mut form = vec![("transaction_type", action.to_owned())];
        form.extend(
            stock
                .order(self.shares.then_some(size))
                .map_err(|why| FormIssue::at(UsField::Size, why))?,
        );
        let unit = if self.shares { "quantity" } else { "amount" };
        form.push((unit, size.to_string()));
        form.extend(price.map(|price| ("price", price.to_string())));
        let size = if self.shares {
            format!("{size} shares")
        } else {
            usd(size)
        };
        let lines = [
            ("Stock", format!("{} ({})", stock.symbol, stock.name)),
            ("Side", action.to_owned()),
            ("Size", size),
            ("Price", price.map_or_else(|| "Market".into(), usd)),
        ];
        Ok(ConfirmState::plain(
            format!("{action} {}", stock.symbol),
            lines.map(|(label, text)| (label.to_owned(), text)).into(),
            PendingAction::PlaceUs { form },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruments::us::tests::LIST;

    #[test]
    fn a_ticket_becomes_an_order_for_dollars_or_shares() {
        let stocks = UsStocks::parse(LIST).unwrap();
        let mut ticket = UsTicket::new(String::new(), false, None);
        for letter in "aapl".chars() {
            ticket.edit(KeyCode::Char(letter));
        }
        ticket.select(UsField::Size, ControlIntent::Focus);
        assert_eq!(
            ticket.review(&stocks).unwrap_err().field,
            Some(UsField::Size)
        );
        "50".chars()
            .for_each(|digit| ticket.edit(KeyCode::Char(digit)));
        let form = |ticket: &UsTicket| match ticket.review(&stocks).unwrap().action {
            PendingAction::PlaceUs { form } => form[2..].to_vec(),
            other => panic!("{other:?}"),
        };
        let id = ("security_id", "10000025".to_owned());
        assert_eq!(form(&ticket), [id.clone(), ("amount", "50".into())]);
        ticket.price = "280".into();
        assert_eq!(
            ticket.review(&stocks).unwrap_err().field,
            Some(UsField::Price)
        );
        ticket.select(UsField::Unit, ControlIntent::Next);
        ticket.size = "0.5".into();
        assert_eq!(
            form(&ticket),
            [id, ("quantity", "0.5".into()), ("price", "280".into())]
        );
        ticket.symbol = "AAA".into();
        assert_eq!(
            ticket.review(&stocks).unwrap_err().field,
            Some(UsField::Size)
        );
        let sale = UsTicket::new("F".into(), true, Some(1.25));
        assert_eq!((sale.shares, sale.size.as_str()), (true, "1.25"));
    }
}
