use super::marketwatch;
use super::{App, OrderIpState, ToastLevel};
use crate::local_alerts::is_local;
use crate::tui::data;
use crate::tui::marketwatch::Mutation;
use crate::tui::ticket::{ConfirmEffect, PendingAction};

impl App {
    pub(in crate::tui::app) fn trading_disabled(&mut self) -> bool {
        self.cancelling_disabled() || self.order_ip_locked()
    }

    /// Like `trading_disabled`, for what only takes an order back. Our own check of the
    /// address must not stand in its way.
    pub(in crate::tui::app) fn cancelling_disabled(&mut self) -> bool {
        if self.pending_action {
            self.toast(ToastLevel::Info, "an order action is in flight");
            return true;
        }
        if self.client.is_dhan() && !self.client.trading_on() {
            self.toast(
                ToastLevel::Info,
                "teji is read-only. Run `teji trading on` in a terminal to allow orders",
            );
            return true;
        }
        self.auth_expired()
    }

    /// Dhan takes orders from one address only. It checks each by itself too, but this
    /// says so before the user fills in a form.
    fn order_ip_locked(&mut self) -> bool {
        if !self.client.is_dhan() {
            return false;
        }
        let why = match &self.order_ip {
            OrderIpState::Allowed => return false,
            OrderIpState::Refused(why) => why.clone(),
            OrderIpState::Unknown | OrderIpState::Asking => {
                "checking with Dhan whether it takes orders from here; try again in a moment".into()
            }
        };
        self.check_order_ip();
        self.toast(ToastLevel::Info, why);
        true
    }

    /// Asks Dhan whether it takes orders from this address.
    pub(in crate::tui) fn check_order_ip(&mut self) {
        if self.client.is_dhan() && self.order_ip != OrderIpState::Asking {
            self.order_ip = OrderIpState::Asking;
            data::spawn_check_order_ip(self.client.clone(), self.events_tx.clone());
        }
    }

    /// Whether a new order for this exchange is refused, after saying why.
    pub(in crate::tui::app) fn untradable(&mut self, exchange: &str) -> bool {
        let why = teji_client::dhan::untradable(exchange).filter(|_| self.client.is_dhan());
        if let Some(why) = why {
            self.toast(ToastLevel::Info, why);
        }
        why.is_some()
    }

    /// Whether teji has no alerts yet, after saying so.
    pub(in crate::tui::app) fn deleting_alerts_disabled<'a>(
        &mut self,
        uuids: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        // Nothing is asked of Dhan to delete an alert on this computer.
        let local = self.client.is_dhan() && uuids.into_iter().all(is_local);
        !local && self.cancelling_disabled()
    }

    pub(in crate::tui::app) fn auth_expired(&mut self) -> bool {
        if let Some(reason) = &self.ws_fatal {
            let message = if reason == super::SESSION_EXPIRED || reason == "TokenException" {
                "auth expired, run `teji auth login`".to_string()
            } else {
                reason.clone()
            };
            self.toast(ToastLevel::Error, message);
            return true;
        }
        false
    }

    /// Counts a change sent to the account until its result arrives, so that the
    /// session can wait for it.
    pub(in crate::tui::app) fn begin_write(&mut self) {
        self.writes_in_flight += 1;
    }

    pub fn has_writes_in_flight(&self) -> bool {
        self.writes_in_flight > 0
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each action keeps what it sends in one place"
    )]
    pub(in crate::tui::app) fn dispatch(
        &mut self,
        action: PendingAction,
    ) -> Result<(), PendingAction> {
        // Dhan has no watchlists, so teji keeps them on this computer.
        let local = self.client.is_dhan()
            && match &action {
                PendingAction::DeleteWatchlist { .. } => true,
                PendingAction::DeleteAlert { uuid, .. } => is_local(uuid),
                PendingAction::DeleteAlerts { uuids } => uuids.iter().all(|uuid| is_local(uuid)),
                _ => false,
            };
        if action.effect() == ConfirmEffect::BrokerRequest && !local {
            // Dhan asks for no static IP for US orders.
            let any_address = matches!(
                action,
                PendingAction::CancelOrders { .. }
                    | PendingAction::CancelSuper { .. }
                    | PendingAction::PlaceUs { .. }
                    | PendingAction::CancelUs { .. }
                    | PendingAction::DeleteGtt { .. }
                    | PendingAction::DeleteGtts { .. }
                    | PendingAction::DeleteAlert { .. }
                    | PendingAction::DeleteAlerts { .. }
            );
            if self.cancelling_disabled() || (!any_address && self.order_ip_locked()) {
                return Err(action);
            }
            self.pending_action = true;
        }
        // Deleting an alert on this computer reports a result too. `send_mutation` counts
        // a watchlist change.
        if action.effect() == ConfirmEffect::BrokerRequest
            && !matches!(action, PendingAction::DeleteWatchlist { .. })
        {
            self.begin_write();
        }
        let client = self.client.clone();
        let tx = self.events_tx.clone();
        match action {
            PendingAction::SetAlertStatus {
                uuid,
                label,
                status,
                alert_type,
            } => {
                self.alert_writes.sent(uuid.clone());
                data::spawn_set_alert_status(client, tx, uuid, label, status, alert_type, true);
            }
            PendingAction::Logout => self.should_logout = true,
            PendingAction::DiscardAlertDraft => {
                self.modals.pop();
            }
            PendingAction::DeleteNote { id, label } => self.delete_note(id, &label),
            PendingAction::DeleteWorkspace { slot, name } => self.delete_workspace(slot, &name),
            PendingAction::DeleteWatchlist { watch, name } => self.send_mutation(
                Mutation::Delete {
                    watch: marketwatch::WatchId::from(watch.as_str()),
                    name,
                },
                marketwatch::Origin::Command,
            ),
            PendingAction::Place { variety, params } => {
                data::spawn_place_order(client, tx, variety, *params);
            }
            PendingAction::ConvertPosition { form } => {
                data::spawn_convert_position(client, tx, form);
            }
            PendingAction::Modify {
                variety,
                order_id,
                parent_order_id,
                params,
            } => {
                self.order_writes.sent(order_id.clone());
                data::spawn_modify_order(client, tx, variety, order_id, parent_order_id, *params);
            }
            PendingAction::CancelOrders { targets } => {
                data::spawn_cancel_orders(client, tx, targets);
            }
            PendingAction::DeleteGtt { trigger_id } => {
                data::spawn_delete_gtt(client, tx, trigger_id);
            }
            PendingAction::DeleteGtts { trigger_ids } => {
                data::spawn_delete_gtts(client, tx, trigger_ids);
            }
            PendingAction::PlaceSuper { form } => {
                data::spawn_place_at(client, tx, "/super/orders", form);
            }
            PendingAction::PlaceUs { form } => {
                data::spawn_place_at(client, tx, "/us/orders", form);
            }
            PendingAction::CancelSuper { order_id } => {
                // The exits go with the entry.
                let path = format!("/super/orders/{order_id}/entry");
                data::spawn_cancel_at(client, tx, path, order_id);
            }
            PendingAction::CancelUs { order_id } => {
                data::spawn_cancel_at(client, tx, format!("/us/orders/{order_id}"), order_id);
            }
            PendingAction::PlaceGtt { params } => data::spawn_place_gtt(client, tx, *params),
            PendingAction::ModifyGtt { trigger_id, params } => {
                self.gtt_writes.sent(trigger_id);
                data::spawn_modify_gtt(client, tx, trigger_id, *params);
            }
            PendingAction::DeleteAlert { uuid, label } => {
                data::spawn_delete_alert(client, tx, uuid, label);
            }
            PendingAction::DeleteAlerts { uuids } => data::spawn_delete_alerts(client, tx, uuids),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{char_key, mock_app, server_alert};
    use super::super::{App, PaneId};
    use crate::tui::data::CancelOrderTarget;
    use crate::tui::event::AppEvent;
    use crate::tui::marketwatch::{Mutation, WatchId};
    use crate::tui::ticket::PendingAction;
    use std::time::Duration;
    use teji_client::{
        AlertStatus, AlertType, Exchange, GttParams, GttTrigger, GttTriggerParams, OrderParams,
        TransactionType, Variety,
    };

    fn gtt() -> GttParams {
        let leg = GttTriggerParams::new(90.0, 90.0, 1);
        GttParams::new(
            "INFY",
            Exchange::Nse,
            100.0,
            TransactionType::Sell,
            GttTrigger::Single(leg),
        )
    }

    fn confirmed_actions() -> Vec<PendingAction> {
        let order = || Box::new(OrderParams::new().quantity(1));
        vec![
            PendingAction::Place {
                variety: Variety::Regular,
                params: order(),
            },
            PendingAction::Modify {
                variety: Variety::Regular,
                order_id: "1".into(),
                parent_order_id: None,
                params: order(),
            },
            PendingAction::CancelOrders {
                targets: vec![CancelOrderTarget {
                    parent_order_id: None,
                    variety: "regular".into(),
                    order_id: "1".into(),
                }],
            },
            PendingAction::ConvertPosition { form: Vec::new() },
            PendingAction::PlaceSuper { form: Vec::new() },
            PendingAction::CancelSuper {
                order_id: "1".into(),
            },
            PendingAction::PlaceUs { form: Vec::new() },
            PendingAction::CancelUs {
                order_id: "1".into(),
            },
            PendingAction::PlaceGtt {
                params: Box::new(gtt()),
            },
            PendingAction::ModifyGtt {
                trigger_id: 1,
                params: Box::new(gtt()),
            },
            PendingAction::DeleteGtt { trigger_id: 1 },
            PendingAction::DeleteGtts {
                trigger_ids: vec![1, 2],
            },
            PendingAction::SetAlertStatus {
                uuid: "U".into(),
                label: "INFY".into(),
                status: AlertStatus::Enabled,
                alert_type: AlertType::Ato,
            },
            PendingAction::DeleteAlert {
                uuid: "U".into(),
                label: "INFY".into(),
            },
            PendingAction::DeleteAlerts {
                uuids: vec!["U".into()],
            },
            PendingAction::DeleteWatchlist {
                watch: "W1".into(),
                name: "default".into(),
            },
        ]
    }

    /// Leaving the session waits for the changes it counted and shows their
    /// results. One that is not counted is lost, and one whose result is not
    /// known would keep the session waiting.
    async fn assert_waited_for(name: &str, start: impl FnOnce(&mut App)) {
        let server = httpmock::MockServer::start_async().await;
        server
            .mock_async(|_, then| {
                then.status(200).json_body(serde_json::json!({
                    "status": "success",
                    "data": { "order_id": "1", "trigger_id": 1 },
                }));
            })
            .await;
        let (mut app, mut events) = mock_app(&server);
        app.watch.test_set_reachable();

        start(&mut app);
        assert!(app.has_writes_in_flight(), "{name}: not counted");

        let result = async {
            loop {
                match events.recv().await.expect("the event channel is open") {
                    AppEvent::Data(event) if event.is_write_result() => break event,
                    _ => {}
                }
            }
        };
        let event = tokio::time::timeout(Duration::from_secs(5), result)
            .await
            .unwrap_or_else(|_| panic!("{name}: no event counts as its result"));
        app.on_event(AppEvent::Data(event));
        assert!(!app.has_writes_in_flight(), "{name}: still counted");
        assert_eq!(app.take_unread_results().len(), 1, "{name}: no message");
        assert!(app.take_unread_results().is_empty(), "{name}: shown twice");
    }

    #[tokio::test]
    async fn the_session_waits_for_every_confirmed_action() {
        for action in confirmed_actions() {
            let name = format!("{action:?}");
            assert_waited_for(&name, |app| assert!(app.dispatch(action).is_ok())).await;
        }
    }

    #[tokio::test]
    async fn the_session_waits_for_changes_that_need_no_review() {
        assert_waited_for("alert toggle", |app| {
            app.set_alerts(vec![server_alert("INFY", "NSE", ">=", 100.0)]);
            app.show_pane(PaneId::OrdersAlerts);
            app.on_key(char_key('r'));
        })
        .await;
        assert_waited_for("watchlist rename", |app| {
            app.send_mutation(
                Mutation::Rename {
                    watch: WatchId::from("W1"),
                    name: "new".into(),
                },
                super::marketwatch::Origin::Command,
            );
        })
        .await;
    }
}
