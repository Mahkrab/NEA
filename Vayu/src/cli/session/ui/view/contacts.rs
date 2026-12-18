//! Contact selection and verification instructions live outside the chat transcript.

use super::{
    row, label, transcript::wrap, Frame, Screen, Action, Panel, Rect, Question, Line, Stylize, RAISED, MINT, MUTED,
    GOLD, INK, ROSE,
};

impl Screen {
    /// ### Keep the selected contact visible as the list scrolls
    ///
    /// * `frame` - Current terminal buffer
    /// * `body` - Space below the panel title
    pub(super) fn contacts(&mut self, frame: &mut Frame, body: Rect) {
        let Some(Panel::Contacts { rows, index, matches, filter }) = &self.panel else { return };
        let count = usize::from(body.height - 3);
        let first = (*index + 1).saturating_sub(count);
        let search = if filter.is_empty() { "Type to find a contact".into() } else { format!("Find: {filter}") };
        label(frame, Rect::new(body.x, body.y - 1, body.width, 1), &search, GOLD);
        if rows.is_empty() {
            label(frame, row(body, 0), "No saved contacts yet", MUTED);
        }
        if !rows.is_empty() && matches.is_empty() {
            label(frame, row(body, 0), "No matching contacts", MUTED);
        }
        for (i, &source) in matches.iter().enumerate().skip(first).take(count) {
            let contact = &rows[source];
            let area = row(body, (i - first) as u16);
            let (status, color) = if contact.changed {
                ("Check key", ROSE)
            } else if contact.active {
                ("Open chat", MINT)
            } else if contact.saved {
                ("Chat", MINT)
            } else if contact.invited {
                ("Ready", MINT)
            } else {
                ("Verified", MINT)
            };
            let name = super::super::display(&contact.name);
            let chat = if contact.active { Some(&self.chat) } else { self.background.get(&name) };
            let name = Line::from(match chat {
                Some(c) if c.unread > 0 => format!("{} unread  {name}", c.unread),
                Some(c) if !c.draft.text.is_empty() => format!("Draft  {name}"),
                _ => name,
            });
            frame.render_widget(
                if i == *index { name.bg(RAISED).bold() } else { name },
                Rect::new(area.x, area.y, area.width - 11, 1),
            );
            label(frame, Rect::new(area.right() - 10, area.y, 10, 1), status, color);
            self.hits.push((area, Action::Choose(source)));
        }
        let hint = match matches.get(*index).map(|&i| &rows[i]) {
            Some(c) if c.active && !c.changed => "Enter  Return to chat",
            Some(c) if !c.changed && c.saved => "Enter  Open chat",
            Some(c) if !c.changed && c.invited => "Enter  Set up chat",
            Some(_) => "Enter  Use a fresh invitation",
            None if !filter.is_empty() => "Backspace  Edit search",
            None => "Exchange invitations to begin.",
        };
        label(frame, row(body, body.height - 3), hint, MUTED);
        self.button(frame, Rect::new(body.x, body.bottom() - 1, 15, 1), " Ctrl+N Add ", Action::Add, true);
        self.button(frame, Rect::new(body.x + 16, body.bottom() - 1, 16, 1), "Ctrl+S Share", Action::Share, false);
    }

    /// ### Keep the next step visible even if a message arrives
    ///
    /// * `frame` - Current terminal buffer
    /// * `area` - Conversation space above the answer field
    pub(super) fn guide(&mut self, frame: &mut Frame, area: Rect) {
        let (title, body, color) = match &self.question {
            Question::Invitation(_) => (
                "2 / 3   Exchange invites",
                "Ask them to share their invite with Ctrl+S. Paste the vayu2: line below. Keep their fingerprint separate.",
                INK,
            ),
            Question::Fingerprint { changed: true, .. } => (
                "3 / 3   Key changed",
                "Stop and check the full fingerprint independently. Replacing a key removes that contact's old chat and pending messages.",
                ROSE,
            ),
            Question::Fingerprint { .. } => (
                "3 / 3   Verify identity",
                "Get the full fingerprint in person or through a separate trusted channel. Enter that copy below.",
                MINT,
            ),
            _ => (
                "1 / 3   Add a contact",
                "Choose a name you'll recognise. It stays on this device. You'll need the other person's invitation next.",
                INK,
            ),
        };
        frame.render_widget(Line::from(title).bold().fg(color), row(area, 0));
        let mut lines = wrap(body, area.width);
        if let Question::Fingerprint { digest, .. } = &self.question {
            lines.push("");
            lines.push("Fingerprint on the invitation");
            lines.extend(wrap(digest, area.width));
        }
        let visible = usize::from(area.height - 1);
        self.guide_scroll = self.guide_scroll.min(lines.len().saturating_sub(visible));
        if lines.len() > visible {
            label(frame, Rect::new(area.right() - 9, area.y, 9, 1), "↑↓ Scroll", GOLD);
        }
        for (i, line) in lines.iter().skip(self.guide_scroll).take(visible).enumerate() {
            label(frame, row(area, 1 + i as u16), line, if i == 0 { color } else { MUTED });
        }
        if area.height > 10 {
            label(frame, row(area, area.height - 1), "Esc  Cancel and return to your draft", GOLD);
        }
    }
}
