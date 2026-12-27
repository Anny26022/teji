//! Plays past candles back on the same chart that live prices use.

use super::data::{Candle, ChartInterval};
use super::indicators::{ChartIndicator, series};
use super::ui::{ChartRequest, draw_chart};
use super::{format, restore_terminal, setup_terminal};
use crate::commands::expired::Bar;
use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::text::Line;
use serde_json::json;
use std::time::{Duration, Instant};

/// Candles a second.
const SPEEDS: [u32; 5] = [1, 2, 5, 10, 30];

struct Replay<'a> {
    title: &'a str,
    interval: ChartInterval,
    bars: &'a [Bar],
    candles: Vec<Candle>,
    /// The last candle on screen.
    at: usize,
    speed: usize,
    playing: bool,
}

impl<'a> Replay<'a> {
    fn new(title: &'a str, interval: &str, bars: &'a [Bar]) -> Result<Self> {
        let interval = match interval {
            "5" => ChartInterval::M5,
            "15" => ChartInterval::M15,
            "60" => ChartInterval::H1,
            _ => ChartInterval::M1,
        };
        let candles = bars
            .iter()
            .map(|bar| {
                serde_json::from_value(json!({
                    "date": bar.time.replace("+0530", "+05:30"),
                    "open": bar.open,
                    "high": bar.high,
                    "low": bar.low,
                    "close": bar.close,
                    "volume": bar.volume.max(0),
                    "oi": bar.oi,
                }))
            })
            .collect::<serde_json::Result<_>>()
            .context("Dhan sent a candle without a time")?;
        Ok(Self {
            title,
            interval,
            bars,
            candles,
            at: 0,
            speed: 1,
            playing: true,
        })
    }

    fn step(&mut self, by: isize) {
        self.at = self
            .at
            .saturating_add_signed(by)
            .min(self.bars.len().saturating_sub(1));
        self.playing &= self.at + 1 < self.bars.len();
    }

    /// Whether to go on after this key.
    fn key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Char('q') | KeyCode::Esc => return false,
            KeyCode::Char(' ') => {
                if self.at + 1 >= self.bars.len() {
                    self.at = 0;
                }
                self.playing = !self.playing;
            }
            KeyCode::Right | KeyCode::Char('l') => self.step(1),
            KeyCode::Left | KeyCode::Char('h') => {
                self.playing = false;
                self.step(-1);
            }
            KeyCode::Up | KeyCode::Char('k') => self.speed = (self.speed + 1).min(SPEEDS.len() - 1),
            KeyCode::Down | KeyCode::Char('j') => self.speed = self.speed.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') => self.at = 0,
            KeyCode::End | KeyCode::Char('G') => self.step(isize::MAX),
            _ => {}
        }
        true
    }

    fn draw(&self, frame: &mut Frame) {
        let [title, facts, chart, keys] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        frame.render_widget(Line::styled(self.title, format::title_style()), title);
        if let (Some(first), Some(bar)) = (self.bars.first(), self.bars.get(self.at)) {
            let change = bar.close - first.open;
            frame.render_widget(
                format!(
                    "{}  price {:.2}  {change:+.2} ({:+.1}%) since the open  spot {:.2}  strike {}",
                    bar.time.get(11..16).unwrap_or_default(),
                    bar.close,
                    change / first.open * 100.0,
                    bar.spot,
                    bar.strike,
                ),
                facts,
            );
        }
        let candles = &self.candles[..(self.at + 1).min(self.candles.len())];
        draw_chart(
            frame,
            chart,
            ChartRequest {
                token: 0,
                candles: Some(candles),
                cursor: None,
                hover: None,
                interval: self.interval,
                loading: false,
                ltp: None,
                show_volume: true,
                indicator: ChartIndicator::None,
                series: &series(ChartIndicator::None, candles),
            },
        );
        let state = if self.playing { "pause" } else { "play" };
        frame.render_widget(
            Line::styled(
                format!(
                    "space:{state}  ←/→:step  ↑/↓:speed ({} a second)  g/G:start/end  q:quit",
                    SPEEDS[self.speed]
                ),
                format::dim(),
            ),
            keys,
        );
    }
}

/// # Errors
/// Returns an error if the terminal cannot be used.
pub(crate) fn run(title: &str, interval: &str, bars: &[Bar]) -> Result<()> {
    let mut replay = Replay::new(title, interval, bars)?;
    let mut terminal = setup_terminal()?;
    let result = play(&mut terminal, &mut replay);
    restore_terminal(&mut terminal);
    result
}

fn play<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    replay: &mut Replay<'_>,
) -> Result<()>
where
    B::Error: Send + Sync + 'static,
{
    let mut last = Instant::now();
    loop {
        terminal.draw(|frame| replay.draw(frame))?;
        let pace = Duration::from_secs(1) / SPEEDS[replay.speed];
        if event::poll(pace.saturating_sub(last.elapsed()))? {
            if let Event::Key(key) = event::read()?
                && key.kind != KeyEventKind::Release
            {
                let quit =
                    key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c');
                if quit || !replay.key(key.code) {
                    return Ok(());
                }
            }
        } else {
            last = Instant::now();
            if replay.playing {
                replay.step(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn a_replay_shows_only_what_had_happened_by_then() {
        let bars: Vec<Bar> = [(15, 100.0), (16, 110.0), (17, 90.0)]
            .map(|(minute, price)| Bar {
                time: format!("2026-10-27T09:{minute}:00+0530"),
                open: 100.0,
                high: price,
                low: price,
                close: price,
                volume: 1,
                oi: 1,
                iv: None,
                spot: 25_800.5,
                strike: 25_800.0,
            })
            .into();
        let mut replay = Replay::new("NIFTY straddle", "1", &bars).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        let mut screen = |replay: &Replay<'_>| {
            terminal.draw(|frame| replay.draw(frame)).unwrap();
            terminal.backend().to_string()
        };
        assert!(replay.key(KeyCode::Right));
        let shown = screen(&replay);
        assert!(
            shown.contains("09:16  price 110.00  +10.00 (+10.0%)"),
            "{shown}"
        );
        assert!(
            shown.contains("strike 25800") && !shown.contains("90.00"),
            "{shown}"
        );
        replay.step(1);
        assert!(!replay.playing, "it stops at the last candle");
        assert!(screen(&replay).contains("space:play"));
        replay.key(KeyCode::Char(' '));
        assert_eq!((replay.at, replay.playing), (0, true));
        assert!(!replay.key(KeyCode::Char('q')));
    }
}
