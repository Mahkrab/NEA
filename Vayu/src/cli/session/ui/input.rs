//! The same actions drive keyboard bindings, menu entries and mouse targets.

use std::io::{self, Write};
use std::sync::mpsc::SyncSender;

use base64::{Engine, engine::general_purpose::STANDARD};
use ratatui::{
    layout::Rect,
    crossterm::event::{self, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind},
};

use super::{Event, Panel, Screen, Editor, Question};

/// ### Controls registered by the most recent draw
pub(super) type Hit = (Rect, Action);

/// ### Actions that can be triggered without typing a slash command
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Share,
    Add,
    Chat,
    Retry,
    Help,
    Reset,
    Quit,
    Menu,
    Submit,
    Edit,
    Close,
    Manual,
    CopyInvite,
    CopyKey,
    Latest,
    Contacts,
    Choose(usize),
    Switch(usize),
}

/// ### Menu order and shortcuts shared with the sidebar
pub(super) const ACTIONS: &[(Action, &str, char)] = &[
    (Action::Share, "Share invite", 's'),
    (Action::Add, "Add contact", 'n'),
    (Action::Chat, "Start chat", 'g'),
    (Action::Retry, "Retry pending", 'r'),
    (Action::Contacts, "Contacts", 'l'),
    (Action::Help, "Help", 'p'),
    (Action::Reset, "Reset chat", 'x'),
    (Action::Quit, "Quit", 'q'),
];

impl Screen {
    /// ### Start a panel at the top of its content
    ///
    /// * `panel` - View to show over the conversation
    pub(super) fn open(&mut self, panel: Panel) {
        self.panel = Some(panel);
        self.panel_scroll = 0;
        self.feedback = None;
    }

    /// ### Route terminal events and report whether to redraw
    ///
    /// * `event` - A key, mouse movement, bracketed paste or resize
    /// * `events` - Commands to the profile worker
    ///
    /// #### Errors
    ///
    /// * Terminal writes can fail during a clipboard request
    pub(super) fn handle(&mut self, event: event::Event, events: &SyncSender<Event>) -> io::Result<bool> {
        use event::Event as Input;
        if self.manual {
            match event {
                Input::Key(key) if key.kind == KeyEventKind::Press => {
                    self.manual = false;
                    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('q') {
                        self.activate(Action::Quit, events)?;
                    }
                    return Ok(true);
                }
                _ => return Ok(matches!(event, Input::Resize(..))),
            }
        }
        let action = match event {
            Input::Key(key) if key.kind != KeyEventKind::Release => self.key(key),
            Input::Paste(text) if matches!(self.panel, Some(Panel::Contacts { .. })) => {
                self.filter_contacts(Some(text.trim()));
                None
            }
            Input::Paste(text) if self.panel.is_none() && !self.waiting => {
                // A pasted block must never answer a second prompt or submit a command.
                if text.len() > 128 * 1024 || self.editor().text.len() + text.len() > 128 * 1024 {
                    self.feedback = Some("Paste too large".into());
                } else {
                    self.editor().insert(text.trim_end_matches(['\r', '\n']));
                }
                None
            }
            Input::Mouse(mouse) => match mouse.kind {
                MouseEventKind::ScrollUp => self.scroll_by(3),
                MouseEventKind::ScrollDown => self.scroll_by(-3),
                MouseEventKind::Down(MouseButton::Left) => {
                    let Some(&(area, action)) = self
                        .hits
                        .iter()
                        .rev()
                        .find(|(r, _)| r.contains((mouse.column, mouse.row).into()))
                    else {
                        return Ok(false);
                    };
                    if action == Action::Edit {
                        self.editor().click(mouse.column - area.x);
                        None
                    } else {
                        Some(action)
                    }
                }
                _ => return Ok(false),
            },
            Input::Resize(..) => None,
            _ => return Ok(false),
        };
        if let Some(action) = action {
            self.activate(action, events)?;
        }
        Ok(true)
    }

    /// ### Keep search results tied to the original contact rows for clicks and Enter
    ///
    /// * `text` - Text to append, or None for Backspace
    fn filter_contacts(&mut self, text: Option<&str>) {
        let Some(Panel::Contacts { rows, matches, filter, index }) = &mut self.panel else { return };
        if let Some(text) = text {
            if filter.len() + text.len() > 256 || text.chars().any(char::is_control) {
                self.feedback = Some("Search accepts one line up to 256 bytes".into());
                return;
            }
            filter.push_str(text);
        } else {
            filter.pop();
        }
        self.feedback = None;
        let query = filter.to_lowercase();
        *matches = rows
            .iter()
            .enumerate()
            .filter_map(|(i, contact)| contact.name.to_lowercase().contains(&query).then_some(i))
            .collect();
        *index = 0;
    }

    /// ### Move through the transcript or the open panel
    ///
    /// * `rows` - Positive values move towards older messages
    fn scroll_by(&mut self, rows: isize) -> Option<Action> {
        match &mut self.panel {
            Some(Panel::Contacts { matches: contacts, index, .. }) => {
                *index = index
                    .saturating_add_signed(-rows.signum())
                    .min(contacts.len().saturating_sub(1));
            }
            Some(Panel::Actions(i)) => *i = i.saturating_add_signed(-rows.signum()).min(ACTIONS.len() - 1),
            Some(_) => self.panel_scroll = self.panel_scroll.saturating_add_signed(-rows),
            None if self.naming || matches!(self.question, Question::Invitation(_) | Question::Fingerprint { .. }) => {
                self.guide_scroll = self.guide_scroll.saturating_add_signed(-rows);
            }
            None => self.chat.scroll = self.chat.scroll.saturating_add_signed(rows),
        }
        None
    }

    /// ### Interpret shortcuts in the current view before editing the draft
    ///
    /// * `key` - Key press or repeat from Crossterm
    fn key(&mut self, key: KeyEvent) -> Option<Action> {
        use KeyCode::*;
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                Left | Right | Char('w') if self.panel.is_none() && !self.waiting => {
                    self.editor().word(key.code);
                    None
                }
                Char('q') => Some(Action::Quit),
                Char('c') => Some(Action::Close),
                Char('k') => Some(if self.panel.is_some() { Action::Close } else { Action::Menu }),
                Char('n') if matches!(self.panel, Some(Panel::Share { .. })) => Some(Action::Add),
                Char('t') if matches!(self.panel, Some(Panel::Share { .. })) => Some(Action::Manual),
                Char('y') if matches!(self.panel, Some(Panel::Share { .. })) => Some(Action::CopyInvite),
                Char('f') if matches!(self.panel, Some(Panel::Share { .. })) => Some(Action::CopyKey),
                Char(c) if !matches!(self.panel, Some(Panel::Share { .. })) => {
                    ACTIONS.iter().find(|(_, _, shortcut)| *shortcut == c).map(|item| item.0)
                }
                _ => None,
            };
        }
        if key.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::SUPER) {
            return None;
        }
        match key.code {
            Esc => Some(Action::Close),
            PageUp => self.scroll_by(6),
            PageDown => self.scroll_by(-6),
            Up | BackTab => self.scroll_by(1),
            Down => self.scroll_by(-1),
            Tab if self.panel.is_none() => Some(Action::Menu),
            Tab => self.scroll_by(-1),
            Enter if key.kind == KeyEventKind::Press => match self.panel {
                Some(Panel::Actions(i)) => Some(ACTIONS[i].0),
                Some(Panel::Contacts { ref matches, index, .. }) => matches.get(index).copied().map(Action::Choose),
                Some(_) => Some(Action::Close),
                None => Some(Action::Submit),
            },
            Char(c) if matches!(self.panel, Some(Panel::Contacts { .. })) => {
                self.filter_contacts(Some(c.encode_utf8(&mut [0; 4])));
                None
            }
            Backspace if matches!(self.panel, Some(Panel::Contacts { .. })) => {
                self.filter_contacts(None);
                None
            }
            code if self.panel.is_none() && !self.waiting => {
                self.feedback = None;
                self.editor().edit(code);
                None
            }
            _ => None,
        }
    }

    /// ### Submit at most one answer per session prompt
    ///
    /// * `action` - Clicked or keyboard-selected control
    /// * `events` - Inbox of the session that validates the command
    ///
    /// #### Errors
    ///
    /// * Clipboard escape sequence writes can fail if the terminal closes
    fn activate(&mut self, action: Action, events: &SyncSender<Event>) -> io::Result<()> {
        use Action::*;
        if action == Quit {
            let _ = events.send(Event::Input(Ok(None)));
            self.waiting = true;
            return Ok(());
        }
        if action == Latest {
            self.chat.scroll = 0;
            return Ok(());
        }
        if action == Close && self.panel.take().is_some() {
            self.feedback = None;
            return Ok(());
        }
        if action == Menu {
            self.open(Panel::Actions(0));
            return Ok(());
        }
        if action == Help {
            self.open(Panel::Help);
            return Ok(());
        }
        if let Some(Panel::Share { token, fingerprint }) = &self.panel
            && action != Add
        {
            let text = match action {
                Manual => {
                    self.manual = true;
                    return Ok(());
                }
                CopyInvite => token,
                CopyKey => fingerprint,
                _ => return Ok(()),
            };
            if super::clipboard::copy(text) {
                self.feedback = Some("Copied to clipboard · Ctrl+T to select manually".into());
                return Ok(());
            }
            // OSC 52 is opt-in. Never copy received content or read the clipboard.
            let mut out = io::stdout().lock();
            write!(out, "\x1b]52;c;{}\x07", STANDARD.encode(text))?;
            out.flush()?;
            self.feedback = Some("Copy requested · Ctrl+T to select manually".into());
            return Ok(());
        }
        if self.waiting {
            return Ok(());
        }
        let previous = self.panel.take();
        self.feedback = None;
        let prompting = !matches!(self.question, Question::Message);
        let line = match action {
            Close if self.naming => {
                self.naming = false;
                self.answer = Editor::default();
                return Ok(());
            }
            Close if prompting => {
                self.answer = Editor::default();
                String::new()
            }
            Close => {
                self.chat.scroll = 0;
                return Ok(());
            }
            Submit if self.naming => {
                let name = self.answer.text.trim();
                if name.is_empty() {
                    return Ok(());
                }
                let command = format!("/add {name}");
                self.naming = false;
                self.answer = Editor::default();
                command
            }
            Submit if prompting => std::mem::take(&mut self.answer).text,
            _ if self.naming || prompting => {
                self.feedback = Some("Esc cancels the current question".into());
                return Ok(());
            }
            Contacts => "/contacts".into(),
            Switch(index) => {
                let Some(name) = self.chats.get(index) else { return Ok(()) };
                format!("/open {name}")
            }
            Choose(index) => {
                let Some(Panel::Contacts { rows, .. }) = previous else { return Ok(()) };
                let Some(contact) = rows.get(index) else { return Ok(()) };
                if contact.active && !contact.changed {
                    return Ok(());
                }
                if !contact.changed && (contact.saved || contact.invited) {
                    format!("/open {}", contact.name)
                } else {
                    format!("/add {}", contact.name)
                }
            }
            Reset if !self.chat.draft.text.is_empty() => {
                self.feedback = Some("Finish or clear your draft first".into());
                return Ok(());
            }
            Add => {
                self.guide_scroll = 0;
                self.naming = true;
                return Ok(());
            }
            Share => "/share".into(),
            Chat => "/chat".into(),
            Retry => "/retry".into(),
            Reset => "/reset".into(),
            Submit => {
                let line = &self.chat.draft.text;
                // Starting the chat never submits a draft, even if setup fails.
                if self.setup && !line.starts_with('/') {
                    self.feedback =
                        Some("Start the chat with Ctrl+G first. Your draft is saved for this session.".into());
                    return Ok(());
                }
                if line.is_empty() {
                    return Ok(());
                }
                if line.strip_prefix("/send ").unwrap_or(line).len() > super::super::MAX_MESSAGE_BYTES {
                    self.feedback = Some("Message exceeds 32 KiB".into());
                    return Ok(());
                }
                self.submitted = true;
                line.clone()
            }
            _ => return Ok(()),
        };
        self.waiting = true;
        self.guide_scroll = 0;
        if self.submitted && (!line.starts_with('/') || line.starts_with("/send ")) {
            self.chat.scroll = 0;
        }
        let _ = events.send(Event::Input(Ok(Some(line))));
        Ok(())
    }
}
