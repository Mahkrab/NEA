//! Drive the default terminal with real key and mouse sequences.
//! Check the reconstructed display because Ratatui only redraws changed cells.

use std::{io::Write, path::Path, time::Instant};

use base64::{Engine, engine::general_purpose::STANDARD};

use super::{VAYU, TIMEOUT, Terminal, PtySize, PASSPHRASE, CommandBuilder, relay, resume};

/// ### A disposable client with an emulated terminal screen
struct Client {
    terminal: Terminal,
    parser: vt100::Parser,
}

impl Client {
    /// ### Open a saved test profile in the full-screen interface
    ///
    /// * `path` - Disposable profile
    /// * `port` - Local test relay
    fn open(path: &Path, port: &str) -> Self {
        let mut command = CommandBuilder::new(VAYU);
        // Exercise the terminal fallback without modifying the developer's clipboard.
        command.env("SSH_CONNECTION", "test");
        command.env("TERM", "xterm-256color");
        command.args(["--profile", path.to_str().unwrap(), "--port", port]);
        let mut terminal = Terminal::spawn(command);
        terminal.hidden("Profile passphrase: ", PASSPHRASE);
        let mut client = Self { terminal, parser: vt100::Parser::default() };
        client.wait("Ctrl+K Actions");
        assert!(client.parser.screen().alternate_screen());
        client
    }

    /// ### Wait for visible text without logging the contents of the terminal
    ///
    /// * `text` - A known label or synthetic message
    #[track_caller]
    fn wait(&mut self, text: &str) -> String {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let screen = self.parser.screen().contents();
            if screen.contains(text) {
                return screen;
            }
            let bytes = self
                .terminal
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|_| panic!("missing screen text: {text}"));
            self.parser.process(&bytes);
        }
    }

    /// ### Send raw terminal input without adding a newline
    ///
    /// * `keys` - UTF-8 text or control sequences
    fn keys(&mut self, keys: &str) {
        self.terminal.writer.write_all(keys.as_bytes()).unwrap();
        self.terminal.writer.flush().unwrap();
    }

    /// ### Capture an explicit OSC 52 copy request inside the test PTY
    ///
    /// * `shortcut` - Copy the local invitation or fingerprint
    fn copied(&mut self, shortcut: &str) -> String {
        self.keys(shortcut);
        let mut stream = Vec::new();
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let bytes = self
                .terminal
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            self.parser.process(&bytes);
            stream.extend(bytes);
            if let Some(start) = stream.windows(7).position(|part| part == b"\x1b]52;c;")
                && let Some(end) = stream[start..].iter().position(|byte| *byte == 7)
            {
                return String::from_utf8(STANDARD.decode(&stream[start + 7..start + end]).unwrap()).unwrap();
            }
        }
    }

    /// ### Share the two values separately without using the system clipboard
    fn share(&mut self) -> (String, String) {
        self.keys("\x13");
        self.wait("Your invitation");
        self.wait("Navigate");
        let token = self.copied("\x19");
        let fingerprint = self.copied("\x06");
        self.keys("\x1b");
        self.wait("Ctrl+K Actions");
        (token, fingerprint)
    }

    /// ### Complete contact verification with the other test client's known fingerprint
    ///
    /// * `name` - Local name
    /// * `details` - Invitation and independently copied fingerprint
    fn verify(&mut self, name: &str, details: (String, String)) {
        self.keys("\x0e");
        self.wait("Contact name");
        self.keys(&format!("{name}\r"));
        self.wait("Paste invitation");
        self.keys(&format!("\x1b[200~{}\x1b[201~\r", details.0));
        self.wait("Trusted fingerprint");
        self.keys(&format!("\x1b[200~{}\x1b[201~\r", details.1));
        self.wait("Contact verified");
    }

    /// ### Check terminal restoration after the child exits
    fn closed(mut self, success: bool) {
        self.terminal.exit(success);
        while let Ok(bytes) = self.terminal.output.recv_timeout(TIMEOUT) {
            self.parser.process(&bytes);
        }
        assert!(!self.parser.screen().alternate_screen());
        assert!(!self.parser.screen().contents().contains(PASSPHRASE));
    }
}

/// ### An incoming message leaves the draft and cursor intact until the user clicks Send
#[test]
fn incoming_message_preserves_draft_and_mouse_send_confirms() {
    let root = tempfile::tempdir().unwrap();
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    drop(resume::saved_chat(&bell_path, &watson_path).unwrap());
    let (_relay, port) = relay();
    let mut bell = Client::open(&bell_path, &port);
    bell.wait("To Watson");
    let (mut watson, _) = resume::reopen(&watson_path, &port);
    bell.keys("Café !\x1b[D");
    bell.wait("Café !");
    watson.line("Still typing?");
    let screen = bell.wait("Still typing?");
    assert!(screen.contains("Café !"));
    bell.keys("☕");
    bell.wait("Café ☕!");
    // SGR mouse coordinates are one-based. The default PTY is 80 by 24.
    bell.keys("\x1b[<0;74;21M\x1b[<0;74;21m");
    watson.until("Bell: Café ☕!");
    bell.wait("Confirmed");
    bell.keys("\x11");
    bell.closed(true);
}

/// ### Exercise menus, cancellation, paste isolation and a relay failure after resize
#[test]
fn screen_actions_and_resize_preserve_the_session() {
    let root = tempfile::tempdir().unwrap();
    drop(vayu::profile::Profile::create(root.path(), PASSPHRASE).unwrap());
    let (relay, port) = relay();
    let mut client = Client::open(root.path(), &port);
    client.wait("Start a private chat");
    client.keys("\x0b");
    client.wait("Retry pending");
    client.keys("\x1b[B\r");
    client.wait("Contact name");
    client.keys("Watson\r");
    client.wait("Paste invitation from Watson");
    client.keys("\x1b");
    client.wait("Cancelled.");
    client.keys("\x13");
    client.wait("Your invitation");
    client.wait("vayu2:");
    client.wait("Ctrl+T Select");
    client.keys("\x14");
    client.wait("Drag to select");
    client.wait("vayu2:");
    client.keys("\x1b");
    client.wait("Your invitation");
    client.wait("Navigate");
    client.keys("\x1b");
    client.wait("Ctrl+K Actions");
    client.keys("\x1b[200~Draft\n/quit\x1b[201~");
    client.wait("Draft /quit");
    client
        .terminal
        .master
        .resize(PtySize { rows: 28, cols: 110, ..PtySize::default() })
        .unwrap();
    client.parser.set_size(28.try_into().unwrap(), 110.try_into().unwrap());
    client.wait("QUICK ACTIONS");
    client.wait("Draft /quit");
    client.keys("\x1b[<0;5;28M\x1b[<0;5;28m");
    client.wait("Ctrl+X");
    client.wait("Navigate");
    client.keys("\x1b");
    client.wait("Ctrl+K Actions");
    client.keys("\r");
    let screen = client.wait("Error:");
    assert!(screen.contains("Draft /quit"));
    drop(relay);
    client.wait("Relay connection lost.");
    client.closed(false);
}

/// ### Start a chat using just shortcuts and check delivery after the recipient leaves
#[test]
fn shortcuts_establish_a_chat_and_show_queued_delivery() {
    let root = tempfile::tempdir().unwrap();
    let (server, port) = relay();
    let open = |name: &str| {
        let path = root.path().join(name);
        drop(vayu::profile::Profile::create(&path, PASSPHRASE).unwrap());
        Client::open(&path, &port)
    };
    let mut bell = open("bell");
    let mut watson = open("watson");
    let bell_details = bell.share();
    let watson_details = watson.share();
    bell.verify("Watson", watson_details);
    watson.verify("Bell", bell_details);
    bell.keys("Waiting for Watson");
    bell.wait("Waiting for Watson");
    bell.keys("\r");
    bell.wait("Start the chat with Ctrl+G first");
    bell.keys("\x07");
    watson.wait("Conversation with Bell ready.");
    watson.keys("\x11");
    watson.closed(true);
    bell.wait("Relay accepted the conversation");
    assert!(bell.wait("Waiting for Watson").contains("To Watson"));
    bell.keys("\r");
    assert!(!bell.wait("Queued · waiting at relay").contains("#1"));
    let mut watson = Client::open(&root.path().join("watson"), &port);
    watson.wait("Waiting for Watson");
    let screen = bell.wait("Confirmed · received by their device");
    assert!(!screen.contains("Queued"));
    assert!(!screen.contains("#1"));
    drop(server);
}

/// ### Adding a contact or cancelling an invitation keeps the draft with its recipient
#[test]
fn contacts_preserve_the_open_chat_and_draft() {
    let root = tempfile::tempdir().unwrap();
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    let holmes_path = root.path().join("holmes");
    drop(resume::saved_chat(&bell_path, &watson_path).unwrap());
    drop(vayu::profile::Profile::create(&holmes_path, PASSPHRASE).unwrap());
    let (_server, port) = relay();
    let mut bell = Client::open(&bell_path, &port);
    let mut holmes = Client::open(&holmes_path, &port);
    let (mut watson, _) = resume::reopen(&watson_path, &port);
    bell.wait("To Watson");
    bell.keys("Only for Watson\x1b[1;5D");
    bell.wait("Only for Watson");
    bell.verify("Holmes", holmes.share());
    bell.wait("Still chatting with Watson.");
    bell.keys("\x0c");
    bell.wait("Ready");
    bell.wait("Open chat");
    bell.wait("Navigate");
    // Click Holmes, the first alphabetical entry on an 80 × 24 screen.
    bell.keys("\x1b[<0;6;6M\x1b[<0;6;6m");
    assert!(!bell.wait("To Holmes").contains("Only for Watson"));
    bell.keys("Holmes draft");
    bell.wait("Holmes draft");
    bell.keys("\x0c");
    bell.wait("Type to find");
    bell.keys("zz");
    bell.wait("No matching contacts");
    bell.keys("\x7f\x7f\x1b[200~WAT\x1b[201~");
    bell.wait("Find: WAT");
    bell.keys("\r");
    bell.wait("To Watson");
    bell.wait("Only for Watson");
    bell.keys("\x0e");
    bell.wait("Contact name");
    bell.keys("Hudson\r");
    bell.wait("Paste invitation from Hudson");
    bell.keys("\x1b");
    bell.wait("Cancelled.");
    assert!(bell.wait("Only for Watson").contains("To Watson"));
    // Ctrl+Left parked the cursor before Watson, even across the switch.
    bell.keys("Dr \x1b[1;5C");
    bell.wait("Only for Dr Watson");
    bell.keys("\x17Watson!\r");
    watson.until("Bell: Only for Dr Watson!");

    bell.wait("Confirmed");
    bell.keys("/open Holmes\r");
    bell.wait("To Holmes");
    assert!(!bell.wait("Holmes draft").contains("/open"));
    bell.keys("\x11");
    bell.closed(true);

    let mut bell = Client::open(&bell_path, &port);
    bell.wait("To Watson");
    bell.keys("\x0c");
    bell.wait("Holmes");
    bell.wait("Navigate");
    bell.keys("\x1b[B\r");
    bell.wait("To Watson");
    bell.keys("\x11");
    bell.closed(true);
}

/// ### Cancelling a replacement key retains the warning without trusting the new key
#[test]
fn contacts_flag_a_cancelled_key_change() {
    let root = tempfile::tempdir().unwrap();
    let bell_path = root.path().join("bell");
    drop(resume::saved_chat(&bell_path, &root.path().join("watson")).unwrap());
    let other = root.path().join("other");
    drop(vayu::profile::Profile::create(&other, PASSPHRASE).unwrap());
    let (_server, port) = relay();
    let mut bell = Client::open(&bell_path, &port);
    let (token, fingerprint) = Client::open(&other, &port).share();
    bell.terminal
        .master
        .resize(PtySize { rows: 12, cols: 40, ..PtySize::default() })
        .unwrap();
    bell.parser.set_size(12.try_into().unwrap(), 40.try_into().unwrap());
    bell.wait("To Watson");
    bell.keys("\x0e");
    bell.wait("Contact name");
    bell.keys("Watson\r");
    bell.wait("Paste invitation");
    bell.keys(&format!("\x1b[200~{token}\x1b[201~\r"));
    bell.wait("Key changed");
    bell.wait("Trusted fingerprint");
    bell.wait("Scroll");
    bell.keys("\x1b[6~\x1b[6~");
    bell.wait(&fingerprint[36..]);
    bell.keys("\x1b");
    bell.wait("Cancelled.");
    bell.keys("\x0c");
    bell.wait("Check key");
    bell.wait("Navigate");
    bell.keys("\r");
    bell.wait("Paste invitation from Wat");
    bell.keys("\x11");
    bell.closed(true);
}

/// ### A second Welcome, messages and a receipt arrive while another conversation is open
#[test]
fn three_clients_switch_without_mixing_messages() {
    let root = tempfile::tempdir().unwrap();
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    let holmes_path = root.path().join("holmes");
    drop(resume::saved_chat(&bell_path, &watson_path).unwrap());
    drop(vayu::profile::Profile::create(&holmes_path, PASSPHRASE).unwrap());
    let (_server, port) = relay();
    let mut bell = Client::open(&bell_path, &port);
    let mut holmes = Client::open(&holmes_path, &port);
    bell.wait("To Watson");
    bell.keys("Queued for Watson\r");
    bell.wait("Queued");
    let details = bell.share();
    bell.verify("Holmes", holmes.share());
    holmes.verify("Bell", details);
    holmes.keys("\x07");
    bell.wait("Conversation with Holmes ready.");
    holmes.keys("From Holmes\r");
    holmes.wait("Confirmed");
    bell.wait("Contacts 1");
    bell.keys("\x0c");
    bell.wait("1 unread  Holmes");
    bell.wait("Enter  Open chat");
    bell.wait("Navigate");
    bell.keys("\x1b[<0;6;6M\x1b[<0;6;6m");
    bell.wait("To Holmes");
    let screen = bell.wait("From Holmes");
    assert!(!screen.contains("Queued for Watson"));
    assert!(!screen.contains("Contacts 1"));
    let (mut watson, _) = resume::reopen(&watson_path, &port);
    watson.until("Bell: Queued for Watson");
    watson.line("From Watson");
    watson.until("confirmed receipt");
    bell.keys("For Holmes only\r");
    holmes.wait("For Holmes only");
    let screen = bell.wait("Confirmed");
    assert!(!screen.contains("From Watson"));
    bell.keys("\x0c");
    bell.wait("Navigate");
    bell.keys("\x1b[B\r");
    bell.wait("To Watson");
    let screen = bell.wait("From Watson");
    assert!(screen.contains("Confirmed"));
    assert!(!screen.contains("From Holmes"));
    bell.keys("\x11");
    bell.closed(true);
    let mut bell = Client::open(&bell_path, &port);
    bell.wait("To Watson");
    bell.keys("/open Holmes\r");
    assert!(!bell.wait("To Holmes").contains("Start a private chat"));
    bell.terminal
        .master
        .resize(PtySize { rows: 28, cols: 110, ..PtySize::default() })
        .unwrap();
    bell.parser.set_size(28.try_into().unwrap(), 110.try_into().unwrap());
    bell.wait("QUICK ACTIONS");
    bell.wait("Watson");
    // The other saved chat sits immediately below the selected name.
    bell.keys("\x1b[<0;7;6M\x1b[<0;7;6m");
    bell.wait("To Watson");
    bell.keys("\x1b[<0;7;6M\x1b[<0;7;6m");
    bell.wait("To Holmes");
    bell.keys("Still connected\r");
    holmes.wait("Still connected");
    bell.wait("Confirmed");
}

/// ### A background arrival must not move a chat that was left partway up the transcript
#[test]
fn switching_restores_the_reading_position_until_latest() -> vayu::Result<()> {
    use vayu::{invitation::Invitation, profile::Profile};

    let root = tempfile::tempdir()?;
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    {
        let (mut bell, _) = resume::saved_chat(&bell_path, &watson_path)?;
        let mut holmes = Profile::create(&root.path().join("holmes"), PASSPHRASE)?;
        let invitation = Invitation::parse(&Invitation::share(&mut holmes)?)?;
        bell.verify_invitation("Holmes", &invitation)?;
        holmes.verify_invitation("Bell", &Invitation::parse(&Invitation::share(&mut bell)?)?)?;
        holmes.join("Bell", &bell.invite("Holmes", invitation.key_package())?)?;
        bell.select_conversation("Watson")?;
    }
    let (_server, port) = relay();
    let mut bell = Client::open(&bell_path, &port);
    let (mut watson, _) = resume::reopen(&watson_path, &port);
    bell.wait("To Watson");
    for i in 1..=9 {
        watson.line(&format!("History {i}"));
        bell.wait(&format!("History {i}"));
    }
    bell.keys("\x1b[5~");
    bell.wait("Latest");
    let anchor = bell
        .parser
        .screen()
        .contents()
        .lines()
        .filter(|line| line.contains("History"))
        .collect::<Vec<_>>()
        .join("|");
    assert!(anchor.contains("History 7"));
    bell.keys("\x0c");
    bell.wait("Navigate");
    bell.keys("\r");
    bell.wait("To Holmes");
    watson.line(&"Long reply ".repeat(25));
    bell.wait("Contacts 1");
    bell.keys("\x0c");
    bell.wait("1 unread  Watson");
    bell.keys("wat\r");
    bell.wait("To Watson");
    let screen = bell.wait("1 new");
    assert_eq!(
        anchor,
        screen
            .lines()
            .filter(|line| line.contains("History"))
            .collect::<Vec<_>>()
            .join("|")
    );
    bell.keys("\x1b");
    bell.wait("Long reply");
    bell.keys("\x0c");
    let contacts = bell.wait("Navigate");
    assert!(!contacts.contains("unread"));
    Ok(())
}

/// ### Rehearse O14 with two new contacts without making a claim about human usability
#[test]
fn two_new_contacts_keep_their_recipients_through_resize_and_reconnect() {
    let root = tempfile::tempdir().unwrap();
    let (_relay, port) = relay();
    let open = |name: &str| {
        let path = root.path().join(name);
        drop(vayu::profile::Profile::create(&path, PASSPHRASE).unwrap());
        Client::open(&path, &port)
    };
    let mut bell = open("bell");
    let mut watson = open("watson");
    let mut holmes = open("holmes");
    let details = bell.share();
    bell.verify("Watson", watson.share());
    watson.verify("Bell", details);
    bell.keys("\x07");
    watson.wait("Conversation with Bell ready.");
    bell.wait("Relay accepted the conversation");

    let details = bell.share();
    bell.verify("Holmes", holmes.share());
    holmes.verify("Bell", details);
    bell.wait("to switch.");
    bell.keys("Blue notebook");
    bell.wait("Blue notebook");
    bell.keys("\x0c");
    bell.wait("Navigate");
    bell.keys("holm\r");
    bell.wait("To Holmes");
    bell.wait("Ctrl+G Start chat");
    // Click Start in the 80 × 24 composer. Sending still needs another action.
    bell.keys("\x1b[<0;74;21M\x1b[<0;74;21m");
    holmes.wait("Conversation with Bell ready.");
    bell.wait("Relay accepted the conversation");
    bell.keys("Green folder");
    bell.wait("Green folder");
    watson.keys("Still there?\r");
    bell.wait("Contacts 1");
    bell.terminal
        .master
        .resize(PtySize { rows: 28, cols: 110, ..PtySize::default() })
        .unwrap();
    bell.parser.set_size(28.try_into().unwrap(), 110.try_into().unwrap());
    bell.wait("QUICK ACTIONS");
    let screen = bell.wait("Green folder");
    assert!(screen.contains("To Holmes"));
    assert!(!screen.contains("Blue notebook"));
    bell.keys("\r");
    holmes.wait("Green folder");
    bell.wait("Confirmed · received by their device");
    bell.keys("\x0c");
    bell.wait("Navigate");
    bell.keys("wat\r");
    bell.wait("To Watson");
    bell.wait("Blue notebook");
    bell.wait("Still there?");
    watson.keys("\x11");
    watson.closed(true);
    bell.keys("\r");
    bell.wait("Queued · waiting at relay");
    bell.keys("\x11");
    bell.closed(true);

    let mut bell = Client::open(&root.path().join("bell"), &port);
    bell.wait("To Watson");
    bell.wait("Queued · waiting at relay");
    let mut watson = Client::open(&root.path().join("watson"), &port);
    assert!(!watson.wait("Blue notebook").contains("Green folder"));
    bell.wait("Confirmed · received by their device");
    // Read a fresh frame before checking that Holmes never saw Watson's message.
    bell.keys("/open Holmes\r");
    bell.wait("To Holmes");
    bell.keys("Back online\r");
    assert!(!holmes.wait("Back online").contains("Blue notebook"));
}
