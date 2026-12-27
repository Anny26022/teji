//! What Dhan says about a company, in a window over the watchlist.

use crate::commands::dhan::company_facts;
use crate::tui::data::{self, DataEvent, api_err};
use crate::tui::event::AppEvent;
use teji_client::{Request, TejiClient};
use tokio::sync::mpsc;

type Facts = Vec<(&'static str, String)>;

#[derive(Debug)]
pub struct Company {
    /// Such as `NSE:INFY`.
    pub name: String,
    /// `None` until Dhan answers.
    pub facts: Option<Result<Facts, String>>,
}

#[derive(Debug)]
pub struct Event {
    pub name: String,
    pub result: Result<Facts, String>,
}

impl Company {
    pub fn load(name: String, client: TejiClient, tx: mpsc::Sender<AppEvent>) -> Self {
        let asked = name.clone();
        tokio::spawn(async move {
            let request = Request::get("/company").query([("i", asked.as_str())]);
            let reply = client.call(request).raw().await;
            let event = Event {
                name: asked,
                result: reply.map(|reply| company_facts(&reply)).map_err(api_err),
            };
            data::send(&tx, DataEvent::Company(event)).await;
        });
        Self { name, facts: None }
    }
}
