//! Twenty levels of depth for the instrument on screen, from a feed of its own.

use crate::tui::event::AppEvent;
use teji_client::TejiClient;
use teji_client::ticker::{DhanFeed, DhanUpdate, FeedEvent, MarketDepth};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

#[derive(Debug)]
pub struct Event {
    token: u32,
    /// `None` while the feed is away, when the last book may be out of date.
    book: Result<Option<MarketDepth>, String>,
}

#[derive(Debug, Default)]
pub struct State {
    pub on: bool,
    token: Option<u32>,
    book: Option<MarketDepth>,
    task: Option<JoinHandle<()>>,
}

impl State {
    pub fn book(&self, token: u32) -> Option<&MarketDepth> {
        self.book.as_ref().filter(|_| self.token == Some(token))
    }

    /// Follows `token`, or closes the feed for `None`.
    pub fn follow(&mut self, token: Option<u32>, client: &TejiClient, tx: &mpsc::Sender<AppEvent>) {
        let token = token.filter(|_| self.on);
        if self.token == token {
            return;
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.token = token;
        self.book = None;
        let Some(token) = token else { return };
        let (client, tx) = (client.clone(), tx.clone());
        self.task = Some(tokio::spawn(async move {
            let send = |book| tx.send(AppEvent::DeepDepth(Event { token, book }));
            let mut updates =
                match crate::commands::stream::open_feed(&client, DhanFeed::Depth20, &[token]) {
                    Ok(updates) => updates,
                    Err(error) => {
                        let _ = send(Err(error.to_string())).await;
                        return;
                    }
                };
            while let Some(update) = updates.recv().await {
                let book = match update {
                    FeedEvent::Update(DhanUpdate::Tick(tick)) => Ok(tick.depth),
                    FeedEvent::Reconnecting(_) => Ok(None),
                    FeedEvent::Closed(reason) => Err(reason.to_string()),
                    _ => continue,
                };
                if send(book).await.is_err() {
                    return;
                }
            }
        }));
    }

    #[cfg(test)]
    pub fn set_for_test(
        &mut self,
        token: u32,
        book: Result<Option<MarketDepth>, String>,
    ) -> Option<String> {
        self.token = Some(token);
        self.apply(Event { token, book })
    }

    /// Takes in the news, and returns why the feed was refused.
    pub fn apply(&mut self, event: Event) -> Option<String> {
        if self.token != Some(event.token) {
            return None;
        }
        match event.book {
            Ok(book) => {
                self.book = book;
                None
            }
            Err(reason) => {
                *self = Self::default();
                Some(reason)
            }
        }
    }
}
