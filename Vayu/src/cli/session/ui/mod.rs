//! Full-screen session. Only this thread draws or reads terminal events.
//! The profile worker serialises commands with relay events and owns the unlocked profile.

mod editor;
mod input;
mod view;

use std::{
    io, thread,
    time::Duration,
    collections::VecDeque,
    sync::mpsc::{self, SyncSender},
};

use ratatui::crossterm::{
    execute,
    event::{self, EnableMouseCapture, DisableMouseCapture, EnableBracketedPaste, DisableBracketedPaste},
};

use super::{Event, Result, Question, Update, Submission};
use editor::Editor;
use input::{Action, Hit};

/// ### Restore terminal modes on normal exit, errors and unwinding
struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
        ratatui::restore();
    }
}

/// ### Keep terminal input independent of the blocking profile worker
///
/// #### Arguments
///
/// * `events` - Same bounded inbox as the relay reader
/// * `tor` - Route established before opening this screen
/// * `serve` - Owner of the unlocked profile and relay session
///
/// #### Errors
///
/// * Terminal setup, reading or drawing can fail with an I/O error
/// * A disconnected relay ends the session after restoring the terminal
pub(super) fn run(
    events: SyncSender<Event>,
    tor: bool,
    serve: impl FnOnce(SyncSender<Update>) -> Result<()> + Send + 'static,
) -> Result<()> {
    let _restore = Restore;
    let mut terminal = ratatui::try_init()?;
    execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    let (send, updates) = mpsc::sync_channel(64);
    let worker = thread::Builder::new().name("vayu-session".into()).spawn(move || serve(send))?;
    let mut screen = Screen::new(tor);
    let mut dirty = true;
    loop {
        // Limit a burst of deliveries so the keyboard still gets a turn.
        for _ in 0..64 {
            match updates.try_recv() {
                Ok(update) => {
                    screen.update(update);
                    dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                }
            }
        }
        if dirty {
            terminal.draw(|frame| screen.draw(frame))?;
            dirty = false;
        }
        // Leave typeahead in the terminal until the worker has identified the
        // next prompt. Otherwise a fast paste can disappear between prompts.
        if screen.waiting {
            if let Ok(update) = updates.recv() {
                screen.update(update);
                dirty = true;
            }
            continue;
        }
        if event::poll(Duration::from_millis(32))? {
            dirty = screen.handle(event::read()?, &events)?;
        }
    }
}

/// ### Session-only transcript entries, with one mutable status per outgoing message
enum Entry {
    Notice(String),
    Error(String),
    Incoming(String, String),
    Outgoing { number: i64, text: Option<String>, state: &'static str },
}

/// ### Temporary views over the conversation
enum Panel {
    Actions(usize),
    Help,
    Share { token: String, fingerprint: String },
}

/// ### State owned exclusively by the terminal thread
struct Screen {
    tor: bool,
    selected: Option<String>,
    question: Question,
    naming: bool,
    draft: Editor,
    answer: Editor,
    waiting: bool,
    submitted: bool,
    entries: VecDeque<Entry>,
    panel: Option<Panel>,
    scroll: usize,
    panel_scroll: usize,
    hits: Vec<Hit>,
    feedback: Option<String>,
}

impl Screen {
    /// ### Begin with input locked until the profile has resumed
    ///
    /// * `tor` - Show the actual connection route
    fn new(tor: bool) -> Self {
        Self {
            tor,
            selected: None,
            question: Question::Message,
            naming: false,
            draft: Editor::default(),
            answer: Editor::default(),
            waiting: true,
            submitted: false,
            entries: VecDeque::new(),
            panel: None,
            scroll: 0,
            panel_scroll: 0,
            hits: Vec::new(),
            feedback: None,
        }
    }

    /// ### Preserve the draft while answering verification prompts
    fn editor(&mut self) -> &mut Editor {
        if self.naming || !matches!(self.question, Question::Message) { &mut self.answer } else { &mut self.draft }
    }

    /// ### Apply a verified session change without touching an unrelated draft
    ///
    /// * `update` - One event from the profile owner
    fn update(&mut self, update: Update) {
        let entry = match update {
            Update::Ready { question, selected, accepted } => {
                self.waiting = false;
                if self.submitted && accepted {
                    self.draft = Editor::default();
                }
                self.submitted = false;
                self.question = question;
                self.selected = selected;
                return;
            }
            Update::Help => {
                self.open(Panel::Help);
                return;
            }
            Update::Share(token, fingerprint) => {
                self.open(Panel::Share { token, fingerprint });
                return;
            }
            Update::Reset => {
                self.entries.clear();
                self.draft = Editor::default();
                Entry::Notice("Chat removed. Exchange new invitations to start again.".into())
            }
            Update::Notice(text) => Entry::Notice(text),
            Update::Error(text) => Entry::Error(text),
            Update::Received(name, text) => Entry::Incoming(name, text),
            Update::Confirmed(number) => {
                if self.status(number, "Confirmed") {
                    return;
                }
                Entry::Notice("Message confirmed by the recipient's device.".into())
            }
            Update::Submitted(number, text, status) => {
                let state = match status {
                    Submission::Queued => "Queued",
                    Submission::Forwarded => "Awaiting receipt",
                };
                if self.status(number, state) {
                    return;
                }
                Entry::Outgoing { number, text, state }
            }
        };
        // Bound the scrollback. Only the protected outbox can authorise a retry.
        if self.entries.len() == 160 {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// ### Match a receipt or retry to its original message
    ///
    /// * `id` - Persistent local outbox number
    /// * `label` - Status shown beside that message
    fn status(&mut self, id: i64, label: &'static str) -> bool {
        for entry in self.entries.iter_mut().rev() {
            if let Entry::Outgoing { number, state, .. } = entry
                && *number == id
            {
                *state = label;
                return true;
            }
        }
        false
    }
}
