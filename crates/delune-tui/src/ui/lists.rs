//! Wishlist, Requests and History: one list each, newest first. Integrations, in the order hunts try them.

use ratatui::{
    Frame,
    layout::{Constraint, Margin, Rect},
    text::{Line, Span},
    widgets::{Cell, Row, Table, TableState},
};

use delune_core::api::{IntegrationState, RequestStatus};

use super::theme::{ERR, FAINT, MUTED, OK, TEXT, WARN, ago, fg};
use super::{Keys, empty, selected_style};
use crate::app::App;

fn table(frame: &mut Frame<'_>, area: Rect, rows: Vec<Row<'_>>, selected: usize) {
    let mut state = TableState::default().with_selected(Some(selected));
    frame.render_stateful_widget(
        Table::new(rows, [Constraint::Fill(1), Constraint::Length(24)])
            .column_spacing(2)
            .row_highlight_style(selected_style(true))
            .highlight_symbol("▌"),
        area,
        &mut state,
    );
}

fn two_lines<'a>(title: String, detail: String) -> Cell<'a> {
    Cell::from(vec![Line::from(Span::styled(title, fg(TEXT))), Line::from(Span::styled(detail, fg(FAINT)))])
}

pub fn draw_wishlist(frame: &mut Frame<'_>, area: Rect, app: &App) -> Keys {
    let area = area.inner(Margin::new(1, 0));
    let items = app.wishlist_list();
    if items.is_empty() {
        empty(frame, area, "Nothing on the wishlist", &[]);
        return vec![("1", "search")];
    }
    let rows = items
        .iter()
        .map(|item| {
            let (state, color) = if item.download_id.is_some() {
                ("downloading".to_owned(), OK)
            } else if item.paused {
                ("paused".to_owned(), MUTED)
            } else if item.last_matches > 0 {
                (format!("{} found", item.last_matches), WARN)
            } else {
                ("waiting".to_owned(), MUTED)
            };
            let detail = item.playlist.clone().unwrap_or_else(|| format!("added {}", ago(item.added_at)));
            Row::new([two_lines(item.query.clone(), detail), Cell::from(Span::styled(state, fg(color)))]).height(2)
        })
        .collect();
    table(frame, area, rows, app.list_selected);
    vec![("enter", "search now"), ("x", "remove")]
}

pub fn draw_requests(frame: &mut Frame<'_>, area: Rect, app: &App) -> Keys {
    let area = area.inner(Margin::new(1, 0));
    let items = app.request_list();
    if items.is_empty() {
        empty(frame, area, "No requests", &[]);
        return vec![("1", "search")];
    }
    let rows = items
        .iter()
        .map(|r| {
            let (state, color) = match r.status {
                RequestStatus::Pending => ("waiting", WARN),
                RequestStatus::Declined => ("declined", ERR),
                RequestStatus::Searching => ("searching", MUTED),
                RequestStatus::Downloading => ("downloading", MUTED),
                RequestStatus::Review => ("in review", MUTED),
                RequestStatus::Available => ("in the library", OK),
                RequestStatus::Failed => ("failed", ERR),
            };
            let mut detail = vec![r.requested_by.clone(), ago(r.requested_at)];
            if let Some(artist) = &r.artist {
                detail.insert(0, artist.clone());
            }
            if let Some(note) = &r.note {
                detail.push(format!("“{note}”"));
            }
            Row::new([two_lines(r.title.clone(), detail.join(", ")), Cell::from(Span::styled(state, fg(color)))])
                .height(2)
        })
        .collect();
    table(frame, area, rows, app.list_selected);
    let pending = items.get(app.list_selected).is_some_and(|r| r.status == RequestStatus::Pending);
    if pending && app.manages() {
        vec![("a", "approve"), ("d", "decline"), ("x", "withdraw")]
    } else {
        vec![("x", "withdraw")]
    }
}

pub fn draw_history(frame: &mut Frame<'_>, area: Rect, app: &App) -> Keys {
    let area = area.inner(Margin::new(1, 0));
    let entries = app.history();
    if entries.is_empty() {
        empty(frame, area, "Nothing yet", &[]);
        return vec![("1", "search")];
    }
    let rows = entries
        .iter()
        .map(|e| {
            let color = match e.good {
                Some(true) => OK,
                Some(false) => ERR,
                None => MUTED,
            };
            let detail = e.who.as_ref().map_or_else(|| e.what.clone(), |who| format!("{}, for {who}", e.what));
            Row::new([
                Cell::from(vec![
                    Line::from(Span::styled(e.title.clone(), fg(TEXT))),
                    Line::from(Span::styled(detail, fg(color))),
                ]),
                Cell::from(Span::styled(ago(e.at), fg(FAINT))),
            ])
            .height(2)
        })
        .collect();
    table(frame, area, rows, app.list_selected);
    vec![("enter", "open")]
}

pub fn draw_integrations(frame: &mut Frame<'_>, area: Rect, app: &App) -> Keys {
    let area = area.inner(Margin::new(1, 0));
    let Some(items) = app.integrations.as_ref().filter(|items| !items.is_empty()) else {
        empty(frame, area, "Integrations are for people who manage settings", &[]);
        return vec![("1", "search")];
    };
    let soulseek = Row::new([
        Cell::from(vec![
            Line::from(Span::styled("1  Soulseek", fg(TEXT))),
            Line::from(Span::styled("Always searched first", fg(MUTED))),
        ]),
        Cell::from(Span::styled("Always on", fg(FAINT))),
    ])
    .height(2);
    let rows = std::iter::once(soulseek)
        .chain(items.iter().map(|i| {
            let color = match i.state {
                IntegrationState::Connected => OK,
                IntegrationState::NeedsReconnect => ERR,
                IntegrationState::NotConnected => MUTED,
            };
            let switch = if i.enabled { "On" } else { "Off" };
            let mut lines = vec![
                Line::from(Span::styled(format!("{}  {}", i.position + 1, i.name), fg(TEXT))),
                Line::from(Span::styled(crate::app::integration_line(i), fg(color))),
            ];
            // The last check's or fetch's error, in every state, as on the web and iPhone.
            if let Some(error) = i.last_error.as_deref().filter(|e| !e.is_empty()) {
                lines.push(Line::from(Span::styled(error.to_owned(), fg(ERR))));
            }
            let height = u16::try_from(lines.len()).unwrap_or(2);
            Row::new([
                Cell::from(lines),
                // Greyed when it can't be used: no login, or it needs reconnecting.
                Cell::from(Span::styled(
                    switch,
                    fg(if i.enabled && i.credential_set && i.state != IntegrationState::NeedsReconnect {
                        TEXT
                    } else {
                        FAINT
                    }),
                )),
            ])
            .height(height)
        }))
        .collect();
    table(frame, area, rows, app.list_selected);
    vec![("c", "check"), ("space", "on/off")]
}
