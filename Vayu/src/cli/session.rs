//! Interactive commands for a verified contact and their mailbox.
//!
//! The profile keeps the mailbox and MLS state. The selected invitation
//! supplies the single-use package for starting a conversation.

mod output;
mod peer;
mod ui;

use std::{
    io::{self, Write},
    sync::mpsc,
    collections::HashMap,
    thread, mem,
};

use vayu::{
    Error, Result as VayuResult,
    invitation::Invitation,
    profile::{Profile, ContactStatus, MailboxAddress, fingerprint},
    relay::{MAILBOX_LIMIT, PayloadKind, RelayConnection},
};

use peer::Peer;
use output::{Output, Update, Question};
use super::{
    CliError, Result,
    link::{Event, Link, Submission},
};

/// ### Interactive commands shown to the user
const HELP: &str = "/contacts    List saved contacts and verification warnings.
/open NAME   Switch to a saved chat or a verified invitation.
/share       Generate a fresh invitation and show my fingerprint.
/add NAME    Paste their invitation and verify their fingerprint if needed.
/chat        Start a conversation with the selected contact.
/retry       Retry unconfirmed messages in this chat.
/reset       Ask to remove the local conversation and keep contacts.
/help        Show these commands.
/quit        Close the client.

For a new conversation, both clients use /share and /add before one uses /chat.
Compare fingerprints in person or through an already trusted channel.
Type a message on its own line. Use /send TEXT for text beginning with a slash.
Unlocking your profile resumes your saved chat when the contact has a verified mailbox.
Both clients must be online to start a chat. The relay can queue messages in memory
for up to 14 days. Reconnecting collects them automatically. Stopping the relay clears the queue.
Reopening a chat retries unconfirmed messages. A receipt confirms the other client
accepted the message. It cannot tell you whether the person has read it.";

/// ### Maximum UTF-8 message length in bytes
const MAX_MESSAGE_BYTES: usize = 32 * 1024;

/// ### Terminal input expected next
#[derive(Default)]
enum Prompt {
    #[default]
    Command,
    Invitation(String),
    Fingerprint(String, Invitation, String, bool),
    Reset,
}

impl Prompt {
    fn label(&self) -> &'static str {
        match self {
            Self::Command => "> ",
            Self::Invitation(_) => "Paste their invitation (or Enter to cancel): ",
            Self::Fingerprint(..) => "Type their fingerprint from the trusted channel (or Enter to cancel): ",
            Self::Reset => "Remove the local conversation? Type yes to confirm: ",
        }
    }
}

/// ### Profile and session-local destination, owned by the terminal thread
struct Session {
    profile: Profile,
    peer: Option<Peer>,
    invitations: HashMap<String, Invitation>,
    prompt: Prompt,
    link: Link,
    out: Output,
}

/// ### Read commands and display authenticated incoming messages while idle
///
/// #### Arguments
///
/// * `profile` - Unlocked profile used by the session
/// * `connection` - Registered relay connection
/// * `plain` - Use the line interface for basic terminals
/// * `tor` - Whether this connection was established through Tor
///
/// #### Errors
///
/// * Terminal, profile or relay errors end the session
pub(super) fn run(profile: Profile, connection: RelayConnection, plain: bool, tor: bool) -> Result<()> {
    // A reconnect can bring a full mailbox and a receipt for every retry before
    // the session starts handling events. Keep room for both and normal input.
    let (events, input) = mpsc::sync_channel(2 * MAILBOX_LIMIT + 32);
    let link = Link::start(connection, events.clone()).map_err(CliError::RelayLost)?;
    let mut session = Session {
        profile,
        peer: None,
        invitations: HashMap::new(),
        prompt: Prompt::Command,
        link,
        out: Output::default(),
    };
    if !plain {
        return ui::run(events, tor, move |updates| {
            session.out = Output::Screen(updates);
            session.serve(input)
        });
    }
    thread::Builder::new().name("vayu-input".into()).spawn(move || {
        loop {
            let mut line = String::new();
            let input = io::stdin().read_line(&mut line).map(|length| (length != 0).then_some(line));
            let done = !matches!(input, Ok(Some(_)));
            if events.send(Event::Input(input)).is_err() || done {
                break;
            }
        }
    })?;

    session.serve(input)
}

impl Session {
    /// ### Process network events and submitted lines in order on the profile owner
    ///
    /// #### Arguments
    ///
    /// * `input` - Shared inbox for both user commands and the relay reader
    ///
    /// #### Errors
    ///
    /// * Transport, terminal and storage failures end the session
    fn serve(&mut self, input: mpsc::Receiver<Event>) -> Result<()> {
        if let Err(error) = self.resume() {
            if self.link.failed() {
                self.out
                    .notice("Retry interrupted. Unconfirmed messages remain in the profile.");
                return Err(CliError::RelayLost(error));
            }
            return Err(error.into());
        }
        self.ready(true);
        loop {
            if matches!(self.out, Output::Plain) {
                print!("{}", self.prompt.label());
                io::stdout().flush()?;
            }
            match input.recv() {
                Ok(Event::Input(line)) => {
                    let Some(line) = line? else { return Ok(()) };
                    match self.input(line.trim_end_matches(['\r', '\n'])) {
                        Ok(true) => return Ok(()),
                        Ok(false) => self.ready(true),
                        Err(error) if self.link.failed() => {
                            self.out.notice("Relay acceptance is unconfirmed.");
                            return Err(CliError::RelayLost(error));
                        }
                        Err(error) => {
                            self.out.error(format!("Error: {error}"));
                            self.ready(false);
                        }
                    }
                }
                Ok(Event::Delivery(kind, bytes)) => {
                    if matches!(self.out, Output::Plain) {
                        println!();
                    }
                    if let Err(error) = self.delivery(kind, &bytes) {
                        self.out.error(format!("Incoming payload rejected: {error}"));
                    }
                }
                Ok(Event::Confirmed(proof)) => {
                    if let Some(number) = self.profile.confirm_delivery(proof)? {
                        self.out.emit(Update::Confirmed(number));
                    }
                }
                Ok(Event::RelayLost(error)) => return Err(CliError::RelayLost(error)),
                Err(_) => return Err(CliError::RelayLost(Error::RelayIo(io::ErrorKind::BrokenPipe.into()))),
            }
        }
    }

    /// ### Acknowledge one submitted line before accepting another answer
    ///
    /// * `accepted` - A rejected send leaves the original draft editable
    fn ready(&self, accepted: bool) {
        if matches!(self.out, Output::Plain) {
            return;
        }
        let question = match &self.prompt {
            Prompt::Command => Question::Message,
            Prompt::Invitation(name) => Question::Invitation(display(name)),
            Prompt::Fingerprint(name, _, digest, changed) => {
                Question::Fingerprint { name: display(name), digest: digest.clone(), changed: *changed }
            }
            Prompt::Reset => Question::Reset,
        };
        let selected = self.peer.as_ref().map(|peer| match peer {
            Peer::Saved(name) | Peer::Invited(name, _) => display(name),
        });
        self.out.emit(Update::Ready { question, selected, accepted });
    }

    /// ### Retry saved chats and resume the last selection after mailbox login
    ///
    /// Keep a blocked contact selected so attempts to send explain what needs
    /// verifying. The user can still run `/add` or `/reset` in the same session.
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the conversation or contact cannot be read
    /// * Transport failures interrupt retries and leave the outbox intact
    fn resume(&mut self) -> VayuResult<()> {
        let active = self.profile.conversation_contact()?;
        let chats = self.profile.conversations()?;
        self.out.emit(Update::Chats(chats.clone()));
        for name in chats {
            if active.as_ref() == Some(&name) {
                continue;
            }
            match self.profile.contact_mailbox(&name) {
                Ok(Some(mailbox)) => {
                    self.retry(&name, mailbox)?;
                }
                Ok(None) | Err(Error::ContactKeyChanged | Error::ContactUnverified | Error::InvalidMailboxAddress) => {
                    self.out
                        .notice(format!("Retries paused for {}. Check their invitation.", display(&name)))
                }
                Err(error) => return Err(error),
            }
        }
        let Some(name) = active else { return Ok(()) };
        self.out.emit(Update::Focus(display(&name)));
        let contact = display(&name);
        let peer = Peer::Saved(name.clone());
        match peer.destination(&self.profile) {
            Ok((_, mailbox)) => {
                self.out.notice(format!("Resumed conversation with {contact}."));
                self.retry(&name, mailbox)?;
            }
            Err(Error::InvalidMailboxAddress) => {
                self.out
                    .notice(format!("Saved conversation with {contact} paused. No usable mailbox address."));
                self.out
                    .notice(format!("Use /add {contact} with a fresh invitation before sending."));
            }
            Err(error @ (Error::ContactKeyChanged | Error::ContactUnverified)) => {
                self.out.notice(format!("Saved conversation with {contact} paused. {error}."));
                self.out
                    .notice(format!("Use /add {contact} and check their fingerprint before sending."));
            }
            Err(error) => return Err(error),
        }
        self.peer = Some(peer);
        Ok(())
    }

    /// ### Interpret a command, message or answer to a pending prompt
    ///
    /// #### Arguments
    ///
    /// * `line` - Command, message or response to the current prompt
    ///
    /// #### Errors
    ///
    /// * Contact, profile, invitation or relay errors are returned to the session
    fn input(&mut self, line: &str) -> VayuResult<bool> {
        match mem::take(&mut self.prompt) {
            Prompt::Invitation(name) if !line.trim().is_empty() => self.add(name, line)?,
            Prompt::Fingerprint(name, invitation, digest, _) if !line.trim().is_empty() => {
                if !line.trim().eq_ignore_ascii_case(&digest) {
                    self.out.error("Fingerprint mismatch. Contact verification was cancelled.");
                } else {
                    let had_chat = self.profile.conversations()?.contains(&name);
                    self.profile.verify_invitation(&name, &invitation)?;
                    if had_chat && !self.profile.conversations()?.contains(&name) {
                        self.out.emit(Update::Retire(display(&name)));
                        self.out.emit(Update::Chats(self.profile.conversations()?));
                    }
                    self.select(name, invitation, "Contact verified")?;
                }
            }
            Prompt::Reset if line.trim() == "yes" => {
                if !matches!(self.peer, Some(Peer::Saved(_))) {
                    return Err(Error::NoActiveConversation);
                }
                self.profile.forget_conversation()?;
                self.peer = None;
                self.out.emit(Update::Reset);
                self.out.emit(Update::Chats(self.profile.conversations()?));
            }
            Prompt::Command => match line {
                "" => {}
                "/quit" => return Ok(true),
                "/help" => self.out.emit(Update::Help),
                "/contacts" => {
                    let chats = self.profile.conversations()?;
                    let active = match &self.peer {
                        Some(Peer::Saved(name) | Peer::Invited(name, _)) => Some(name),
                        None => None,
                    };
                    let rows = self
                        .profile
                        .contacts()?
                        .into_iter()
                        .map(|(name, status)| output::Contact {
                            active: active == Some(&name),
                            saved: chats.contains(&name),
                            invited: self.invitations.contains_key(&name),
                            changed: status == ContactStatus::KeyChanged,
                            name,
                        })
                        .collect();
                    self.out.emit(Update::Contacts(rows));
                }
                _ if line.starts_with("/open ") => self.open_chat(line[6..].trim())?,
                "/share" => self.share()?,
                "/chat" => self.chat()?,
                "/retry" => {
                    let peer = self.peer.as_ref().ok_or(Error::NoActiveConversation)?;
                    let (name, mailbox) = peer.destination(&self.profile)?;
                    let contact = name.to_owned();
                    if self.retry(&contact, mailbox)? == 0 {
                        self.out.notice("No messages awaiting confirmation.");
                    }
                }
                "/reset" => self.prompt = Prompt::Reset,
                "/add" => self.out.notice("Usage: /add NAME"),
                _ if line.starts_with("/add ") => {
                    let name = line["/add ".len()..].trim();
                    if name.is_empty() {
                        return Err(Error::ContactNameRequired);
                    }
                    self.prompt = Prompt::Invitation(name.to_owned());
                }
                _ if line.starts_with("/send ") => self.message(&line["/send ".len()..])?,
                _ if line.starts_with('/') => self.out.error("Unknown command. Type /help for commands."),
                _ => self.message(line)?,
            },
            _ => self.out.notice("Cancelled."),
        }
        Ok(false)
    }

    /// ### Print a public invitation and independently comparable fingerprint
    ///
    /// #### Errors
    ///
    /// * Profile, key-package or fingerprint errors prevent invitation generation
    fn share(&mut self) -> VayuResult<()> {
        let invitation = Invitation::share(&mut self.profile)?;
        self.out
            .emit(Update::Share(invitation, fingerprint(&self.profile.contact_key()?)?));
        Ok(())
    }

    /// ### Check the whole invitation before consulting or updating trust
    ///
    /// #### Arguments
    ///
    /// * `name` - Local name for the contact
    /// * `text` - Pasted invitation to validate
    ///
    /// #### Errors
    ///
    /// * Invitation validation, profile or fingerprint errors prevent selection
    fn add(&mut self, name: String, text: &str) -> VayuResult<()> {
        // Accept the label printed by /share when a whole output line is copied.
        let text = text.trim().strip_prefix("Invitation:").unwrap_or(text).trim();
        let invitation = Invitation::parse(text)?;
        if invitation.public_key() == self.profile.contact_key()? {
            return Err(Error::OwnContactKey);
        }
        if invitation.mailbox_address() == self.profile.mailbox_address() {
            self.out
                .error("This invitation points to your own mailbox. Ask for a different invitation.");
            return Ok(());
        }

        let digest = fingerprint(invitation.public_key())?;
        if matches!(self.out, Output::Plain) {
            self.out.notice(format!("Their fingerprint: {digest}"));
        }
        // Record a changed key before prompting, even if the user cancels or quits.
        let status = self.profile.check_invitation(&name, &invitation)?;
        match status {
            ContactStatus::Verified => {
                self.select(name, invitation, "Contact already verified")?;
                return Ok(());
            }
            ContactStatus::Unverified if matches!(self.out, Output::Plain) => {
                self.out.notice("This contact is unverified.")
            }
            ContactStatus::Unverified => {}
            ContactStatus::KeyChanged => self.out.error(format!("Warning: {}", Error::ContactKeyChanged)),
        }
        if matches!(self.out, Output::Plain) {
            self.out.notice("Compare through a trusted channel before proceeding.");
        }
        self.prompt = Prompt::Fingerprint(name, invitation, digest, status == ContactStatus::KeyChanged);
        Ok(())
    }

    /// ### Select a verified peer's mailbox and package
    ///
    /// #### Arguments
    ///
    /// * `name` - Local name for the verified contact
    /// * `invitation` - Validated invitation holding the signed mailbox
    /// * `status` - Status displayed before selecting the peer
    ///
    /// #### Errors
    ///
    /// * Storage or trust errors prevent opening a chat
    fn select(&mut self, name: String, invitation: Invitation, status: &str) -> VayuResult<()> {
        let saved = self.profile.conversations()?.contains(&name);
        if !saved {
            self.invitations.insert(name.clone(), invitation);
        }
        // Saving a contact in the TUI must not redirect an open conversation.
        if matches!(self.out, Output::Screen(_))
            && let Some(Peer::Saved(active) | Peer::Invited(active, _)) = &self.peer
            && active != &name
        {
            self.out.notice(format!(
                "{status}. Saved {}. Still chatting with {}. Open Contacts (Ctrl+L) to switch.",
                display(&name),
                display(active)
            ));
            return Ok(());
        }
        self.open_chat(&name)?;
        self.out.notice(format!("{status}. Selected {}.", display(&name)));
        Ok(())
    }

    /// ### Switch to a saved group or prepare an invitation for setup
    ///
    /// * `name` - Local contact selected with the mouse, keyboard or /open
    ///
    /// #### Errors
    ///
    /// * Missing chats, trust warnings and storage failures leave the selection unchanged
    fn open_chat(&mut self, name: &str) -> VayuResult<()> {
        let peer = if let Some(invitation) = self.invitations.get(name) {
            let peer = Peer::Invited(name.to_owned(), invitation.clone());
            peer.destination(&self.profile)?;
            peer
        } else {
            self.profile.select_conversation(name)?;
            Peer::Saved(name.to_owned())
        };
        self.out.emit(Update::Focus(display(name)));
        self.out.emit(Update::Setup(matches!(peer, Peer::Invited(..))));
        self.peer = Some(peer);
        Ok(())
    }

    /// ### Create the group and send its Welcome through the relay
    ///
    /// #### Errors
    ///
    /// * Contact verification, group creation or relay errors prevent successful setup
    fn chat(&mut self) -> VayuResult<()> {
        let (name, invitation) = self.peer.as_ref().ok_or(Error::ContactUnverified)?.invitation(&self.profile)?;
        let result = self.profile.invite_with(name, invitation.key_package(), |welcome| {
            match self.link.forward(invitation.mailbox_address(), PayloadKind::Welcome, &welcome) {
                // An explicit rejection leaves the local group uncreated. If the reply
                // was lost, keep the group in case the other client already joined.
                Err(
                    error @ (Error::RelayRecipientDisconnected | Error::RelayQueueFull | Error::RelayFrameTooLarge),
                ) => Err(error),
                Ok(Submission::Queued) => Err(Error::InvalidRelayFrame),
                outcome => Ok(outcome),
            }
        })?;
        result?;
        self.out.emit(Update::Chats(self.profile.conversations()?));
        self.invitations.remove(name);
        self.peer = Some(Peer::Saved(name.to_owned()));
        self.out.emit(Update::Setup(false));
        self.out
            .notice("Relay accepted the conversation invitation. Recipient confirmation is unavailable.");
        Ok(())
    }

    /// ### Encrypt text for the active contact, then submit it for forwarding
    ///
    /// #### Arguments
    ///
    /// * `text` - UTF-8 message to encrypt and forward
    ///
    /// #### Errors
    ///
    /// * Contact, encryption, profile or relay errors prevent successful submission
    fn message(&mut self, text: &str) -> VayuResult<()> {
        if text.is_empty() {
            return Ok(());
        }
        if text.len() > MAX_MESSAGE_BYTES {
            self.out
                .error(format!("Message is too long (maximum {MAX_MESSAGE_BYTES} UTF-8 bytes)."));
            return Ok(());
        }
        let peer = self.peer.as_ref().ok_or(Error::NoActiveConversation)?;
        let (name, mailbox) = peer.destination(&self.profile)?;
        let pending = self.profile.prepare_message(name, mailbox, text)?;
        let number = pending.number;
        match self.link.forward(mailbox, PayloadKind::Message, &pending.ciphertext) {
            Ok(status) => self
                .out
                .emit(Update::Submitted(display(name), number, Some(display(text)), status)),
            Err(error) => {
                // Keep the exact ciphertext if the response was lost. A definite
                // refusal must not turn into an unexpected send on the next login.
                if !self.link.failed() {
                    self.profile.discard_rejected(number)?;
                }
                return Err(error);
            }
        }
        Ok(())
    }

    /// ### Resubmit the exact encrypted bytes without advancing the MLS ratchet
    ///
    /// #### Arguments
    ///
    /// * `name` - Saved conversation owner
    /// * `mailbox` - Verified destination of the saved conversation
    ///
    /// #### Errors
    ///
    /// * Trust or storage errors block the retry
    /// * A socket failure leaves all outstanding messages available on reconnect
    fn retry(&mut self, name: &str, mailbox: MailboxAddress) -> VayuResult<usize> {
        let pending = self.profile.pending_for(name, mailbox)?;
        for message in &pending {
            let number = message.number;
            match self.link.forward(mailbox, PayloadKind::Message, &message.ciphertext) {
                Ok(status) => self.out.emit(Update::Submitted(display(name), number, None, status)),
                Err(error) if self.link.failed() => return Err(error),
                Err(error) => self.out.error(format!("Could not retry message. {error}")),
            }
        }
        Ok(pending.len())
    }

    /// ### Authenticate a Welcome or message before announcing or displaying it
    ///
    /// #### Arguments
    ///
    /// * `kind` - Untrusted transport hint for the payload
    /// * `bytes` - Encoded MLS Welcome or encrypted message
    ///
    /// #### Errors
    ///
    /// * Contact, authentication, decryption or profile storage errors reject the payload
    fn delivery(&mut self, kind: PayloadKind, bytes: &[u8]) -> VayuResult<()> {
        match kind {
            PayloadKind::Welcome => {
                let selected = match &self.peer {
                    Some(Peer::Invited(name, _)) => Some(name.as_str()),
                    _ => None,
                };
                let pending: Vec<_> = self.invitations.keys().cloned().collect();
                if pending.is_empty() {
                    return Err(Error::ContactUnverified);
                }
                let name = self.profile.join_pending(bytes, &pending, selected)?;
                self.invitations.remove(&name);
                self.out.emit(Update::Chats(self.profile.conversations()?));
                if selected == Some(&name) {
                    self.peer = Some(Peer::Saved(name.clone()));
                    self.out.emit(Update::Setup(false));
                }
                self.out.notice(format!("Conversation with {} ready.", display(&name)));
            }
            PayloadKind::Message => {
                let (name, text, receipt) = self.profile.receive_in_chat(bytes)?;
                if let Some(text) = text {
                    self.out.emit(Update::Received(display(&name), display(&text)));
                }
                // A failed receipt cannot undo the profile commit or reject the text.
                if let Err(error) = self.link.acknowledge(receipt) {
                    self.out.error(format!("Could not send the receipt. {error}"));
                }
            }
        }
        Ok(())
    }
}

/// ### Render terminal control characters as text
///
/// #### Arguments
///
/// * `text` - Text to display safely in the terminal
fn display(text: &str) -> String {
    let mut visible = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            visible.extend(character.escape_default());
        } else {
            visible.push(character);
        }
    }
    visible
}
