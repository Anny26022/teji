use super::layout::modal_block;
use crate::tui::app::App;
use crate::tui::company::Company;
use crate::tui::format;
use crate::tui::ui::centered;
use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

const LABEL_W: usize = 18;
const WIDTH: u16 = 62;

pub(super) fn draw_company(frame: &mut Frame, app: &App, company: &Company) {
    let message = |text: &str, style| vec![Line::styled(text.to_owned(), style)];
    let lines = match &company.facts {
        None => message("Loading…", format::dim()),
        Some(Err(error)) => message(error, Style::default().fg(format::error())),
        Some(Ok(facts)) if facts.is_empty() => {
            message("Dhan has no details of this company", format::dim())
        }
        Some(Ok(facts)) => facts
            .iter()
            .map(|(label, value)| {
                Line::from(vec![
                    Span::styled(format!("{label:<LABEL_W$}"), format::dim()),
                    Span::raw(value.clone()),
                ])
            })
            .collect(),
    };
    // An error can take a few lines.
    let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX).max(4);
    let area = centered(
        frame.area(),
        WIDTH,
        rows.saturating_add(2).min(frame.area().height),
    );
    let inner = modal_block(
        frame,
        app,
        area,
        format!(" {} ", company.name),
        Style::default().fg(format::accent()),
    );
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}
