//! Overlays for actions, keyboard help and the public invitation.

use super::{
    row, inset, label, transcript::wrap, Frame, Screen, Action, Panel, Rect, Block, Line, Stylize, ACTIONS, SURFACE,
    MINT, LILAC, INK, MUTED,
};

const HELP: &[&str] = &[
    "GETTING STARTED",
    "Ctrl+L opens Contacts. Type to search by name. Click a chat or use arrows and Enter to switch. Ready means you can start a chat with Ctrl+G.",
    "Both people share an invite (Ctrl+S), then add each other (Ctrl+N). Check the full fingerprint through a separate trusted channel. One person starts the chat (Ctrl+G) while both are connected.",
    "",
    "MESSAGES",
    "Drafts stay with their chats until you quit. Ctrl+Left or Ctrl+Right moves by word. Ctrl+W deletes the previous word. Home and End jump to either end.",
    "Unread counts are local. Esc returns to the latest message when scrolled up.",
    "Enter sends. Use /send to start a message with a slash. Click the draft to move the cursor. Scroll with the wheel or Page Up and Page Down.",
    "",
    "DELIVERY",
    "Queued means the relay holds a copy in memory for up to 14 days. Confirmed means the other device accepted it. This does not tell you if it was read.",
    "",
    "Ctrl+R retries pending messages. Ctrl+K opens all actions. Esc closes a panel or cancels a question. Ctrl+Q quits.",
    "Reset removes the local chat and its pending messages. Your contacts stay saved.",
];

impl Screen {
    /// ### Limit mouse actions to the open panel and clip long content on resize
    ///
    /// * `area` - Usable terminal area
    pub(super) fn overlay(&mut self, frame: &mut Frame, area: Rect) {
        let (title, height) = match self.panel {
            Some(Panel::Actions(_)) => ("Actions", 13),
            Some(Panel::Contacts { .. }) => ("Contacts", 19),
            Some(Panel::Help) => ("Keyboard & help", 22),
            Some(Panel::Share { .. }) => ("Your invitation", 23),
            None => return,
        };
        let width = area
            .width
            .saturating_sub(4)
            .min(if matches!(self.panel, Some(Panel::Actions(_))) { 48 } else { 78 });
        let height = height.min(area.height - 2);
        let panel = Rect::new((area.width - width) / 2, (area.height - height) / 2, width, height);
        frame.render_widget(Block::new().bg(SURFACE).fg(INK), panel);
        let inner = inset(panel, 2, 1);
        frame.render_widget(Line::from(title).fg(LILAC).bold(), row(inner, 0));
        self.button(frame, Rect::new(inner.right() - 9, inner.y, 9, 1), "Esc Close", Action::Close, false);
        let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 2);
        match &self.panel {
            Some(Panel::Contacts { .. }) => self.contacts(frame, body),
            Some(Panel::Actions(index)) => {
                let active = *index;
                let first = (active + 1).saturating_sub(usize::from(body.height));
                for (i, &(action, name, key)) in ACTIONS.iter().enumerate().skip(first).take(body.height.into()) {
                    self.action_row(frame, row(body, (i - first) as u16), action, name, key, i == active);
                }
            }
            Some(Panel::Help) => {
                let lines: Vec<_> = HELP.iter().flat_map(|s| wrap(s, body.width)).collect();
                self.panel_scroll = self.panel_scroll.min(lines.len().saturating_sub(body.height.into()));
                for (i, s) in lines.iter().skip(self.panel_scroll).take(body.height.into()).enumerate() {
                    label(frame, row(body, i as u16), s, if s.len() < 20 { MINT } else { INK });
                }
            }
            Some(Panel::Share { token, fingerprint }) => {
                let mut lines = vec![("Invite · share with one person", MUTED)];
                lines.extend(wrap(token, body.width).into_iter().map(|s| (s, INK)));
                lines.push(("", MUTED));
                lines.extend(
                    wrap("Check this fingerprint separately.", body.width)
                        .into_iter()
                        .map(|s| (s, MUTED)),
                );
                lines.extend(wrap(fingerprint, body.width).into_iter().map(|s| (s, MINT)));
                let visible = usize::from(body.height - 3);
                self.panel_scroll = self.panel_scroll.min(lines.len().saturating_sub(visible));
                for (i, (text, color)) in lines.into_iter().skip(self.panel_scroll).take(visible).enumerate() {
                    label(frame, row(body, i as u16), text, color);
                }
                let y = body.bottom() - 2;
                self.button(frame, Rect::new(body.x, y + 1, 14, 1), " Ctrl+N Add", Action::Add, false);
                self.button(
                    frame,
                    Rect::new(body.x + 14, y + 1, body.width - 14, 1),
                    " Ctrl+T Select",
                    Action::Manual,
                    false,
                );
                let compact = body.width < 46;
                let split = if compact { 15 } else { 21 };
                self.button(
                    frame,
                    Rect::new(body.x, y, split, 1),
                    if compact { " Ctrl+Y Invite " } else { " Ctrl+Y Copy invite  " },
                    Action::CopyInvite,
                    true,
                );
                self.button(
                    frame,
                    Rect::new(body.x + split, y, body.width - split, 1),
                    if compact { " Ctrl+F Fingerprint" } else { " Ctrl+F Copy fingerprint" },
                    Action::CopyKey,
                    false,
                );
            }
            None => {}
        }
    }
}
