//! Full-screen session. Only this thread draws or reads terminal events.
//! The profile worker serialises commands with relay events and owns the unlocked profile.

mod clipboard;
mod editor;
mod input;
mod view;

use std::{
    io, thread,
    time::Duration,
    collections::{HashMap, VecDeque},
    sync::mpsc::{self, SyncSender},
};

use ratatui::crossterm::{
    execute,
    event::{self, EnableMouseCapture, DisableMouseCapture, EnableBracketedPaste, DisableBracketedPaste},
};

use super::{display, Event, Result, Question, Update, Submission};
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
    let mut selecting = false;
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
            if screen.manual
                && let Some(Panel::Share { token, fingerprint }) = &screen.panel
            {
                use ratatui::crossterm::{
                    cursor::MoveTo,
                    style::Print,
                    terminal::{Clear, ClearType},
                };
                // Write one continuous line so native selection does not include panel padding.
                execute!(
                    io::stdout(),
                    DisableMouseCapture,
                    Clear(ClearType::All),
                    MoveTo(0, 0),
                    Print("Drag to select · Shift+drag in tmux · Esc returns\r\n"),
                    Print(token),
                    Print("\r\n\r\n"),
                    Print(fingerprint)
                )?;
                selecting = true;
            } else {
                if selecting {
                    execute!(io::stdout(), EnableMouseCapture)?;
                    // Reset the drawing buffer without querying the terminal cursor.
                    terminal.resize(terminal.size()?.into())?;
                    selecting = false;
                }
                terminal.draw(|frame| screen.draw(frame))?;
            }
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
    Contacts { rows: Vec<super::output::Contact>, matches: Vec<usize>, filter: String, index: usize },
    Help,
    Share { token: String, fingerprint: String },
}

/// ### Session-only state that follows the recipient across switches
#[derive(Default)]
struct Chat {
    entries: VecDeque<Entry>,
    draft: Editor,
    scroll: usize,
    unread: usize,
    // Count additions until the next draw knows how many terminal rows they occupy.
    appended: usize,
}

/// ### State owned exclusively by the terminal thread
struct Screen {
    tor: bool,
    selected: Option<String>,
    chats: Vec<String>,
    question: Question,
    manual: bool,
    naming: bool,
    setup: bool,
    answer: Editor,
    waiting: bool,
    submitted: bool,
    chat: Chat,
    background: HashMap<String, Chat>,
    panel: Option<Panel>,
    guide_scroll: usize,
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
            chats: Vec::new(),
            question: Question::Message,
            manual: false,
            naming: false,
            setup: false,
            answer: Editor::default(),
            waiting: true,
            submitted: false,
            chat: Chat::default(),
            background: HashMap::new(),
            panel: None,
            guide_scroll: 0,
            panel_scroll: 0,
            hits: Vec::new(),
            feedback: None,
        }
    }

    /// ### Preserve the draft while answering verification prompts
    fn editor(&mut self) -> &mut Editor {
        if self.naming || !matches!(self.question, Question::Message) { &mut self.answer } else { &mut self.chat.draft }
    }

    /// ### Apply a verified session change without touching an unrelated draft
    ///
    /// * `update` - One event from the profile owner
    fn update(&mut self, update: Update) {
        let entry = match update {
            Update::Ready { question, selected, accepted } => {
                self.waiting = false;
                if self.submitted && accepted {
                    self.chat.draft = Editor::default();
                }
                self.submitted = false;
                self.question = question;
                self.selected = selected;
                return;
            }
            Update::Chats(chats) => {
                self.chats = chats;
                return;
            }
            Update::Contacts(rows) => {
                self.open(Panel::Contacts {
                    matches: (0..rows.len()).collect(),
                    rows,
                    filter: String::new(),
                    index: 0,
                });
                return;
            }
            Update::Focus(name) => {
                if self.selected.as_ref() != Some(&name) {
                    // A typed /open belongs to the old editor, never the restored draft.
                    if self.submitted {
                        self.chat.draft = Editor::default();
                        self.submitted = false;
                    }
                    let previous = std::mem::take(&mut self.chat);
                    if let Some(old) = self.selected.replace(name.clone()) {
                        self.background.insert(old, previous);
                    }
                    self.chat = self.background.remove(&name).unwrap_or_default();
                }
                return;
            }
            Update::Retire(name) => {
                self.background.remove(&name);
                if self.selected.as_ref() == Some(&name) {
                    self.chat = Chat::default();
                }
                return;
            }
            Update::Setup(start) => {
                // The other user can start the chat while our local setup hint is visible.
                if self.setup && !start && self.panel.is_none() {
                    self.feedback = None;
                }
                self.setup = start;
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
                self.setup = false;
                self.chat = Chat::default();
                Entry::Notice("Chat removed. Exchange new invitations to start again.".into())
            }
            Update::Notice(text) => Entry::Notice(text),
            Update::Error(text) => Entry::Error(text),
            Update::Received(name, text) => {
                self.append(name.clone(), Entry::Incoming(name, text));
                return;
            }
            Update::Confirmed(number) => {
                self.status(number, "Confirmed");
                return;
            }
            Update::Submitted(name, number, text, status) => {
                let state = match status {
                    Submission::Queued => "Queued",
                    Submission::Forwarded => "Awaiting receipt",
                };
                if self.status(number, state) {
                    return;
                }
                self.append(name, Entry::Outgoing { number, text, state });
                return;
            }
        };
        Self::push(&mut self.chat, entry);
    }

    /// ### Keep incoming text and retries in their own transcript
    ///
    /// * `name` - Authenticated owner of the message
    /// * `entry` - Incoming or outgoing line
    fn append(&mut self, name: String, entry: Entry) {
        let entries = if self.selected.as_ref() == Some(&name) {
            &mut self.chat
        } else {
            self.background.entry(name).or_default()
        };
        Self::push(entries, entry);
    }

    /// ### Bound each session transcript to 160 entries
    fn push(chat: &mut Chat, entry: Entry) {
        if matches!(entry, Entry::Incoming(..)) {
            chat.unread = chat.unread.saturating_add(1);
        }
        if chat.scroll > 0 {
            chat.appended = (chat.appended + 1).min(160);
        }
        let entries = &mut chat.entries;
        if entries.len() == 160 {
            entries.pop_front();
        }
        entries.push_back(entry);
    }

    /// ### Match a receipt or retry to its original message
    ///
    /// * `id` - Persistent local outbox number
    /// * `label` - Status shown beside that message
    fn status(&mut self, id: i64, label: &'static str) -> bool {
        for entry in self
            .chat
            .entries
            .iter_mut()
            .rev()
            .chain(self.background.values_mut().flat_map(|chat| &mut chat.entries))
        {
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
