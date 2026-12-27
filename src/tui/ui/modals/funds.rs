use super::layout::modal_block;
use crate::tui::app::App;
use crate::tui::format;
use crate::tui::ui::centered;
use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

const FUNDS_LABEL_W: u16 = 20;
const FUNDS_VAL_W: u16 = 16;

/// Dhan has one balance for every segment, and no split of the margin in use.
pub(super) fn funds_lines(app: &App) -> Vec<Line<'static>> {
    let label_width = usize::from(FUNDS_LABEL_W);
    let value_width = usize::from(FUNDS_VAL_W);
    let Some(funds) = app.funds.as_ref().map(|funds| &funds.equity) else {
        return vec![Line::from(Span::styled("loading funds…", format::dim()))];
    };
    [
        ("Available", funds.net),
        ("Used", funds.utilised.debits),
        ("Opening balance", funds.available.opening_balance),
        ("Collateral", funds.available.collateral),
        ("Payout blocked", funds.utilised.payout),
    ]
    .into_iter()
    .map(|(label, value)| {
        Line::from(vec![
            Span::styled(format!("{label:<label_width$}"), format::dim()),
            Span::raw(format!(
                "{:>value_width$}",
                if app.privacy {
                    format::MASK.into()
                } else {
                    format::inr(value)
                }
            )),
        ])
    })
    .collect()
}

pub(super) fn draw_funds(frame: &mut Frame, app: &App) {
    let lines = funds_lines(app);
    let box_width: u16 = FUNDS_LABEL_W + FUNDS_VAL_W + 2 + FUNDS_VAL_W + 2;
    let height = (u16::try_from(lines.len()).unwrap_or(u16::MAX) + 2).min(frame.area().height);
    let area = centered(frame.area(), box_width, height);
    let inner = modal_block(
        frame,
        app,
        area,
        " Funds ".to_string(),
        Style::default().fg(format::accent()),
    );
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod render_tests {
    use super::super::render_tests::{rendered_text, test_app};
    use super::draw_funds;

    #[test]
    fn funds_shows_the_balance_dhan_reports() {
        let mut app = test_app();
        let mut funds = crate::tui::data::test_models::funds();
        funds.equity.utilised.debits = 123.0;
        funds.equity.available.collateral = 679.0;
        app.funds = Some(funds);

        let text = rendered_text(100, 30, |frame| draw_funds(frame, &app));
        for (label, value) in [("Used", "₹123"), ("Collateral", "₹679")] {
            assert!(
                text.lines()
                    .any(|row| row.contains(label) && row.contains(value)),
                "{label} {value}:\n{text}"
            );
        }
    }
}
