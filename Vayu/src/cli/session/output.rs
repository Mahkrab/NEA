//! Keep presentation decisions out of the profile and relay code.

use std::sync::mpsc::SyncSender;

use super::{HELP, Submission};

/// ### Input the session will accept next
#[derive(Default)]
pub(super) enum Question {
    #[default]
    Message,
    Invitation(String),
    Fingerprint {
        name: String,
        digest: String,
        changed: bool,
    },
    Reset,
}

/// ### Contact list row, independent of the current send destination
pub(super) struct Contact {
    pub name: String,
    pub changed: bool,
    pub active: bool,
    pub saved: bool,
    pub invited: bool,
}

/// ### Updates safe to display after the session has checked the input
pub(super) enum Update {
    Ready {
        question: Question,
        selected: Option<String>,
        accepted: bool,
    },
    Contacts(Vec<Contact>),
    Chats(Vec<String>),
    Setup(bool),
    Focus(String),
    Retire(String),
    Help,
    Share(String, String),
    Notice(String),
    Error(String),
    Received(String, String),
    /// Only the first send has plaintext. A retry after unlocking has just the number.
    Submitted(String, i64, Option<String>, Submission),
    Confirmed(i64),
    Reset,
}

/// ### Write directly to a line terminal or hand updates to the screen owner
#[derive(Default)]
pub(super) enum Output {
    #[default]
    Plain,
    Screen(SyncSender<Update>),
}

impl Output {
    /// ### Report progress separately from messages
    ///
    /// * `text` - Local status or instructions
    pub(super) fn notice(&self, text: impl Into<String>) {
        self.emit(Update::Notice(text.into()));
    }

    /// ### Highlight a failed operation
    ///
    /// * `text` - Display-safe reason for the failure
    pub(super) fn error(&self, text: impl Into<String>) {
        self.emit(Update::Error(text.into()));
    }

    /// ### Preserve the original command output for line sessions
    ///
    /// * `update` - A session change, never a raw relay frame
    pub(super) fn emit(&self, update: Update) {
        if let Self::Screen(updates) = self {
            // A closed screen has already stopped accepting user input.
            let _ = updates.send(update);
            return;
        }
        match update {
            Update::Ready { .. } | Update::Chats(_) | Update::Focus(_) | Update::Retire(_) | Update::Setup(_) => {}
            Update::Contacts(rows) => {
                if rows.is_empty() {
                    println!("No contacts yet. Use /add NAME.");
                }
                for row in rows {
                    let status = if row.changed {
                        "Check key"
                    } else if row.active {
                        "Open chat"
                    } else if row.saved {
                        "Chat"
                    } else if row.invited {
                        "Ready"
                    } else {
                        "Verified"
                    };
                    println!("{}  {status}", super::display(&row.name));
                }
            }
            Update::Help => println!("{HELP}"),
            Update::Notice(text) | Update::Error(text) => println!("{text}"),
            Update::Share(token, key) => println!("Invitation: {token}\nMy fingerprint: {key}"),
            Update::Received(name, text) => println!("{name}: {text}"),
            Update::Submitted(_, n, None, _) => println!("Retried message #{n}. Awaiting receipt."),
            Update::Submitted(_, n, Some(_), status) => {
                let action = match status {
                    Submission::Forwarded => "accepted for forwarding",
                    Submission::Queued => "queued the message in memory",
                };
                println!("Relay {action}. Message #{n} awaiting receipt.");
            }
            Update::Confirmed(n) => println!("\nMessage #{n}: recipient confirmed receipt."),
            Update::Reset => println!("Local conversation removed. Exchange fresh invitations before starting again."),
        }
    }
}
