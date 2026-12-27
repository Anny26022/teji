use super::{CANCEL, TOO_SMALL};
use crate::tui::app::App;
use crate::tui::form::ModalField;
use crate::tui::format;
use crate::tui::ui::forms::{self, FormItem, FormRow, Segment};
use crate::tui::ui::{always, nav};
use crate::tui::us_ticket::{UsField, UsTicket};
use ratatui::Frame;
use ratatui::style::{Modifier, Style};

pub(in crate::tui::ui) fn us_ticket_footer() -> &'static forms::FormFooter {
    const {
        &forms::FormFooter {
            help: &["Tab/Shift-Tab Field", "Left/Right Choose", "Type a value"],
            actions: &[
                forms::FormAction {
                    key: "Enter",
                    label: "Review order",
                    kind: forms::ActionKind::Primary,
                },
                CANCEL,
            ],
            hints: &[
                nav(&["Tab:field", "←→/space:choose"]),
                always(&["Enter:review order", "Esc:cancel"]),
            ],
        }
    }
}

pub(super) fn draw_us_ticket(frame: &mut Frame, state: &UsTicket, app: &App) {
    let area = frame.area();
    let row = |field, row: FormRow| {
        FormItem::Row(row.issue(forms::issue_for(state.issue.as_ref(), field)))
    };
    let well = |field, label, value: &str| {
        let well = FormRow::well(ModalField::Us(field), label, value, state.focus == field);
        row(field, well)
    };
    let choice = |field, label, options: [&str; 2], second: bool| {
        let options = [false, true]
            .into_iter()
            .zip(options)
            .map(|(at, label)| Segment::new(label, at == second))
            .collect();
        let focused = state.focus == field;
        row(
            field,
            FormRow::segments(ModalField::Us(field), label, options, focused),
        )
    };
    let mut items = vec![
        FormItem::Section("Order".to_owned()),
        well(UsField::Symbol, "Symbol", &state.symbol),
        choice(UsField::Side, "Side", ["Buy", "Sell"], state.sell),
        choice(UsField::Unit, "In", ["Dollars", "Shares"], state.shares),
        well(
            UsField::Size,
            if state.shares { "Shares" } else { "Dollars" },
            &state.size,
        ),
        well(UsField::Price, "Limit price", &state.price),
        FormItem::Note("Without a limit price it is a market order.".to_owned()),
    ];
    forms::general_issue(&mut items, state.issue.as_ref());

    let plan = forms::BodyPlan::new(&items, forms::content_width(area), forms::stacked(area));
    let layout = forms::ModalLayout::measure(area, plan.rows());
    let color = if state.sell {
        format::down()
    } else {
        format::up()
    };
    let border = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let title = "US stock";
    let subtitle = "Prices are in dollars";
    let Some(layout) = forms::draw_frame(frame, app, layout, title, border, subtitle, TOO_SMALL)
    else {
        return;
    };
    forms::draw_body(frame, app, &layout, &plan, &state.viewport);
    forms::draw_footer(frame, app, &layout, us_ticket_footer());
}
