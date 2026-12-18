//! Exercises the command-line entry points with a standalone relay and separate clients.

use std::process::Command;

const VAYU: &str = env!("CARGO_BIN_EXE_vayu");
const VAYUD: &str = env!("CARGO_BIN_EXE_vayud");

/// ### Check public help and that invalid arguments are not echoed
#[test]
fn help_and_argument_errors() {
    let help = Command::new(VAYU).arg("--help").output().unwrap();
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    assert!(!help.contains("vayu relay"));
    assert!(help.contains("--profile DIRECTORY"));
    assert!(help.contains("--tor"));

    let invalid = Command::new(VAYU).arg("--not-a-command=test-secret").output().unwrap();
    assert!(!invalid.status.success());
    let error = String::from_utf8(invalid.stderr).unwrap();
    assert!(error.contains("Invalid arguments"));
    assert!(!error.contains("test-secret"));
}

/// ### Keep relay startup separate from profile management
#[test]
fn client_and_daemon_reject_each_others_options() {
    let old = Command::new(VAYU).args(["relay", "--help"]).output().unwrap();
    assert!(!old.status.success());
    assert!(String::from_utf8(old.stderr).unwrap().contains("vayud"));

    let help = Command::new(VAYUD).arg("--help").output().unwrap();
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    assert!(help.contains("vayud [--port PORT]"));
    assert!(!help.contains("--profile"));

    let invalid_options: &[&[&str]] =
        &[&["--profile", "test-secret"], &["--port"], &["--port", "65536"], &["--port", "1", "--port", "2"]];
    for &args in invalid_options {
        let invalid = Command::new(VAYUD).args(args).output().unwrap();
        assert!(!invalid.status.success());
        let error = String::from_utf8(invalid.stderr).unwrap();
        assert!(error.contains("Invalid arguments"));
        assert!(!error.contains("test-secret"));
    }
    for args in [
        &["--tor", "--port", "7000"][..],
        &["--port", "7000", "--tor"],
        &["--tor", "--tor"],
        &["--socks-port", "0"],
        &["--socks-port", "65536"],
        &["--socks-port", "9050", "--port", "7000"],
        &["--port", "7000", "--socks-port", "9050"],
        &["--socks-port", "9050", "--socks-port", "9150"],
    ] {
        let result = Command::new(VAYU).args(args).output().unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8(result.stderr).unwrap().contains("Invalid arguments"));
    }
    let zero = Command::new(VAYU).args(["--port", "0"]).output().unwrap();
    assert!(!zero.status.success());
    assert!(String::from_utf8(zero.stderr).unwrap().contains("Invalid arguments"));
}

/// ### Check that the relay entry point reports a port already in use
#[test]
fn relay_reports_a_bind_failure() {
    let occupied = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let output = Command::new(VAYUD)
        .args(["--port", &occupied.local_addr().unwrap().port().to_string()])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Could not start the local relay")
    );
}

#[cfg(unix)]
mod terminal {
    #[cfg(feature = "sqlcipher")]
    mod interrupted;
    #[cfg(feature = "sqlcipher")]
    mod onion;
    #[cfg(all(target_os = "linux", feature = "sqlcipher"))]
    mod outage;
    #[cfg(feature = "sqlcipher")]
    mod resume;
    #[cfg(feature = "sqlcipher")]
    mod screen;

    use std::{
        io::{Read, Write},
        path::Path,
        sync::mpsc::{self, Receiver},
        thread,
        time::{Duration, Instant},
    };

    use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

    use super::{VAYU, VAYUD};

    const TIMEOUT: Duration = Duration::from_secs(15);
    const PASSPHRASE: &str = "fixture-only passphrase '£'";

    /// ### Test session with real terminal prompts and a bounded output wait
    struct Terminal {
        child: Box<dyn Child + Send + Sync>,
        master: Box<dyn MasterPty + Send>,
        writer: Box<dyn Write + Send>,
        output: Receiver<Vec<u8>>,
        pending: Vec<u8>,
    }

    impl Terminal {
        /// ### Start Vayu in a pseudo-terminal
        ///
        /// #### Arguments
        ///
        /// * `binary` - Client or daemon built by Cargo
        /// * `arguments` - Arguments supplied to that executable
        fn start(binary: &str, arguments: &[&str]) -> Self {
            let mut command = CommandBuilder::new(binary);
            command.args(arguments);
            Self::spawn(command)
        }

        /// ### Start a test command with its own terminal and output reader
        ///
        /// #### Arguments
        ///
        /// * `command` - Executable, arguments and optional isolated profile environment
        fn spawn(command: CommandBuilder) -> Self {
            let pair = native_pty_system().openpty(PtySize::default()).unwrap();
            let child = pair.slave.spawn_command(command).unwrap();
            drop(pair.slave);
            let mut reader = pair.master.try_clone_reader().unwrap();
            let writer = pair.master.take_writer().unwrap();
            let (chunks, output) = mpsc::channel();
            thread::spawn(move || {
                let mut buffer = [0; 2048];
                while let Ok(length @ 1..) = reader.read(&mut buffer) {
                    if chunks.send(buffer[..length].to_vec()).is_err() {
                        break;
                    }
                }
            });
            Self { child, master: pair.master, writer, output, pending: Vec::new() }
        }

        /// ### Read output until the expected text arrives
        ///
        /// #### Arguments
        ///
        /// * `expected` - Text to wait for in terminal output
        fn until(&mut self, expected: &str) -> String {
            self.until_with_timeout(expected, TIMEOUT)
        }

        /// ### Allow extra time for Tor to build a circuit in the live test
        ///
        /// #### Arguments
        ///
        /// * `expected` - Output marking the end of the wait
        /// * `timeout` - Maximum wait for this prompt
        fn until_with_timeout(&mut self, expected: &str, timeout: Duration) -> String {
            let deadline = Instant::now() + timeout;
            loop {
                if let Some(offset) = self
                    .pending
                    .windows(expected.len())
                    .position(|part| part == expected.as_bytes())
                {
                    let bytes: Vec<_> = self.pending.drain(..offset + expected.len()).collect();
                    return String::from_utf8_lossy(&bytes).into_owned();
                }
                match self.output.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(bytes) => self.pending.extend(bytes),
                    Err(error) => panic!(
                        "waiting for {expected:?}: {error}; received {:?}",
                        String::from_utf8_lossy(&self.pending)
                    ),
                }
            }
        }

        /// ### Send a line to the terminal
        ///
        /// #### Arguments
        ///
        /// * `text` - Line to send
        fn line(&mut self, text: &str) {
            writeln!(self.writer, "{text}").unwrap();
            self.writer.flush().unwrap();
        }

        /// ### Wait for a prompt and send hidden input
        ///
        /// #### Arguments
        ///
        /// * `prompt` - Prompt to wait for
        /// * `text` - Input to send without echo
        fn hidden(&mut self, prompt: &str, text: &str) {
            self.until(prompt);
            self.hidden_input(text);
        }

        /// ### Send text after terminal echo is disabled
        ///
        /// #### Arguments
        ///
        /// * `text` - Input to send without echo
        fn hidden_input(&mut self, text: &str) {
            let deadline = Instant::now() + TIMEOUT;
            // Wait for the passphrase reader to disable echo before emulating typing.
            while self
                .master
                .get_termios()
                .unwrap()
                .local_flags
                .iter_names()
                .any(|(name, _)| name == "ECHO")
            {
                assert!(Instant::now() < deadline, "terminal echo stayed enabled");
                thread::sleep(Duration::from_millis(5));
            }
            self.line(text);
        }

        /// ### Wait for the child and check its exit status
        ///
        /// #### Arguments
        ///
        /// * `success` - Expected process success status
        fn exit(&mut self, success: bool) {
            let deadline = Instant::now() + TIMEOUT;
            loop {
                if let Some(status) = self.child.try_wait().unwrap() {
                    assert_eq!(status.success(), success, "{status}");
                    return;
                }
                assert!(Instant::now() < deadline, "client did not exit");
                thread::sleep(Duration::from_millis(10));
            }
        }

        /// ### Start a client with a selected profile and port
        ///
        /// #### Arguments
        ///
        /// * `path` - Profile directory
        /// * `port` - Relay port
        fn client(path: &Path, port: &str) -> Self {
            Self::start(VAYU, &["--plain", "--profile", path.to_str().unwrap(), "--port", port])
        }

        #[cfg(feature = "sqlcipher")]
        /// ### Create a protected profile through the terminal
        ///
        /// #### Arguments
        ///
        /// * `path` - New profile directory
        /// * `port` - Relay port
        fn create(path: &Path, port: &str) -> Self {
            let mut client = Self::client(path, port);
            client.until("Create a new protected profile? [y/N] ");
            client.line("y");
            client.hidden("Choose a passphrase: ", PASSPHRASE);
            assert!(!client.until("Repeat the passphrase: ").contains(PASSPHRASE));
            client.hidden_input(PASSPHRASE);
            assert!(!client.until("Connected to local relay.").contains(PASSPHRASE));
            client
        }

        #[cfg(feature = "sqlcipher")]
        /// ### Read a generated invitation and fingerprint
        fn share(&mut self) -> (String, String) {
            self.line("/share");
            self.until("Invitation: ");
            let invitation = self.until("\n").trim().to_owned();
            self.until("My fingerprint: ");
            let fingerprint = self.until("\n").trim().to_owned();
            (invitation, fingerprint)
        }

        #[cfg(feature = "sqlcipher")]
        /// ### Submit a contact name and invitation
        ///
        /// #### Arguments
        ///
        /// * `name` - Local contact name
        /// * `invitation` - Public invitation token
        fn add(&mut self, name: &str, invitation: &str) {
            self.line(&format!("/add {name}"));
            self.until("Paste their invitation");
            self.line(invitation);
        }

        #[cfg(feature = "sqlcipher")]
        /// ### Verify a contact using the expected fingerprint
        ///
        /// #### Arguments
        ///
        /// * `name` - Local contact name
        /// * `invitation` - Public invitation token
        /// * `fingerprint` - Expected fingerprint from a trusted channel
        fn verify(&mut self, name: &str, invitation: &str, fingerprint: &str) {
            self.add(name, invitation);
            self.until(&format!("Their fingerprint: {fingerprint}"));
            self.until("Type their fingerprint from the trusted channel");
            self.line(fingerprint);
            self.until("Contact verified.");
        }
    }

    impl Drop for Terminal {
        fn drop(&mut self) {
            if self.child.try_wait().ok().flatten().is_none() {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    /// ### Use the relay binary and read its OS-assigned port
    fn relay() -> (Terminal, String) {
        let mut relay = Terminal::start(VAYUD, &["--port", "0"]);
        relay.until("Relay listening on 127.0.0.1:");
        let port = relay.until("\n").trim().to_owned();
        (relay, port)
    }

    /// ### Explain why opening the same mailbox twice fails and keep the first session usable
    #[cfg(feature = "sqlcipher")]
    #[test]
    fn duplicate_mailbox_login_is_reported() {
        let directory = tempfile::tempdir().unwrap();
        let (_relay, port) = relay();
        let mut original = Terminal::create(directory.path(), &port);
        let mut duplicate = Terminal::client(directory.path(), &port);
        duplicate.hidden("Profile passphrase: ", PASSPHRASE);
        let result = duplicate.until("This mailbox is already connected. Close the other session and try again");
        assert!(!result.contains(PASSPHRASE));
        assert!(!result.contains("Connected to local relay"));
        duplicate.exit(false);
        original.share();
        original.line("/quit");
        original.exit(true);
    }

    /// ### Run the entire exchange through the normal executable, including a restart
    #[cfg(feature = "sqlcipher")]
    #[test]
    fn two_clients_verify_exchange_and_reopen() {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        use vayu::{profile::Profile, invitation::Invitation};

        let directory = tempfile::tempdir().unwrap();
        let (mut relay, port) = relay();
        let bell_path = directory.path().join("bell");
        let watson_path = directory.path().join("watson");
        let mut bell = Terminal::create(&bell_path, &port);
        let mut watson = Terminal::create(&watson_path, &port);

        bell.line("/chat");
        bell.until("Contact key has not been verified");
        let (bell_invite, bell_fingerprint) = bell.share();
        let (watson_invite, watson_fingerprint) = watson.share();
        watson.verify("Bell", &bell_invite, &bell_fingerprint);
        bell.add("Watson", &watson_invite);
        bell.until("Type their fingerprint from the trusted channel");
        bell.line(&bell_fingerprint);
        bell.until("Fingerprint mismatch.");
        bell.line("/chat");
        bell.until("Contact key has not been verified");
        bell.verify("Watson", &format!("Invitation: {watson_invite}"), &watson_fingerprint);
        // Check /add saved the signed mailbox before /chat can learn it from the package.
        let saved = Profile::open(&bell_path, PASSPHRASE).unwrap();
        let expected = Invitation::parse(&watson_invite).unwrap().mailbox_address();
        assert!(saved.contact_mailbox("Watson").unwrap() == Some(expected));
        drop(saved);

        let mut decoded = URL_SAFE_NO_PAD.decode(watson_invite.strip_prefix("vayu2:").unwrap()).unwrap();
        decoded[8] ^= 1;
        bell.add("Watson", &format!("vayu2:{}", URL_SAFE_NO_PAD.encode(&decoded)));
        bell.until("Invitation identity does not match its signed key package");

        // An offline Welcome must leave Bell free to retry the same package.
        watson.line("/quit");
        watson.exit(true);
        bell.line("/chat");
        bell.until("The recipient is unavailable on the relay");
        let mut watson = Terminal::client(&watson_path, &port);
        watson.hidden("Profile passphrase: ", PASSPHRASE);
        watson.until("Connected to local relay.");
        watson.add("Bell", &bell_invite);
        watson.until("Contact already verified.");
        bell.line("/chat");
        bell.until("Relay accepted the conversation invitation. Recipient confirmation is unavailable.");
        watson.until("Conversation with Bell ready.");

        bell.line("Tea is ready ☕");
        bell.until("Relay accepted for forwarding. Message #1 awaiting receipt.");
        watson.until("Bell: Tea is ready ☕");
        watson.line("On my way.");
        bell.until("Watson: On my way.");

        bell.line("/quit");
        bell.exit(true);
        watson.line("While offline");
        watson.until("Relay queued the message in memory. Message #");
        let mut incorrect = Terminal::client(&bell_path, &port);
        incorrect.hidden("Profile passphrase: ", "deliberately wrong");
        let rejected = incorrect.until("Could not unlock the profile. Check its passphrase and file");
        assert!(!rejected.contains("deliberately wrong"));
        incorrect.exit(false);

        let mut bell = Terminal::client(&bell_path, &port);
        bell.hidden("Profile passphrase: ", PASSPHRASE);
        assert!(!bell.until("Resumed conversation with Watson.").contains(PASSPHRASE));
        watson.line("Still here.");
        bell.until("Watson: While offline");
        bell.until("Watson: Still here.");
        bell.line("/send /hello again");
        watson.until("Bell: /hello again");
        let (_, reopened_fingerprint) = bell.share();
        assert_eq!(bell_fingerprint, reopened_fingerprint);

        relay.child.kill().unwrap();
        bell.until("Relay connection lost.");
        watson.until("Relay connection lost.");
        bell.exit(false);
        watson.exit(false);
    }

    /// ### Reject altered ciphertext without displaying the message or losing the original
    #[cfg(feature = "sqlcipher")]
    #[test]
    fn tampered_message_is_rejected_before_display() -> vayu::Result<()> {
        use vayu::{
            invitation::Invitation,
            profile::{Profile, fingerprint},
            relay::{PayloadKind, RelayConnection, RelayEvent},
        };

        let directory = tempfile::tempdir()?;
        let (_relay, port) = relay();
        let mut watson = Terminal::create(&directory.path().join("watson"), &port);
        // Use the client API on Bell's side so the test can change one byte before submission.
        let mut bell = Profile::create(&directory.path().join("bell"), PASSPHRASE)?;
        let mut connection = RelayConnection::connect(port.parse().unwrap(), &bell)?;
        let token = Invitation::share(&mut bell)?;
        watson.verify("Bell", &token, &fingerprint(&bell.contact_key()?)?);
        let peer = Invitation::parse(&watson.share().0)?;
        bell.verify_contact("Watson", peer.public_key())?;
        let welcome = bell.invite("Watson", peer.key_package())?;
        connection.submit(peer.mailbox_address(), PayloadKind::Welcome, &welcome)?;
        assert_eq!(connection.next_event()?, RelayEvent::Accepted);
        watson.until("Conversation with Bell ready.");
        watson.until("> ");

        let text = "Only show this after authentication";
        let original = bell.encrypt(text)?;
        let mut altered = original.clone();
        *altered.last_mut().unwrap() ^= 1;
        connection.submit(peer.mailbox_address(), PayloadKind::Message, &altered)?;
        assert_eq!(connection.next_event()?, RelayEvent::Accepted);
        let output = watson.until("> ");
        assert!(output.contains("Incoming payload rejected:"));
        assert!(!output.contains(text));
        assert!(!output.contains("Bell: "));

        connection.submit(peer.mailbox_address(), PayloadKind::Message, &original)?;
        assert_eq!(connection.next_event()?, RelayEvent::Accepted);
        watson.until(&format!("Bell: {text}"));
        Ok(())
    }

    /// ### Block an active chat after a key change until a fingerprint is verified again
    #[cfg(feature = "sqlcipher")]
    #[test]
    fn changed_key_blocks_sending_until_verified() {
        let directory = tempfile::tempdir().unwrap();
        let (_relay, port) = relay();
        let bell_path = directory.path().join("bell");
        let mut bell = Terminal::create(&bell_path, &port);
        let mut watson = Terminal::create(&directory.path().join("watson"), &port);
        let mut replacement = Terminal::create(&directory.path().join("replacement"), &port);
        let (bell_invite, bell_fingerprint) = bell.share();
        let (watson_invite, watson_fingerprint) = watson.share();
        let (new_invite, new_fingerprint) = replacement.share();
        watson.verify("Bell", &bell_invite, &bell_fingerprint);
        bell.verify("Watson", &watson_invite, &watson_fingerprint);
        bell.line("/chat");
        bell.until("Relay accepted the conversation invitation.");
        watson.until("Conversation with Bell ready.");
        bell.line("Before the change");
        bell.until("Relay accepted for forwarding.");
        watson.until("Bell: Before the change");

        // Neither cancelling nor mistyping the fingerprint should unblock the old mailbox.
        for (answer, outcome) in [("", "Cancelled."), (watson_fingerprint.as_str(), "Fingerprint mismatch.")] {
            bell.add("Watson", &new_invite);
            bell.until("Warning: Contact key has changed and needs verification");
            bell.until("Type their fingerprint from the trusted channel");
            bell.line(answer);
            bell.until(outcome);
            bell.until("> ");
            bell.line("Should be blocked");
            let response = bell.until("> ");
            assert!(response.contains("Error: Contact key has changed and needs verification"), "{response}");
            assert!(!response.contains("Relay accepted"));
        }

        bell.line("/quit");
        bell.exit(true);
        let mut bell = Terminal::client(&bell_path, &port);
        bell.hidden("Profile passphrase: ", PASSPHRASE);
        let startup = bell.until("> ");
        assert!(startup.contains("Saved conversation with Watson paused."));
        assert!(startup.contains("Contact key has changed and needs verification"));
        assert!(!startup.contains("Resumed conversation"));
        bell.line("Still blocked after restart");
        let blocked = bell.until("> ");
        assert!(blocked.contains("Contact key has changed and needs verification"));
        assert!(!blocked.contains("Relay accepted"));
        // The old key still matches the stored key, so only a saved warning forces this prompt.
        let (fresh_watson, _) = watson.share();
        bell.add("Watson", &fresh_watson);
        bell.until("Warning: Contact key has changed and needs verification");
        bell.until("Type their fingerprint from the trusted channel");
        bell.line("");
        bell.until("Cancelled.");

        let (fresh_bell, _) = bell.share();
        replacement.verify("Bell", &fresh_bell, &bell_fingerprint);
        bell.verify("Watson", &new_invite, &new_fingerprint);
        bell.line("/chat");
        replacement.until("Conversation with Bell ready.");
        bell.line("New conversation");
        replacement.until("Bell: New conversation");
    }

    /// ### Exercise protected profile creation with SQLCipher disabled
    #[cfg(not(feature = "sqlcipher"))]
    #[test]
    fn client_requires_encryption_support() {
        let directory = tempfile::tempdir().unwrap();
        let (_relay, port) = relay();
        let mut client = Terminal::client(directory.path(), &port);
        client.until("Create a new protected profile? [y/N] ");
        client.line("y");
        client.hidden("Choose a passphrase: ", PASSPHRASE);
        client.hidden("Repeat the passphrase: ", PASSPHRASE);
        client.until("SQLCipher is required to use a Vayu profile");
        client.exit(false);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }
}
