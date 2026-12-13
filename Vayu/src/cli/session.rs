//! Interactive commands for a verified contact and their mailbox.
//!
//! The profile keeps the mailbox and MLS state. The selected invitation
//! supplies the single-use package for starting a conversation.

mod peer;

use std::{
    io::{self, Write},
    sync::mpsc,
    thread, mem,
};

use vayu::{
    Error, Result as VayuResult,
    invitation::Invitation,
    profile::{Profile, ContactStatus, fingerprint},
    relay::{MAILBOX_LIMIT, PayloadKind, RelayConnection},
};

use peer::Peer;
use super::{
    CliError, Result,
    link::{Event, Link, Submission},
};

/// ### Interactive commands shown to the user
const HELP: &str = "/share       Generate a fresh invitation and show my fingerprint.
/add NAME    Paste their invitation and verify their fingerprint if needed.
/chat        Start a conversation with the selected contact.
/reset       Ask to remove the local conversation and keep contacts.
/help        Show these commands.
/quit        Close the client.

For a new conversation, both clients use /share and /add before one uses /chat.
Compare fingerprints in person or through an already trusted channel.
Type a message on its own line. Use /send TEXT for text beginning with a slash.
Unlocking your profile resumes your saved chat when the contact has a verified mailbox.
Both clients must be online to start a chat. The relay can queue messages in memory
for up to 14 days. Reconnecting collects them automatically. Stopping the relay clears the queue.
Your client sends a receipt to the relay after it accepts a message.";

/// ### Maximum UTF-8 message length in bytes
const MAX_MESSAGE_BYTES: usize = 32 * 1024;

/// ### Terminal input expected next
#[derive(Default)]
enum Prompt {
    #[default]
    Command,
    Invitation(String),
    Fingerprint(String, Invitation),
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
    prompt: Prompt,
    link: Link,
}

/// ### Read commands and display authenticated incoming messages while idle
///
/// #### Arguments
///
/// * `profile` - Unlocked profile used by the session
/// * `connection` - Registered relay connection
///
/// #### Errors
///
/// * Terminal, profile or relay errors end the session
pub(super) fn run(profile: Profile, connection: RelayConnection) -> Result<()> {
    // Leave room for a full mailbox alongside normal events. An immediate reply
    // may have to wait for the reader to pass all queued messages to this channel.
    let (events, input) = mpsc::sync_channel(MAILBOX_LIMIT + 32);
    let link = Link::start(connection, events.clone()).map_err(CliError::RelayLost)?;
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

    let mut session = Session { profile, peer: None, prompt: Prompt::Command, link };
    println!("Connected to local relay. Type /help for commands.");
    session.resume()?;
    loop {
        print!("{}", session.prompt.label());
        io::stdout().flush()?;
        match input.recv() {
            Ok(Event::Input(line)) => {
                let Some(line) = line? else { return Ok(()) };
                match session.input(line.trim_end_matches(['\r', '\n'])) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(error) if session.link.failed() => {
                        println!("Relay acceptance is unconfirmed.");
                        return Err(CliError::RelayLost(error));
                    }
                    Err(error) => println!("Error: {error}"),
                }
            }
            Ok(Event::Delivery(kind, bytes)) => {
                println!();
                if let Err(error) = session.delivery(kind, &bytes) {
                    println!("Incoming payload rejected: {error}");
                }
            }
            Ok(Event::RelayLost(error)) => {
                println!();
                return Err(CliError::RelayLost(error));
            }
            Err(_) => return Err(CliError::RelayLost(Error::RelayIo(io::ErrorKind::BrokenPipe.into()))),
        }
    }
}

impl Session {
    /// ### Resume the profile's single conversation after mailbox login
    ///
    /// Keep a blocked contact selected so attempts to send explain what needs
    /// verifying. The user can still run `/add` or `/reset` in the same session.
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the conversation or contact cannot be read
    fn resume(&mut self) -> VayuResult<()> {
        let Some(name) = self.profile.conversation_contact()? else { return Ok(()) };
        let contact = display(&name);
        let peer = Peer::Saved(name);
        match peer.destination(&self.profile) {
            Ok(_) => println!("Resumed conversation with {contact}."),
            Err(Error::InvalidMailboxAddress) => {
                println!("Saved conversation with {contact} paused. No usable mailbox address.");
                println!("Use /add {contact} with a fresh invitation before sending.");
            }
            Err(error @ (Error::ContactKeyChanged | Error::ContactUnverified)) => {
                println!("Saved conversation with {contact} paused. {error}.");
                println!("Use /add {contact} and check their fingerprint before sending.");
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
            Prompt::Fingerprint(name, invitation) if !line.trim().is_empty() => {
                if !line.trim().eq_ignore_ascii_case(&fingerprint(invitation.public_key())?) {
                    println!("Fingerprint mismatch. Contact verification was cancelled.");
                } else {
                    self.profile.verify_invitation(&name, &invitation)?;
                    self.select(name, invitation, "Contact verified");
                }
            }
            Prompt::Reset if line.trim() == "yes" => {
                self.profile.forget_conversation()?;
                self.peer = None;
                println!("Local conversation removed. Exchange fresh invitations before starting again.");
            }
            Prompt::Command => match line {
                "" => {}
                "/quit" => return Ok(true),
                "/help" => println!("{HELP}"),
                "/share" => self.share()?,
                "/chat" => self.chat()?,
                "/reset" => self.prompt = Prompt::Reset,
                "/add" => println!("Usage: /add NAME"),
                _ if line.starts_with("/add ") => {
                    let name = line["/add ".len()..].trim();
                    if name.is_empty() {
                        return Err(Error::ContactNameRequired);
                    }
                    self.prompt = Prompt::Invitation(name.to_owned());
                }
                _ if line.starts_with("/send ") => self.message(&line["/send ".len()..])?,
                _ if line.starts_with('/') => println!("Unknown command. Type /help for commands."),
                _ => self.message(line)?,
            },
            _ => println!("Cancelled."),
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
        println!("Invitation: {invitation}");
        println!("My fingerprint: {}", fingerprint(&self.profile.contact_key()?)?);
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
            println!("This invitation points to your own mailbox. Ask for a different invitation.");
            return Ok(());
        }

        println!("Their fingerprint: {}", fingerprint(invitation.public_key())?);
        // Record a changed key before prompting, even if the user cancels or quits.
        match self.profile.check_invitation(&name, &invitation)? {
            ContactStatus::Verified => {
                self.select(name, invitation, "Contact already verified");
                return Ok(());
            }
            ContactStatus::Unverified => println!("This contact is unverified."),
            ContactStatus::KeyChanged => println!("Warning: {}", Error::ContactKeyChanged),
        }
        println!("Compare through a trusted channel before proceeding.");
        self.prompt = Prompt::Fingerprint(name, invitation);
        Ok(())
    }

    /// ### Select a verified peer's mailbox and package
    ///
    /// #### Arguments
    ///
    /// * `name` - Local name for the verified contact
    /// * `invitation` - Validated invitation holding the signed mailbox
    /// * `status` - Status displayed before selecting the peer
    fn select(&mut self, name: String, invitation: Invitation, status: &str) {
        println!("{status}. Selected {}.", display(&name));
        self.peer = Some(Peer::Invited(name, invitation));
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
        println!("Relay accepted the conversation invitation. Recipient confirmation is unavailable.");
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
            println!("Message is too long (maximum {MAX_MESSAGE_BYTES} UTF-8 bytes).");
            return Ok(());
        }
        let peer = self.peer.as_ref().ok_or(Error::NoActiveConversation)?;
        let (name, mailbox) = peer.destination(&self.profile)?;
        let encrypted = self.profile.encrypt_for(name, text)?;
        match self.link.forward(mailbox, PayloadKind::Message, &encrypted)? {
            Submission::Forwarded => println!("Relay accepted for forwarding. Recipient confirmation is unavailable."),
            Submission::Queued => {
                println!("Relay queued the message in memory. Recipient confirmation is unavailable.")
            }
        }
        Ok(())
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
                let (name, _) = self.peer.as_ref().ok_or(Error::ContactUnverified)?.invitation(&self.profile)?;
                self.profile.join(name, bytes)?;
                println!("Conversation with {} ready.", display(name));
            }
            PayloadKind::Message => {
                let name = self.profile.conversation_contact()?.ok_or(Error::NoActiveConversation)?;
                let (text, receipt) = self.profile.receive_with_receipt(bytes)?;
                println!("{}: {}", display(&name), display(&text));
                // A failed receipt cannot undo the profile commit or reject the text.
                if let Err(error) = self.link.acknowledge(receipt) {
                    println!("Could not send the receipt. {error}");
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
