//! Runs the user's own command when an order fills.

use crate::util::number_or_text;
use serde_json::Value;
use std::collections::HashSet;
use std::process::{Command, Stdio};
use teji_client::ticker::DhanOrderUpdate;

pub struct OnFill {
    command: String,
    /// The orders it ran for. Dhan can say the same thing twice.
    done: HashSet<String>,
    /// Whether the orders that were filled before it started are known.
    started: bool,
}

impl OnFill {
    #[must_use]
    pub fn new(command: String) -> Self {
        Self {
            command,
            done: HashSet::new(),
            started: false,
        }
    }

    /// Runs the command if this order has just filled completely, without waiting for
    /// it. The order is in its environment, never in its text, so a name cannot add to
    /// the command.
    ///
    /// # Errors
    /// Returns an error if the shell does not start.
    pub fn see(&mut self, order: &DhanOrderUpdate) -> std::io::Result<bool> {
        if order.status != "TRADED" {
            return Ok(false);
        }
        self.run([
            &order.order_id,
            &order.name,
            order.side,
            &order.quantity,
            &order.average_price,
        ])
    }

    /// Finds the fills that no update told of, in the day's orders. The first time
    /// it only notes which orders were filled before.
    ///
    /// # Errors
    /// Returns an error if the shell does not start.
    pub fn catch_up(&mut self, orders: &Value) -> std::io::Result<()> {
        let started = std::mem::replace(&mut self.started, true);
        let filled = orders.as_array().into_iter().flatten();
        for order in filled.filter(|order| order["status"] == "COMPLETE") {
            let text = |key: &str| number_or_text(&order[key]).unwrap_or_default();
            if started {
                self.run([
                    &text("order_id"),
                    &text("tradingsymbol"),
                    &text("transaction_type"),
                    &text("quantity"),
                    &text("average_price"),
                ])?;
            } else {
                self.done.insert(text("order_id"));
            }
        }
        Ok(())
    }

    /// Runs the command, unless it ran for this order before.
    fn run(&mut self, [id, name, side, quantity, price]: [&str; 5]) -> std::io::Result<bool> {
        if !self.done.insert(id.to_owned()) {
            return Ok(false);
        }
        let (shell, flag) = if cfg!(windows) {
            ("cmd", "/C")
        } else {
            ("sh", "-c")
        };
        let mut child = Command::new(shell)
            .args([flag, &self.command])
            .env("TEJI_ORDER_ID", id)
            .env("TEJI_ORDER_NAME", name)
            .env("TEJI_ORDER_SIDE", side)
            .env("TEJI_ORDER_QUANTITY", quantity)
            .env("TEJI_ORDER_PRICE", price)
            .env_remove("TEJI_ACCESS_TOKEN")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        std::thread::spawn(move || child.wait());
        Ok(true)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_command_runs_once_for_each_filled_order() {
        let out = std::env::temp_dir().join(format!("teji-on-fill-{}", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let mut hook = OnFill::new(format!(
            "echo \"$TEJI_ORDER_ID $TEJI_ORDER_SIDE $TEJI_ORDER_QUANTITY $TEJI_ORDER_NAME $TEJI_ORDER_PRICE\" >> '{}'",
            out.display()
        ));
        let mut see = |id: &str, status: &str| {
            let message = serde_json::json!({ "Type": "order_alert", "Data": {
                "OrderNo": id, "Status": status, "TxnType": "S", "Quantity": 5,
                "DisplayName": "A $(touch x)", "AvgTradedPrice": 12.5
            }});
            let order = DhanOrderUpdate::parse(&message.to_string()).unwrap();
            hook.see(&order).unwrap()
        };
        assert!(!see("1", "Pending"));
        assert!(!see("1", "Part_Traded"));
        assert!(see("1", "Traded"));
        assert!(!see("1", "Traded"));
        for _ in 0..100 {
            if std::fs::read_to_string(&out).is_ok_and(|text| text.ends_with('\n')) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        assert_eq!(text, "1 SELL 5 A $(touch x) 12.5\n");
    }

    #[test]
    fn a_fill_that_no_update_told_of_is_found_later() {
        let mut hook = OnFill::new("true".into());
        let order = |id: &str, status: &str| {
            serde_json::json!({ "order_id": id, "status": status, "tradingsymbol": "A",
                                "transaction_type": "BUY", "quantity": 1, "average_price": 2.5 })
        };
        let day = serde_json::json!([order("1", "COMPLETE"), order("2", "OPEN")]);
        hook.catch_up(&day).unwrap();
        assert!(
            !hook.run(["1", "", "", "", ""]).unwrap(),
            "filled before it started"
        );
        let day = serde_json::json!([order("1", "COMPLETE"), order("2", "COMPLETE")]);
        hook.catch_up(&day).unwrap();
        assert!(!hook.run(["2", "", "", "", ""]).unwrap(), "it already ran");
    }
}
