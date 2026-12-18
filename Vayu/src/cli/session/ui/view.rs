//! Responsive layout. Draw controls and register their hit areas together.

mod contacts;
mod panels;
mod transcript;

use ratatui::{
    Frame,
    layout::{Rect, Margin},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

use super::{Action, Entry, Panel, Screen, Question, input::ACTIONS};

const BASE: Color = Color::Rgb(17, 19, 28);
const SURFACE: Color = Color::Rgb(26, 29, 42);
const RAISED: Color = Color::Rgb(40, 44, 62);
const INK: Color = Color::Rgb(235, 237, 247);
const MUTED: Color = Color::Rgb(162, 170, 193);
const LILAC: Color = Color::Rgb(190, 172, 255);
const MINT: Color = Color::Rgb(115, 225, 190);
const ROSE: Color = Color::Rgb(255, 149, 161);
const GOLD: Color = Color::Rgb(255, 205, 126);

/// ### Inset a region equally on opposite sides
fn inset(area: Rect, horizontal: u16, vertical: u16) -> Rect {
    area.inner(Margin { horizontal, vertical })
}

/// ### One row relative to the top of a region
fn row(area: Rect, offset: u16) -> Rect {
    Rect::new(area.x, area.y + offset, area.width, 1)
}

/// ### Draw text over the existing background
fn label(frame: &mut Frame, area: Rect, text: &str, color: Color) {
    frame.render_widget(Paragraph::new(text).fg(color), area);
}

impl Screen {
    /// ### Render a compact chat or add the action sidebar when space permits
    ///
    /// * `frame` - Current terminal buffer after any resize
    pub(super) fn draw(&mut self, frame: &mut Frame) {
        self.hits.clear();
        let area = frame.area();
        frame.render_widget(Block::new().bg(BASE).fg(INK), area);
        if area.width < 40 || area.height < 12 {
            label(frame, area, "Resize to 40 × 12 · Ctrl+Q quits", GOLD);
            return;
        }
        let width = area.width;
        let height = area.height;
        frame.render_widget(Block::new().bg(SURFACE), row(area, 0));
        frame.render_widget(Line::from(vec!["  ◈ ".fg(MINT), "VAYU".bold().fg(INK)]), row(area, 0));
        let route = if self.tor { "● Tor connected" } else { "● Local relay" };
        label(frame, Rect::new(width - 18, 0, 18, 1), route, MINT);
        if self.panel.is_none() && !self.naming && matches!(self.question, Question::Message) {
            let unread: usize = self.background.values().map(|chat| chat.unread).sum();
            let title = if unread == 0 { "Contacts".into() } else { format!("Contacts {}", unread.min(999)) };
            self.button(frame, Rect::new(width - 31, 0, 12, 1), &title, Action::Contacts, unread > 0);
        }
        if self.panel.is_some() {
            let footer = row(area, height - 1);
            frame.render_widget(Block::new().bg(SURFACE), footer);
            let hint = self.feedback.as_deref().unwrap_or("Esc  Close    ↑↓  Navigate    Ctrl+Q  Quit");
            label(frame, inset(footer, 1, 0), hint, if self.feedback.is_some() { GOLD } else { MUTED });
            self.overlay(frame, area);
            return;
        }
        let wide = width >= 94 && height >= 20;
        let left = if wide { 25 } else { 0 };
        if wide {
            self.sidebar(frame, Rect::new(0, 1, left, height - 2));
        }
        let chat = Rect::new(left + 2, 1, width - left - 4, height - 2);
        let title = self.selected.as_deref().unwrap_or("New conversation");
        frame.render_widget(Line::from(title).bold(), Rect::new(chat.x, 2, chat.width - 11, 1));
        self.button(frame, Rect::new(chat.right() - 10, 2, 10, 1), " Actions ▾", Action::Menu, false);
        let feed = Rect::new(chat.x, 4, chat.width, height - 9);
        if self.naming || matches!(self.question, Question::Invitation(_) | Question::Fingerprint { .. }) {
            self.guide(frame, feed);
        } else if self.selected.is_none() && self.chat.entries.is_empty() && !self.waiting && height >= 18 {
            self.welcome(frame, feed);
        } else {
            self.transcript(frame, feed);
        }
        if self.setup && !self.naming && matches!(self.question, Question::Message) {
            self.button(
                frame,
                row(chat, 2),
                " Ctrl+G Start chat · only one person needs to start ",
                Action::Chat,
                true,
            );
        }
        self.composer(frame, Rect::new(chat.x, height - 5, chat.width, 3));
        let footer = row(area, height - 1);
        frame.render_widget(Block::new().bg(SURFACE), footer);
        if let Some(text) = &self.feedback {
            label(frame, inset(footer, 1, 0), text, GOLD);
        } else {
            for (x, w, name, action) in [
                (1, 16, "Ctrl+K Actions", Action::Menu),
                (17, 13, "Ctrl+P Help", Action::Help),
                (30, 13, "Ctrl+Q Quit", Action::Quit),
            ] {
                if x + w <= width {
                    self.button(frame, Rect::new(x, height - 1, w, 1), name, action, false);
                }
            }
            if self.chat.scroll > 0 && !self.naming && matches!(self.question, Question::Message) {
                let latest = if self.chat.unread > 0 {
                    format!(" ↓ {} new ", self.chat.unread)
                } else {
                    " ↓ Latest ".into()
                };
                let y = if width >= 60 { height - 1 } else { height - 2 };
                self.button(frame, Rect::new(width - 16, y, 15, 1), &latest, Action::Latest, true);
            }
        }
    }

    /// ### Draw a clickable label using the same bounds for input
    fn button(&mut self, frame: &mut Frame, area: Rect, text: &str, action: Action, primary: bool) {
        let style = if primary { Style::new().bg(LILAC).fg(BASE).bold() } else { Style::new().fg(LILAC) };
        frame.render_widget(Paragraph::new(text).style(style), area);
        self.hits.push((area, action));
    }

    /// ### Expose shortcuts beside their actions on wide terminals
    fn sidebar(&mut self, frame: &mut Frame, area: Rect) {
        frame.render_widget(Block::new().bg(SURFACE), area);
        let inner = inset(area, 2, 0);
        label(frame, row(inner, 1), "MESSAGES", MUTED);
        let current = self.selected.as_deref().unwrap_or("New conversation");
        frame.render_widget(Line::from(format!(" ◆ {current}")).bg(RAISED).fg(LILAC).bold(), row(inner, 3));
        let mut offset = 4;
        for (index, name) in self.chats.iter().enumerate() {
            if offset + 11 >= inner.height {
                break;
            }
            let name = super::display(name);
            if name != current {
                let area = row(inner, offset);
                let (title, color) = match self.background.get(&name) {
                    Some(chat) if chat.unread > 0 => (format!(" {}  {name}", chat.unread), GOLD),
                    Some(chat) if !chat.draft.text.is_empty() => (format!(" ✎ {name}"), LILAC),
                    _ => (format!("   {name}"), INK),
                };
                label(frame, area, &title, color);
                self.hits.push((area, Action::Switch(index)));
                offset += 1;
            }
        }
        self.button(frame, row(inner, offset + 1), "Contacts       Ctrl+L", Action::Contacts, false);
        label(frame, row(inner, offset + 3), "QUICK ACTIONS", MUTED);
        for (i, &(action, name, key)) in ACTIONS[..4].iter().enumerate() {
            let rect = row(inner, offset + 4 + i as u16 * 2);
            self.action_row(frame, rect, action, name, key, false);
        }
    }

    /// ### Keep the keyboard equivalent visible in the action menu
    fn action_row(&mut self, frame: &mut Frame, area: Rect, action: Action, title: &str, key: char, active: bool) {
        let title = format!("{title:<width$}", width = usize::from(area.width - 6));
        let line = Line::from(vec![Span::raw(title), format!("Ctrl+{}", key.to_ascii_uppercase()).fg(LILAC)]);
        frame.render_widget(if active { line.bg(RAISED).bold() } else { line }, area);
        self.hits.push((area, action));
    }

    /// ### Offer the two first steps when a profile has no conversation
    fn welcome(&mut self, frame: &mut Frame, area: Rect) {
        let y = area.y + (area.height - 7) / 2;
        let line = |offset| Rect::new(area.x, y + offset, area.width, 1);
        frame.render_widget(Line::from("◇  Start a private chat").centered().bold().fg(INK), line(0));
        frame.render_widget(Line::from("Both share, then add each other.").centered().fg(MUTED), line(2));
        let x = area.x + (area.width - 34) / 2;
        self.button(frame, Rect::new(x, y + 4, 16, 1), "  Share invite  ", Action::Share, true);
        self.button(frame, Rect::new(x + 18, y + 4, 16, 1), "  Add contact   ", Action::Add, false);
        frame.render_widget(Line::from("Check fingerprints separately.").centered().fg(MUTED), line(6));
    }

    /// ### Keep the editor anchored while new events change the transcript
    fn composer(&mut self, frame: &mut Frame, area: Rect) {
        let (title, button) = match &self.question {
            _ if self.naming => ("Contact name".into(), "Next"),
            Question::Invitation(name) => (format!("Paste invitation from {name}"), "Next"),
            Question::Fingerprint { name, .. } => (format!("Trusted fingerprint for {name}"), "Verify"),
            Question::Reset => ("Delete chat + retries? yes".into(), "Reset"),
            Question::Message => (
                self.selected
                    .as_ref()
                    .map_or("Message or /command".into(), |n| format!("To {n}")),
                "Send",
            ),
        };
        let prompt = self.naming || !matches!(self.question, Question::Message);
        let heading = Rect::new(area.x, area.y, if prompt { area.width - 10 } else { area.width }, 1);
        if !prompt && self.selected.is_some() {
            frame.render_widget(Line::from(title).fg(MINT).bold(), heading);
        } else {
            label(frame, heading, &title, LILAC);
        }
        if prompt {
            self.button(frame, Rect::new(area.right() - 10, area.y, 10, 1), "Esc Cancel", Action::Close, false);
        }
        let bar = row(area, 1);
        frame.render_widget(Block::new().bg(RAISED), bar);
        let edit = Rect::new(bar.x + 1, bar.y, bar.width - 10, 1);
        let (text, cursor) = self.editor().visible(edit.width);
        if text.is_empty() && !prompt {
            label(frame, edit, "Write a message…", MUTED);
        } else {
            label(frame, edit, text, INK);
        }
        self.hits.push((edit, Action::Edit));
        let send = Rect::new(bar.right() - 8, bar.y, 8, 1);
        if self.waiting {
            label(frame, send, "Wait…", GOLD);
        } else {
            if self.setup && !prompt && !self.chat.draft.text.starts_with('/') {
                self.button(frame, send, " Start  ", Action::Chat, true);
            } else {
                self.button(frame, send, &format!("{button:^8}"), Action::Submit, true);
            }
            frame.set_cursor_position((edit.x + cursor, edit.y));
        }
    }
}
