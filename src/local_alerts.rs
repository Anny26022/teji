//! Alerts in a private file on this computer. Each of Dhan's own must place an order,
//! so the ones that only tell the user are kept and watched here, while teji is open.

use crate::tui::format::datetime_ist_string;
use crate::util::{lock_file, read_json, save_json_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use teji_client::dhan::LocalStore;
use teji_client::{Body, Request};

/// Dhan's conditional orders have plain numbers, so the two kinds cannot be mixed up.
const PREFIX: &str = "local-";
/// Kite allows more, but each of these is checked on every price.
const MOST: usize = 200;
/// How many times an alert went off are remembered.
const MOST_HISTORY: usize = 100;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    next_id: u64,
    alerts: Vec<Kept>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    uuid: String,
    name: String,
    enabled: bool,
    condition: Condition,
    created_at: String,
    updated_at: String,
    /// Newest first.
    fired: Vec<Fired>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Condition {
    lhs_exchange: String,
    lhs_tradingsymbol: String,
    lhs_attribute: String,
    operator: String,
    rhs_type: String,
    rhs_constant: f64,
    rhs_exchange: Option<String>,
    rhs_tradingsymbol: Option<String>,
    rhs_attribute: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Fired {
    at: String,
    value: f64,
}

/// Answers alert requests from the file at `path`.
pub(crate) fn local(path: PathBuf) -> LocalStore {
    LocalStore::new(move |request| {
        let path = path.clone();
        async move {
            tokio::task::spawn_blocking(move || answer(&path, &request))
                .await
                .map_err(|err| err.to_string())?
        }
    })
}

/// Whether an alert is one of these. A conditional order at Dhan has a plain number.
pub(crate) fn is_local(uuid: &str) -> bool {
    uuid.starts_with(PREFIX)
}

/// Records that an alert went off, and switches it off. The answer is `false` when it
/// was already off, such as when another teji was first.
pub(crate) fn fired_request(uuid: &str, value: f64) -> Request {
    Request::post(format!("/alerts/{uuid}/fired")).form([("value", value.to_string())])
}

fn answer(path: &Path, request: &Request) -> Result<Value, String> {
    let _lock = lock_file(path)?;
    let mut saved: Saved = read_json(path)?;
    if request.method() == "GET" {
        return saved.get(request);
    }
    let reply = saved.change(request)?;
    save_json_atomic(path, &saved)?;
    Ok(reply)
}

fn now() -> String {
    datetime_ist_string(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |now| now.as_secs()),
    )
}

fn unknown() -> String {
    "that alert no longer exists".to_owned()
}

impl Saved {
    fn at(&self, uuid: &str) -> Result<usize, String> {
        self.alerts
            .iter()
            .position(|alert| alert.uuid == uuid)
            .ok_or_else(unknown)
    }

    fn get(&self, request: &Request) -> Result<Value, String> {
        let parts: Vec<&str> = request.path().split('/').skip(2).collect();
        match parts[..] {
            [] => {
                let status = request
                    .query_pairs()
                    .iter()
                    .find(|(key, _)| key == "status");
                Ok(self
                    .alerts
                    .iter()
                    .map(Kept::wire)
                    .filter(|alert| {
                        status.is_none_or(|(_, status)| alert["status"] == status.as_str())
                    })
                    .collect())
            }
            [uuid] => Ok(self.alerts[self.at(uuid)?].wire()),
            [uuid, "history"] => Ok(self.alerts[self.at(uuid)?].history()),
            _ => Err(unknown()),
        }
    }

    fn change(&mut self, request: &Request) -> Result<Value, String> {
        let parts: Vec<&str> = request.path().split('/').skip(2).collect();
        let form: HashMap<&str, &str> = match request.body() {
            Body::Form(form) => form
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect(),
            _ => HashMap::new(),
        };
        match (request.method().as_str(), &parts[..]) {
            ("POST", []) => self.create(&form),
            ("PUT", [uuid]) => {
                let at = self.at(uuid)?;
                self.alerts[at].modify(&form)?;
                Ok(self.alerts[at].wire())
            }
            ("POST", [uuid, "fired"]) => {
                let at = self.at(uuid)?;
                let value = form
                    .get("value")
                    .and_then(|value| value.parse().ok())
                    .ok_or("the value is missing")?;
                Ok(json!(self.alerts[at].fire(value)))
            }
            ("DELETE", []) => {
                let uuids: Vec<&str> = request
                    .query_pairs()
                    .iter()
                    .filter(|(key, _)| key == "uuid")
                    .map(|(_, uuid)| uuid.as_str())
                    .collect();
                for uuid in &uuids {
                    self.at(uuid)?;
                }
                if uuids.is_empty() {
                    return Err("name the alerts to delete".into());
                }
                self.alerts
                    .retain(|alert| !uuids.contains(&alert.uuid.as_str()));
                Ok(json!(true))
            }
            _ => Err("teji cannot do that with an alert".into()),
        }
    }

    fn create(&mut self, form: &HashMap<&str, &str>) -> Result<Value, String> {
        if self.alerts.len() >= MOST {
            return Err(format!("teji keeps up to {MOST} alerts; delete some first"));
        }
        self.next_id += 1;
        let now = now();
        let alert = Kept {
            uuid: format!("{PREFIX}{}", self.next_id),
            name: name(form)?,
            enabled: form.get("status") != Some(&"disabled"),
            condition: Condition::of(form)?,
            created_at: now.clone(),
            updated_at: now,
            fired: Vec::new(),
        };
        let reply = alert.wire();
        self.alerts.push(alert);
        Ok(reply)
    }
}

fn name(form: &HashMap<&str, &str>) -> Result<String, String> {
    form.get("name")
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "the alert needs a name".into())
}

impl Condition {
    fn of(form: &HashMap<&str, &str>) -> Result<Self, String> {
        let text = |key: &str| {
            form.get(key)
                .filter(|value| !value.is_empty())
                .map(|value| (*value).to_owned())
        };
        let needed = |key: &str| text(key).ok_or_else(|| format!("the alert needs {key}"));
        let rhs_type = needed("rhs_type")?;
        let constant = rhs_type == "constant";
        if !constant && rhs_type != "instrument" {
            return Err(format!("teji cannot compare with {rhs_type}"));
        }
        let other = |key| {
            if constant {
                Ok(None)
            } else {
                needed(key).map(Some)
            }
        };
        Ok(Self {
            lhs_exchange: needed("lhs_exchange")?,
            lhs_tradingsymbol: needed("lhs_tradingsymbol")?,
            lhs_attribute: needed("lhs_attribute")?,
            operator: needed("operator")?,
            rhs_constant: if constant {
                needed("rhs_constant")?
                    .parse()
                    .ok()
                    .filter(|value: &f64| value.is_finite())
                    .ok_or("the value must be a number")?
            } else {
                0.0
            },
            rhs_exchange: other("rhs_exchange")?,
            rhs_tradingsymbol: other("rhs_tradingsymbol")?,
            rhs_attribute: other("rhs_attribute")?,
            rhs_type,
        })
    }
}

impl Kept {
    fn modify(&mut self, form: &HashMap<&str, &str>) -> Result<(), String> {
        if form.get("type") == Some(&"ato") {
            return Err(
                "an alert on this computer cannot place orders. Make a new one of type ATO".into(),
            );
        }
        // Switching it on or off sends nothing else.
        if form.contains_key("lhs_exchange") {
            self.name = name(form)?;
            self.condition = Condition::of(form)?;
        }
        if let Some(status) = form.get("status") {
            self.enabled = *status == "enabled";
        }
        self.updated_at = now();
        Ok(())
    }

    fn fire(&mut self, value: f64) -> bool {
        if !self.enabled {
            return false;
        }
        self.enabled = false;
        self.updated_at = now();
        self.fired.insert(
            0,
            Fired {
                at: self.updated_at.clone(),
                value,
            },
        );
        self.fired.truncate(MOST_HISTORY);
        true
    }

    fn wire(&self) -> Value {
        let mut alert = json!(self.condition);
        for (key, value) in [
            ("type", json!("simple")),
            ("user_id", json!("")),
            ("uuid", json!(self.uuid)),
            ("name", json!(self.name)),
            (
                "status",
                json!(if self.enabled { "enabled" } else { "disabled" }),
            ),
            (
                "disabled_reason",
                match self.fired.first() {
                    Some(fired) if !self.enabled && fired.at == self.updated_at => {
                        json!(format!("Triggered at {}", fired.value))
                    }
                    _ => Value::Null,
                },
            ),
            ("alert_count", json!(self.fired.len())),
            ("created_at", json!(self.created_at)),
            ("updated_at", json!(self.updated_at)),
            ("basket", Value::Null),
        ] {
            alert[key] = value;
        }
        alert
    }

    fn history(&self) -> Value {
        let condition = &self.condition;
        let against = match (&condition.rhs_exchange, &condition.rhs_tradingsymbol) {
            (Some(exchange), Some(symbol)) => format!(
                "{}({exchange}:{symbol})",
                condition.rhs_attribute.as_deref().unwrap_or_default()
            ),
            _ => condition.rhs_constant.to_string(),
        };
        self.fired
            .iter()
            .map(|fired| {
                json!({
                    "uuid": self.uuid,
                    "type": "simple",
                    "meta": [],
                    "condition": format!(
                        "{}({}:{}) {} {against}, at {}",
                        condition.lhs_attribute,
                        condition.lhs_exchange,
                        condition.lhs_tradingsymbol,
                        condition.operator,
                        fired.value,
                    ),
                    "created_at": fired.at,
                    "order_meta": null,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use teji_client::{Alert, AlertHistory, AlertParams, AlertRhsType, AlertType};

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let name = format!("teji-alerts-{}", uuid::Uuid::new_v4());
            let folder = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn params(level: f64) -> AlertParams {
        AlertParams::new(
            "INFY target",
            AlertType::Simple,
            "NSE",
            "INFY",
            "LastTradedPrice",
            teji_client::AlertOperator::Ge,
            AlertRhsType::Constant,
        )
        .rhs_constant(level)
    }

    fn list(path: &Path) -> Vec<Alert> {
        let all = answer(path, &Request::get("/alerts")).unwrap();
        serde_json::from_value(all).unwrap()
    }

    #[test]
    fn an_alert_is_kept_goes_off_once_and_can_be_switched_on_again() {
        let folder = Folder::new();
        let path = folder.0.join("alerts.json");
        assert!(list(&path).is_empty());
        let client = teji_client::TejiClient::builder("x").build().unwrap();
        let create = client.create_alert(params(1500.5)).request().clone();
        let made: Alert = serde_json::from_value(answer(&path, &create).unwrap()).unwrap();
        assert_eq!(made.uuid, "local-1");
        answer(&path, &create).unwrap();
        assert_eq!(list(&path).len(), 2);

        let fire = fired_request("local-1", 1501.0);
        assert_eq!(answer(&path, &fire).unwrap(), true);
        assert_eq!(answer(&path, &fire).unwrap(), false, "it is off now");
        let after = &list(&path)[0];
        assert_eq!(after.alert_count, 1);
        assert_eq!(after.disabled_reason.as_deref(), Some("Triggered at 1501"));
        assert_eq!(after.status, teji_client::AlertStatus::Disabled);
        let on = Request::put("/alerts/local-1").form([("status", "enabled"), ("type", "simple")]);
        answer(&path, &on).unwrap();
        assert_eq!(list(&path)[0].status, teji_client::AlertStatus::Enabled);
        assert_eq!(answer(&path, &fire).unwrap(), true);
        let history = answer(&path, &Request::get("/alerts/local-1/history")).unwrap();
        let history: Vec<AlertHistory> = serde_json::from_value(history).unwrap();
        assert_eq!(history.len(), 2);
        assert!(
            history[0]
                .condition
                .contains("LastTradedPrice(NSE:INFY) >= 1500.5")
        );

        let change = client
            .modify_alert("local-2", params(1600.0))
            .request()
            .clone();
        answer(&path, &change).unwrap();
        assert_eq!(list(&path)[1].rhs_constant.to_bits(), 1600.0_f64.to_bits());
        let gone = |uuid: &str| Request::delete("/alerts").query([("uuid", uuid)]);
        answer(&path, &gone("local-1")).unwrap();
        assert!(answer(&path, &gone("local-1")).is_err());
        assert!(answer(&path, &Request::delete("/alerts")).is_err());
        // An ID is never used again.
        let next = answer(&path, &create).unwrap();
        assert_eq!(next["uuid"], "local-3");
    }

    #[test]
    fn a_damaged_file_is_an_error_and_stays_as_it_is() {
        let folder = Folder::new();
        let path = folder.0.join("alerts.json");
        std::fs::write(&path, "{").unwrap();
        assert!(answer(&path, &fired_request("local-1", 1.0)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    }
}
