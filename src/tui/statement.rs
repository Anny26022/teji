//! Past trades, the ledger, super orders, news and US stocks, which the Trades workspace shows on Dhan.

use crate::commands::statement as report;
use crate::tui::data::{self, DataEvent, api_err};
use crate::tui::event::AppEvent;
use serde_json::Value;
use std::time::{Duration, Instant};
use teji_client::{Request, TejiClient};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Trades,
    Ledger,
    Supers,
    News,
    UsHoldings,
    UsOrders,
}

const SECTIONS: usize = Section::ALL.len();

impl Section {
    pub const ALL: [Self; 6] = [
        Self::Trades,
        Self::Ledger,
        Self::Supers,
        Self::News,
        Self::UsHoldings,
        Self::UsOrders,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Trades => "Trades",
            Self::Ledger => "Ledger",
            Self::Supers => "Super orders",
            Self::News => "News",
            Self::UsHoldings => "US shares",
            Self::UsOrders => "US orders",
        }
    }

    pub fn step(self, delta: isize) -> Self {
        let count = Self::ALL.len().cast_signed();
        let next = (self as usize).cast_signed() + delta;
        Self::ALL[next.rem_euclid(count).unsigned_abs()]
    }

    /// Whether it changes by itself, so that it is read again while it is on screen.
    fn moves(self) -> bool {
        matches!(self, Self::Supers | Self::UsHoldings | Self::UsOrders)
    }

    /// Whether it goes back a number of days.
    pub fn has_range(self) -> bool {
        matches!(self, Self::Trades | Self::Ledger)
    }
}

/// How far back the reports go, in days.
const RANGES: [u16; 3] = [30, 90, 365];
const AGAIN_AFTER: Duration = Duration::from_secs(10);
const NEWS_ROWS: u16 = 50;

#[derive(Debug, Default)]
pub struct Report {
    /// The newest first. `None` until the first reply.
    pub rows: Option<Vec<Value>>,
    pub error: Option<String>,
}

#[derive(Debug)]
pub struct Event {
    section: Section,
    /// The range that was asked for. A reply for another one is out of date.
    days: u16,
    result: Result<Vec<Value>, String>,
}

#[cfg(test)]
impl Event {
    pub fn test(section: Section, days: u16, result: Result<Vec<Value>, String>) -> Self {
        Self {
            section,
            days,
            result,
        }
    }
}

#[derive(Debug)]
pub struct State {
    pub section: Section,
    days: u16,
    reports: [Report; SECTIONS],
    asked: [Option<Instant>; SECTIONS],
}

impl Default for State {
    fn default() -> Self {
        Self {
            section: Section::default(),
            days: RANGES[0],
            reports: Default::default(),
            asked: Default::default(),
        }
    }
}

impl State {
    pub fn report(&self) -> &Report {
        &self.reports[self.section as usize]
    }

    pub fn days(&self) -> u16 {
        self.days
    }

    /// Whether the section on screen has to be read.
    pub fn due(&self) -> bool {
        match self.asked[self.section as usize] {
            Some(asked) => self.section.moves() && asked.elapsed() >= AGAIN_AFTER,
            None => true,
        }
    }

    /// Has what orders change read again, after one was placed or cancelled.
    pub fn orders_changed(&mut self) {
        for section in Section::ALL.into_iter().filter(|section| section.moves()) {
            self.asked[section as usize] = None;
        }
    }

    /// Moves to the next range and drops the rows of the last one.
    pub fn next_range(&mut self) {
        self.days = crate::util::cycle_next(&RANGES, self.days);
        for section in [Section::Trades, Section::Ledger] {
            self.reports[section as usize] = Report::default();
            self.asked[section as usize] = None;
        }
    }

    /// Reads the section on screen.
    pub fn load(&mut self, client: &TejiClient, tx: &mpsc::Sender<AppEvent>) {
        let section = self.section;
        self.asked[section as usize] = Some(Instant::now());
        let (client, tx, days) = (client.clone(), tx.clone(), self.days);
        tokio::spawn(async move {
            let result = fetch(&client, section, days).await;
            let event = Event {
                section,
                days,
                result,
            };
            data::send(&tx, DataEvent::Statement(event)).await;
        });
    }

    /// Returns the error to show, if there is one. Rows that are already on
    /// screen stay there.
    pub fn apply(&mut self, event: Event) -> Option<String> {
        if event.section.has_range() && event.days != self.days {
            return None;
        }
        let report = &mut self.reports[event.section as usize];
        match event.result {
            Ok(rows) => {
                *report = Report {
                    rows: Some(rows),
                    error: None,
                };
                None
            }
            Err(error) => {
                report.error = Some(error.clone());
                Some(format!("{}: {error}", event.section.title()))
            }
        }
    }
}

async fn list(client: &TejiClient, request: Request) -> anyhow::Result<Vec<Value>> {
    let reply = client.call(request).raw().await?;
    Ok(reply.as_array().cloned().unwrap_or_default())
}

async fn fetch(client: &TejiClient, section: Section, days: u16) -> Result<Vec<Value>, String> {
    let (from, to) = report::last_days(days);
    let rows = match section {
        Section::Trades => report::fetch_trades(client, &from, &to).await,
        Section::Ledger => report::fetch_ledger(client, &from, &to).await,
        Section::Supers => list(client, Request::get("/super/orders")).await,
        Section::News => {
            let request = Request::get("/news").query([("limit", NEWS_ROWS.to_string())]);
            list(client, request).await
        }
        Section::UsHoldings => list(client, Request::get("/v2/globalstocks/holdings")).await,
        Section::UsOrders => list(client, Request::get("/v2/globalstocks/orders")).await,
    };
    let mut rows = rows.map_err(api_err)?;
    let key = match section {
        Section::Trades => "time",
        Section::Ledger => "date",
        Section::Supers => "order_timestamp",
        Section::News => "published_at",
        Section::UsOrders => "createTime",
        Section::UsHoldings => return Ok(rows),
    };
    // Dhan lists the oldest first. Entries of one moment keep their order, reversed.
    rows.reverse();
    rows.sort_by(|a, b| b[key].as_str().cmp(&a[key].as_str()));
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(days: u16, result: Result<Vec<Value>, String>) -> Event {
        Event::test(Section::Trades, days, result)
    }

    #[test]
    fn a_reply_for_another_range_is_dropped_and_an_error_keeps_the_rows() {
        let mut state = State::default();
        assert_eq!(state.apply(event(30, Ok(vec![json!({})]))), None);
        assert!(state.apply(event(30, Err("offline".into()))).is_some());
        assert_eq!(state.report().rows.as_ref().map(Vec::len), Some(1));
        assert_eq!(state.report().error.as_deref(), Some("offline"));
        state.next_range();
        assert_eq!(state.days(), 90);
        assert!(state.report().rows.is_none());
        assert_eq!(state.apply(event(30, Ok(vec![json!({})]))), None);
        assert!(state.report().rows.is_none(), "that was the last range");
    }
}
