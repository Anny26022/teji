use super::{CANCEL, FIELD_HELP, TOO_SMALL, side_color};
use crate::tui::app::{App, ORDER_TYPES, PRODUCTS, Side, VALIDITIES};
use crate::tui::form::ModalField;
use crate::tui::format;
use crate::tui::ticket::{TicketField, TicketKind, TicketState, VARIETIES};
use crate::tui::ui::forms;
use crate::tui::ui::{always, nav};
use ratatui::Frame;
use ratatui::style::{Modifier, Style};

pub(in crate::tui::ui) fn ticket_footer(state: &TicketState) -> &'static forms::FormFooter {
    if state.is_gtt() {
        return const {
            &forms::FormFooter {
                help: FIELD_HELP,
                actions: &[
                    forms::FormAction {
                        key: "Enter",
                        label: "Review GTT",
                        kind: forms::ActionKind::Primary,
                    },
                    CANCEL,
                ],
                hints: &[
                    nav(&["Tab:field", "↑↓:step", "←→/space:choose"]),
                    always(&["Enter:review GTT", "Esc:cancel"]),
                ],
            }
        };
    }
    const {
        &forms::FormFooter {
            help: FIELD_HELP,
            actions: &[
                forms::FormAction {
                    key: "Enter",
                    label: "Review",
                    kind: forms::ActionKind::Primary,
                },
                CANCEL,
            ],
            hints: &[
                nav(&["Tab:field", "↑↓:step", "←→/space:choose"]),
                always(&["Enter:review", "Esc:cancel"]),
            ],
        }
    }
}

fn ticket_identity(ticket: &TicketState) -> (String, Style) {
    let warning = Style::default()
        .fg(format::warning())
        .add_modifier(Modifier::BOLD);
    match &ticket.kind {
        TicketKind::Gtt { modify } => {
            let stage = modify.map_or_else(|| "Edit".to_string(), |id| id.to_string());
            (
                format!("GTT {} {} / {stage}", ticket.side.label(), ticket.label()),
                warning,
            )
        }
        TicketKind::Regular => {
            let stage = ticket
                .modify
                .as_ref()
                .map_or_else(|| "Edit".to_string(), |target| target.order_id.clone());
            let verb = if ticket.modify.is_some() {
                "Modify "
            } else {
                ""
            };
            (
                format!("{verb}{} {} / {stage}", ticket.side.label(), ticket.label()),
                Style::default()
                    .fg(side_color(ticket.side))
                    .add_modifier(Modifier::BOLD),
            )
        }
    }
}

fn ticket_subtitle(state: &TicketState, ltp: Option<f64>) -> String {
    let effect = if state.is_gtt() {
        Some("Stored trigger")
    } else if state.modify.is_some() {
        Some("Modify order")
    } else {
        None
    };
    let facts = format!(
        "LTP {} | lot {} | tick {}",
        ltp.map_or_else(|| ".".to_string(), format::price),
        state.lot_size,
        state.tick_size
    );
    match effect {
        Some(effect) => format!("{effect} | {facts}"),
        None => facts,
    }
}

fn well(
    state: &TicketState,
    field: TicketField,
    label: &'static str,
    value: &str,
) -> forms::FormItem {
    forms::FormItem::Row(
        forms::FormRow::well(
            ModalField::Ticket(field),
            label,
            value,
            state.focused() == field && state.visible_fields().contains(&field),
        )
        .issue(forms::issue_for(state.issue.as_ref(), field)),
    )
}

fn segments(
    state: &TicketState,
    field: TicketField,
    label: &'static str,
    options: Vec<forms::Segment>,
) -> forms::FormItem {
    forms::FormItem::Row(
        forms::FormRow::segments(
            ModalField::Ticket(field),
            label,
            options,
            state.focused() == field && state.visible_fields().contains(&field),
        )
        .issue(forms::issue_for(state.issue.as_ref(), field)),
    )
}

fn fixed(label: &'static str, value: String, reason: &str) -> forms::FormItem {
    forms::FormItem::Row(forms::FormRow::fixed(label, value, reason))
}

fn toggle(
    state: &TicketState,
    field: TicketField,
    label: &'static str,
    off: &str,
    on: &str,
    value: bool,
) -> forms::FormItem {
    segments(
        state,
        field,
        label,
        vec![
            forms::Segment::new(off, !value),
            forms::Segment::new(on, value),
        ],
    )
}

fn product_item(state: &TicketState) -> forms::FormItem {
    let product = PRODUCTS[state.product];
    let choices = state.product_choices();
    if choices.len() < 2 {
        let reason = if choices.is_empty() {
            "fixed on modify"
        } else {
            "fixed"
        };
        return fixed("Product", product.to_string(), reason);
    }
    segments(
        state,
        TicketField::Product,
        "Product",
        choices
            .iter()
            .map(|label| forms::Segment::new(*label, *label == product))
            .collect(),
    )
}

fn gtt_ticket_items(state: &TicketState) -> Vec<forms::FormItem> {
    let mut items = vec![well(state, TicketField::Quantity, "Quantity", &state.qty)];
    if state.visible_fields().contains(&TicketField::Side) {
        items.push(segments(
            state,
            TicketField::Side,
            "Side",
            vec![
                forms::Segment::new("BUY", state.side == Side::Buy),
                forms::Segment::new("SELL", state.side == Side::Sell),
            ],
        ));
    } else {
        items.push(fixed(
            "Side",
            state.side.label().to_string(),
            "fixed on modify",
        ));
    }
    items.extend([
        product_item(state),
        forms::FormItem::Section("Trigger".to_string()),
        well(state, TicketField::Price, "Price", &state.price),
        well(state, TicketField::Trigger, "Trigger", &state.trigger),
        forms::FormItem::Note(
            "Dhan stores this and places a LIMIT order when the price reaches the trigger."
                .to_string(),
        ),
    ]);
    items
}

fn regular_ticket_items(state: &TicketState, wide: bool) -> Vec<forms::FormItem> {
    let visible = state.visible_fields();
    let entry_types = if state.variety_is_super() {
        2
    } else {
        ORDER_TYPES.len()
    };
    let mut items = vec![
        well(state, TicketField::Quantity, "Quantity", &state.qty),
        segments(
            state,
            TicketField::OrderType,
            "Order type",
            ORDER_TYPES
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    if index < entry_types {
                        forms::Segment::new(label.to_string(), *label == state.order_type)
                    } else {
                        forms::Segment::disabled(label.to_string())
                    }
                })
                .collect(),
        ),
    ];
    if visible.contains(&TicketField::Price) {
        items.push(well(state, TicketField::Price, "Price", &state.price));
    }
    if state.variety_is_super() {
        items.extend([
            well(state, TicketField::TargetPrice, "Target", &state.price2),
            well(state, TicketField::Trigger, "Stop loss", &state.trigger),
            well(
                state,
                TicketField::TrailPoints,
                "Trail by",
                &state.trailing_points,
            ),
        ]);
    } else if visible.contains(&TicketField::Trigger) {
        items.push(well(state, TicketField::Trigger, "Trigger", &state.trigger));
    }
    if let Some(target) = &state.modify {
        items.push(fixed("Product", target.product.clone(), "fixed on modify"));
    } else {
        items.push(product_item(state));
    }
    items.extend(regular_execution_items(state, wide));
    items
}

fn regular_execution_items(state: &TicketState, wide: bool) -> Vec<forms::FormItem> {
    let mut items = vec![forms::FormItem::Section("Execution".to_string())];
    if state.variety_is_super() {
        items.push(fixed("Validity", "DAY".to_string(), "super order"));
    } else if let Some(target) = &state.modify {
        items.push(fixed(
            "Validity",
            target.validity.clone(),
            "fixed on modify",
        ));
    } else {
        items.push(segments(
            state,
            TicketField::Validity,
            "Validity",
            VALIDITIES
                .iter()
                .enumerate()
                .map(|(index, label)| forms::Segment::new(*label, index == state.validity))
                .collect(),
        ));
        if state.autoslice_forced() {
            items.push(fixed("Autoslice", "On".to_string(), "over freeze limit"));
        } else {
            items.push(toggle(
                state,
                TicketField::Autoslice,
                "Autoslice",
                "Off",
                "On",
                state.autoslice,
            ));
        }
    }
    if state.modify.is_none() {
        items.push(segments(
            state,
            TicketField::Variety,
            "Variety",
            VARIETIES
                .iter()
                .enumerate()
                .map(|(index, label)| forms::Segment::new(*label, index == state.variety))
                .collect(),
        ));
    }
    items.push(forms::FormItem::Note(
        "No order is sent until you confirm the review.".to_string(),
    ));
    if wide {
        items.push(forms::FormItem::Note(
            "Quantity steps by lot; Price steps by tick.".to_string(),
        ));
    }
    items
}

pub(super) fn draw_ticket(frame: &mut Frame, state: &TicketState, app: &App) {
    let area = frame.area();
    let top = matches!(app.modals.last(), Some(crate::tui::app::Modal::Ticket(top)) if std::ptr::eq(top.as_ref(), state));
    state.viewport.set_drawn(top && forms::contract_fits(area));
    let ltp = app.live_ltp(state.instrument_token);
    let (title, border) = ticket_identity(state);
    let wide = area.width >= forms::WIDE_TERMINAL;
    let mut items = Vec::new();
    if !forms::title_fits(area, &title) {
        items.push(forms::FormItem::Note(title.clone()));
    }
    items.push(forms::FormItem::Section("Order".to_string()));
    items.extend(match &state.kind {
        TicketKind::Gtt { .. } => gtt_ticket_items(state),
        TicketKind::Regular => regular_ticket_items(state, wide),
    });
    forms::general_issue(&mut items, state.issue.as_ref());

    let plan = forms::BodyPlan::new(&items, forms::content_width(area), forms::stacked(area));
    let layout = forms::ModalLayout::measure(area, plan.rows());
    let Some(layout) = forms::draw_frame(
        frame,
        app,
        layout,
        &title,
        border,
        &ticket_subtitle(state, ltp),
        TOO_SMALL,
    ) else {
        return;
    };
    forms::draw_body(frame, app, &layout, &plan, &state.viewport);
    forms::draw_footer(frame, app, &layout, ticket_footer(state));
}

#[cfg(test)]
mod render_tests {
    use super::super::render_tests::{
        assert_mockup, mockup_app, modal_ascii, modal_rect, rect_tuple, rendered_text,
    };
    use super::{VARIETIES, draw_ticket, ticket_footer};
    use crate::tui::app::Side;
    use crate::tui::form::FormViewport;
    use crate::tui::ticket::{
        PendingAction, TicketField, TicketKind, TicketState, build_confirm, gtt_wire_form,
    };

    fn mockup_ticket() -> TicketState {
        TicketState {
            side: Side::Buy,
            exchange: "NSE".to_string(),
            tradingsymbol: "INFY".to_string(),
            instrument_token: 408_065,
            modify: None,
            kind: TicketKind::Regular,
            qty: "10".to_string(),
            price: "1500.00".to_string(),
            trigger: String::new(),
            trailing_points: String::new(),
            price2: String::new(),
            order_type: teji_client::OrderType::Limit, // LIMIT
            product: 0,                                // CNC
            validity: 0,                               // DAY
            focus: TicketField::Quantity,
            issue: None,
            viewport: FormViewport::default(),
            tick_size: 0.05,
            lot_size: 1,
            freeze_quantity: None,
            max_order_quantity: None,
            autoslice: false,
            variety: 0,
            fno_quantity_key: None,
            closing: None,
            seen_gtt: None,
            kept_stop: None,
        }
    }

    fn mockup_gtt() -> TicketState {
        TicketState {
            kind: TicketKind::Gtt { modify: None },
            side: Side::Sell,
            trailing_points: "5.00".to_string(),
            price: "1449.95".to_string(),
            trigger: "1450.00".to_string(),
            price2: "1600.00".to_string(),
            focus: TicketField::Trigger,
            ..mockup_ticket()
        }
    }

    #[test]
    fn a_field_failure_renders_under_its_own_control() {
        let app = mockup_app();
        let mut state = mockup_ticket();
        state.issue = Some(crate::tui::form::FormIssue::at(
            TicketField::Quantity,
            "quantity must be a multiple of lot size 400",
        ));
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        let rows: Vec<&str> = text.lines().collect();
        let quantity = rows
            .iter()
            .position(|row| row.starts_with("| >     Quantity  [10            ]"))
            .unwrap_or_else(|| panic!("the quantity row is drawn:\n{text}"));
        assert!(
            rows[quantity + 1]
                .starts_with("|                 ! quantity must be a multiple of lot size 400"),
            "the message belongs on the row under its own control:\n{text}"
        );
    }

    #[test]
    fn a_request_failure_with_no_field_renders_above_the_footer() {
        let app = mockup_app();
        let mut state = mockup_ticket();
        state.issue = Some(crate::tui::form::FormIssue::general(
            "Dhan rejected the order: insufficient margin",
        ));
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        assert!(
            text.contains("| Dhan rejected the order: insufficient margin"),
            "a general failure takes the full content width:\n{text}"
        );
        assert!(!text.contains('!'), "and carries no field marker:\n{text}");
    }

    #[test]
    fn a_quantity_over_the_freeze_limit_states_autoslice_instead_of_offering_it() {
        let app = mockup_app();
        let mut state = mockup_ticket();
        state.freeze_quantity = Some(5);
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        assert!(
            text.contains("|      Autoslice  On (over freeze limit)"),
            "{text}"
        );
        assert!(
            !state.visible_fields().contains(&TicketField::Autoslice),
            "a forced value is not a focus target"
        );
        state.qty = "1".to_string();
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        assert!(text.contains("|      Autoslice  [*Off | On ]"), "{text}");
    }

    #[test]
    fn a_modify_keeps_its_immutable_rows_visible() {
        let app = mockup_app();
        let mut state = mockup_ticket();
        state.modify = Some(crate::tui::ticket::ModifyTarget {
            parent_order_id: None,
            order_id: "241010000123456".to_string(),
            variety: "regular".to_string(),
            seen: crate::tui::ticket::SeenOrder::default(),
            order_type: teji_client::OrderType::Limit,
            product: "CNC".to_string(),
            validity: "DAY".to_string(),
        });
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        assert!(
            text.contains("+- Modify BUY NSE:INFY / 241010000123456"),
            "{text}"
        );
        assert!(
            text.contains("|        Product  CNC (fixed on modify)"),
            "{text}"
        );
        assert!(
            text.contains("|       Validity  DAY (fixed on modify)"),
            "{text}"
        );
        for absent in ["Autoslice", "Variety", "Protection"] {
            assert!(!text.contains(absent), "{absent} must be absent:\n{text}");
        }
    }

    #[test]
    fn a_body_taller_than_its_frame_scrolls_the_focused_row_into_view() {
        let app = mockup_app();
        let mut state = mockup_ticket();
        state.focus = TicketField::Variety;
        state.viewport.request_reveal();
        let text = modal_ascii(80, 12, |frame| draw_ticket(frame, &state, &app));
        assert!(text.contains("| >      Variety  "), "{text}");
        assert!(text.contains("+- BUY NSE:INFY / Edit"), "{text}");
        assert!(text.contains("| [Enter Review]  [Esc Cancel]"), "{text}");
        assert!(!text.contains("Quantity"), "{text}");
    }

    #[test]
    fn a_title_the_border_would_clip_is_repeated_in_the_body() {
        let app = mockup_app();
        let mut state = mockup_gtt();
        state.tradingsymbol = "NIFTY26JAN24000CE".to_string();
        state.exchange = "NFO".to_string();
        let text = modal_ascii(36, 24, |frame| draw_ticket(frame, &state, &app));
        let title = "GTT SELL NFO:NIFTY26JAN24000CE / Edit";
        assert!(
            !text.lines().next().unwrap().contains(title),
            "the border cannot hold it:\n{text}"
        );
        let body: String = text.replace(['|', '\n'], " ");
        for word in title.split(' ') {
            assert!(body.contains(word), "{word} missing:\n{text}");
        }
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        assert_eq!(
            text.matches("GTT SELL NFO:NIFTY26JAN24000CE").count(),
            1,
            "{text}"
        );
    }

    #[test]
    fn a_terminal_under_forty_eight_columns_stacks_each_label_on_its_own_row() {
        let app = mockup_app();
        let state = mockup_ticket();
        let text = modal_ascii(44, 24, |frame| draw_ticket(frame, &state, &app));
        assert!(text.contains("| > Quantity"), "{text}");
        assert!(text.contains("|   [10            ]"), "{text}");
        assert!(!text.contains("Quantity  ["), "{text}");
        assert!(text.contains("| [Enter Review]  [Esc Cancel]"), "{text}");
    }

    #[test]
    fn the_footer_and_the_root_hints_advertise_the_same_actions() {
        let state = mockup_ticket();
        let footer = ticket_footer(&state);
        let hints: String = footer
            .hints
            .iter()
            .flat_map(|group| group.hints.iter())
            .copied()
            .collect::<Vec<&str>>()
            .join(" ");
        for action in footer.actions {
            assert!(
                hints.contains(&format!("{}:", action.key)),
                "{} is on a button but not in the hints: {hints}",
                action.key
            );
        }
        assert!(
            ticket_footer(&mockup_gtt()).actions[0]
                .label
                .contains("GTT"),
            "a GTT names what it reviews"
        );
    }

    #[test]
    fn order_ticket_matches_the_spec_mockup() {
        let app = mockup_app();
        let state = mockup_ticket();
        assert_mockup(
            &modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app)),
            "
+- BUY NSE:INFY / Edit ------------------------------------------------+
| LTP 1,500.00 | lot 1 | tick 0.05                                     |
+----------------------------------------------------------------------+
| Order                                                                |
| >     Quantity  [10_           ]                                     |
|     Order type  [ MARKET |*LIMIT | SL | SL-M ]                       |
|          Price  [1500.00       ]                                     |
|        Product  [*CNC | MIS | MTF ]                                  |
| Execution                                                            |
|       Validity  [*DAY | IOC ]                                        |
|      Autoslice  [*Off | On ]                                         |
|        Variety  [< regular >]                                        |
| No order is sent until you confirm the review.                       |
+----------------------------------------------------------------------+
| Tab/Shift-Tab Field  Up/Down Step  Left/Right Choice                 |
| [Enter Review]  [Esc Cancel]                                         |
+----------------------------------------------------------------------+
",
        );
        assert_eq!(rect_tuple(modal_rect(&app)), (4, 3, 72, 17));

        assert_mockup(
            &modal_ascii(120, 35, |frame| draw_ticket(frame, &state, &app)),
            "
+- BUY NSE:INFY / Edit ----------------------------------------------------------------+
| LTP 1,500.00 | lot 1 | tick 0.05                                                     |
+--------------------------------------------------------------------------------------+
| Order                                                                                |
| >     Quantity  [10_           ]                                                     |
|     Order type  [ MARKET |*LIMIT | SL | SL-M ]                                       |
|          Price  [1500.00       ]                                                     |
|        Product  [*CNC | MIS | MTF ]                                                  |
| Execution                                                                            |
|       Validity  [*DAY | IOC ]                                                        |
|      Autoslice  [*Off | On ]                                                         |
|        Variety  [*regular | amo | amo pre-open | amo +30m | amo +60m | super ]       |
| No order is sent until you confirm the review.                                       |
| Quantity steps by lot; Price steps by tick.                                          |
+--------------------------------------------------------------------------------------+
| Tab/Shift-Tab Field  Up/Down Step  Left/Right Choice                                 |
| [Enter Review]  [Esc Cancel]                                                         |
+--------------------------------------------------------------------------------------+
",
        );
        assert_eq!(rect_tuple(modal_rect(&app)), (16, 8, 88, 18));
    }

    #[test]
    fn a_row_too_narrow_for_its_choices_shows_the_selected_one() {
        let app = mockup_app();
        let mut state = mockup_ticket();
        state.variety = VARIETIES.len() - 1;
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        assert!(text.contains("[< super >]"), "{text}");
    }

    #[test]
    fn gtt_ticket_matches_the_spec_mockup() {
        let app = mockup_app();
        let state = mockup_gtt();
        assert_mockup(
            &modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app)),
            "
+- GTT SELL NSE:INFY / Edit -------------------------------------------+
| Stored trigger | LTP 1,500.00 | lot 1 | tick 0.05                    |
+----------------------------------------------------------------------+
| Order                                                                |
|       Quantity  [10            ]                                     |
|           Side  [ BUY |*SELL ]                                       |
|        Product  [*CNC | MTF ]                                        |
| Trigger                                                              |
|          Price  [1449.95       ]                                     |
| >      Trigger  [1450.00_      ]                                     |
| Dhan stores this and places a LIMIT order when the price reaches the |
| trigger.                                                             |
+----------------------------------------------------------------------+
| Tab/Shift-Tab Field  Up/Down Step  Left/Right Choice                 |
| [Enter Review GTT]  [Esc Cancel]                                     |
+----------------------------------------------------------------------+
",
        );
        assert_eq!(rect_tuple(modal_rect(&app)), (4, 4, 72, 16));

        assert_mockup(
            &modal_ascii(120, 35, |frame| draw_ticket(frame, &state, &app)),
            "
+- GTT SELL NSE:INFY / Edit -----------------------------------------------------------+
| Stored trigger | LTP 1,500.00 | lot 1 | tick 0.05                                    |
+--------------------------------------------------------------------------------------+
| Order                                                                                |
|       Quantity  [10            ]                                                     |
|           Side  [ BUY |*SELL ]                                                       |
|        Product  [*CNC | MTF ]                                                        |
| Trigger                                                                              |
|          Price  [1449.95       ]                                                     |
| >      Trigger  [1450.00_      ]                                                     |
| Dhan stores this and places a LIMIT order when the price reaches the trigger.        |
+--------------------------------------------------------------------------------------+
| Tab/Shift-Tab Field  Up/Down Step  Left/Right Choice                                 |
| [Enter Review GTT]  [Esc Cancel]                                                     |
+--------------------------------------------------------------------------------------+
",
        );
        assert_eq!(rect_tuple(modal_rect(&app)), (16, 10, 88, 15));
    }

    #[test]
    fn a_gtt_states_the_product_its_orders_carry() {
        let app = mockup_app();
        let mut state = mockup_gtt();
        state.product = 3; // MTF
        let text = modal_ascii(80, 24, |frame| draw_ticket(frame, &state, &app));
        assert!(text.contains("|        Product  [ CNC |*MTF ]"), "{text}");

        let confirm = build_confirm(&state, Some(1500.0), 0).expect("GTT review");
        assert!(matches!(confirm.action, PendingAction::PlaceGtt { .. }));
        let (_, _, orders) = gtt_wire_form(&confirm.action);
        assert_eq!(orders[0]["product"], "MTF");
    }

    #[test]
    fn gtt_review_keeps_the_product_visible_on_short_terminals() {
        use super::super::confirm::draw_confirm;

        let app = mockup_app();
        let mut state = mockup_gtt();
        state.product = crate::tui::app::product_label_index("MTF");

        for (modify, button) in [
            (None, "[y/Enter Create GTT]"),
            (Some(123), "[y/Enter Modify GTT]"),
        ] {
            state.kind = TicketKind::Gtt { modify };
            let review = build_confirm(&state, Some(1500.0), 0).expect("GTT review");
            let render = || modal_ascii(80, 10, |frame| draw_confirm(frame, &review, &app));

            let first = render();
            assert!(first.contains(button), "{first}");
            assert!(first.contains("Product  MTF"), "{first}");
            assert!(first.contains("PgUp/PgDn Scroll"), "{first}");

            review.viewport.page(1);
            let paged = render();
            assert_ne!(first, paged, "PageDown should show more of the review");
            assert!(paged.contains(button), "{paged}");
            assert!(paged.contains("Product  MTF"), "{paged}");
        }
    }

    #[test]
    fn a_form_survives_a_terminal_too_small_to_hold_it() {
        let app = mockup_app();
        let state = mockup_gtt();
        let text = modal_ascii(48, 18, |frame| draw_ticket(frame, &state, &app));
        assert_eq!(rect_tuple(modal_rect(&app)), (1, 1, 46, 16));
        assert!(text.contains("[Enter Review GTT]"), "{text}");

        let text = modal_ascii(32, 10, |frame| draw_ticket(frame, &state, &app));
        assert_eq!(rect_tuple(modal_rect(&app)), (1, 1, 30, 8));
        assert!(text.contains("Esc Cancel"), "{text}");

        for (w, h) in [(1, 1), (0, 0), (12, 4)] {
            let text = rendered_text(w.max(1), h.max(1), |frame| draw_ticket(frame, &state, &app));
            assert!(!text.contains("Enter Review"), "{w}x{h}:\n{text}");
        }
    }
}
