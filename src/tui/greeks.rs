//! Implied volatility and the Greeks for the option chain, which Dhan works out and
//! Kite does not have.

use crate::chain_totals::{Interest, Totals, totals};
use crate::tui::data::{self, DataEvent, api_err};
use crate::tui::event::AppEvent;
use serde::Deserialize;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use teji_client::{Request, TejiClient};
use tokio::sync::mpsc;

/// Dhan answers one request every three seconds, and the command line may ask too.
const EVERY: Duration = Duration::from_secs(5);

/// Dhan has no volatility for an option that hardly trades, so any of these may be missing.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct Greeks {
    pub iv: Option<f64>,
    pub delta: Option<f64>,
    pub gamma: Option<f64>,
    pub theta: Option<f64>,
    pub vega: Option<f64>,
    #[serde(flatten)]
    pub interest: Interest,
}

/// What the chain shows beside the prices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Prices,
    Greeks,
    /// Open interest by strike, and its change today.
    Interest,
}

impl View {
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Prices => Self::Greeks,
            Self::Greeks => Self::Interest,
            Self::Interest => Self::Prices,
        }
    }
}

/// The chain to ask about.
#[derive(Debug, Clone, PartialEq)]
pub struct Of {
    pub underlying: u32,
    pub exchange: String,
    pub expiry: String,
}

#[derive(Debug)]
pub struct Event {
    of: Of,
    result: Result<HashMap<String, Greeks>, String>,
}

#[derive(Debug, Default)]
pub struct State {
    pub view: View,
    pub totals: Totals,
    pub error: Option<String>,
    of: Option<Of>,
    legs: HashMap<u32, Greeks>,
    asked: Option<Instant>,
}

impl State {
    pub fn leg(&self, token: u32) -> Greeks {
        self.legs.get(&token).copied().unwrap_or_default()
    }

    /// Asks again when the last answer is old, or at once for another chain.
    pub fn refresh(&mut self, of: Of, client: &TejiClient, tx: &mpsc::Sender<AppEvent>) {
        let same = self.of.as_ref() == Some(&of);
        if same && self.asked.is_some_and(|asked| asked.elapsed() < EVERY) {
            return;
        }
        if !same {
            self.legs.clear();
            self.totals = Totals::default();
            self.error = None;
        }
        self.of = Some(of.clone());
        self.asked = Some(Instant::now());
        let (client, tx) = (client.clone(), tx.clone());
        tokio::spawn(async move {
            let request = Request::get("/option-chain").query([
                ("token", of.underlying.to_string()),
                ("exchange", of.exchange.clone()),
                ("expiry", of.expiry.clone()),
            ]);
            let result = client.call(request).raw().await.map_err(api_err);
            let result = result
                .and_then(|reply| serde_json::from_value(reply).map_err(|err| err.to_string()));
            data::send(&tx, DataEvent::Greeks(Event { of, result })).await;
        });
    }

    pub fn apply(&mut self, event: Event) {
        if self.of.as_ref() != Some(&event.of) {
            return;
        }
        match event.result {
            Ok(legs) => {
                self.error = None;
                self.legs = legs
                    .into_iter()
                    .filter_map(|(token, greeks)| Some((token.parse().ok()?, greeks)))
                    .collect();
                let all: Vec<Interest> = self.legs.values().map(|leg| leg.interest).collect();
                self.totals = totals(&all);
            }
            // Old numbers would look current.
            Err(error) => {
                self.legs.clear();
                self.totals = Totals::default();
                self.error = Some(error);
            }
        }
    }
}
