//! Exercise O12 on Linux with two disposable profiles and a private Tor process.
//! Only trace socket creation and connection attempts, never message contents.

use std::{
    fs, io, thread,
    path::Path,
    net::TcpListener,
    time::{Duration, Instant},
    process::{Child, Command, Stdio},
};

use super::{VAYU, Terminal, PASSPHRASE, CommandBuilder, resume::saved_chat};

/// ### Stop only the Tor process started by this test, including on failure
struct Tor(Child);

impl Drop for Tor {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// ### Wait for a private Tor client to build its circuits
///
/// #### Arguments
///
/// * `root` - Private test directory for state and bootstrap progress
/// * `port` - Unused loopback port reserved for this run
fn start_tor(root: &Path, port: &str) -> Tor {
    let config = root.join("torrc");
    let log = root.join("progress");
    fs::write(&config, "").unwrap();
    let mut tor = Tor(Command::new("tor")
        .arg("-f")
        .arg(config)
        .arg("--DataDirectory")
        .arg(root.join("tor"))
        .args(["--SocksPort", &format!("127.0.0.1:{port}"), "--Log", "notice stdout"])
        .stdin(Stdio::null())
        .stdout(fs::File::create(&log).unwrap())
        .spawn()
        .expect("install Tor for the live outage test"));
    let deadline = Instant::now() + Duration::from_secs(120);
    while !fs::read_to_string(&log).unwrap().contains("Bootstrapped 100%") {
        assert!(tor.0.try_wait().unwrap().is_none(), "test Tor exited");
        assert!(Instant::now() < deadline, "test Tor did not bootstrap");
        thread::sleep(Duration::from_millis(200));
    }
    tor
}

/// ### Trace the real CLI and unlock an existing mailbox
///
/// #### Arguments
///
/// * `profile` - Temporary profile prepared before starting Tor
/// * `port` - Private SOCKS listener, even when Tor is stopped
/// * `setup` - Trusted address on first login only
fn client(profile: &Path, port: &str, setup: Option<&str>) -> Terminal {
    let mut command = CommandBuilder::new("strace");
    command.args(["-f", "-qq", "-e", "trace=socket,connect", "-o"]);
    command.arg(profile.join("sockets"));
    command.args([VAYU, "--plain", "--profile", profile.to_str().unwrap(), "--socks-port", port]);
    if setup.is_some() {
        command.arg("--tor");
    }
    let mut client = Terminal::spawn(command);
    client.hidden("Profile passphrase: ", PASSPHRASE);
    if let Some(address) = setup {
        client.hidden("address from a trusted channel: ", address);
    }
    client
}

/// ### Require exactly one TCP socket and one attempt to the selected local proxy
///
/// #### Arguments
///
/// * `profile` - Directory containing the completed client trace
/// * `port` - Only permitted destination port
fn check_trace(profile: &Path, port: &str) {
    let trace = fs::read_to_string(profile.join("sockets")).unwrap();
    let sockets: Vec<_> = trace.lines().filter(|line| line.contains("socket(")).collect();
    let attempts: Vec<_> = trace.lines().filter(|line| line.contains("connect(")).collect();
    assert_eq!(sockets.len(), 1, "unexpected extra socket");
    assert!(sockets[0].contains("socket(AF_INET, SOCK_STREAM"));
    assert_eq!(attempts.len(), 1, "unexpected connection attempt");
    assert!(attempts[0].contains(&format!("htons({port})")));
    assert!(attempts[0].contains("\"127.0.0.1\""));
}

/// ### Stop Tor before setup and during a send, then recover the pending message
#[test]
#[ignore = "requires tor, strace and a trusted relay hostname on stdin"]
fn live_tor_outage() {
    let mut host = String::new();
    io::stdin().read_line(&mut host).unwrap();
    let address = host.trim_end();
    assert!(address.parse::<vayu::relay::OnionAddress>().is_ok());
    let root = tempfile::tempdir().unwrap();
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    drop(saved_chat(&bell_path, &watson_path).unwrap());
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
        .to_string();

    let mut offline = client(&bell_path, &port, Some(address));
    offline.until("Cannot reach the local Tor proxy");
    offline.exit(false);
    check_trace(&bell_path, &port);

    let tor = start_tor(root.path(), &port);
    let mut bell = client(&bell_path, &port, Some(address));
    bell.until_with_timeout("Resumed conversation with Watson.", Duration::from_secs(110));
    let mut watson = client(&watson_path, &port, Some(address));
    watson.until_with_timeout("Resumed conversation with Bell.", Duration::from_secs(110));

    // Freeze forwarding before the write so no acceptance can race the outage.
    assert!(
        Command::new("kill")
            .args(["-STOP", &tor.0.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    bell.line("Waiting for Tor");
    bell.until("Relay acceptance is unconfirmed.");
    bell.until("Relay connection lost.");
    bell.exit(false);
    drop(tor);
    watson.until("Relay connection lost.");
    watson.exit(false);
    check_trace(&bell_path, &port);
    check_trace(&watson_path, &port);

    let mut retry = client(&bell_path, &port, None);
    retry.until("Cannot reach the local Tor proxy");
    retry.exit(false);
    check_trace(&bell_path, &port);

    let _restored = start_tor(root.path(), &port);
    let mut watson = client(&watson_path, &port, None);
    watson.until_with_timeout("Resumed conversation with Bell.", Duration::from_secs(110));
    let mut bell = client(&bell_path, &port, None);
    bell.until_with_timeout("Retried message #1. Awaiting receipt.", Duration::from_secs(110));
    watson.until("Bell: Waiting for Tor");
    bell.until("Message #1: recipient confirmed receipt.");
    bell.line("/retry");
    bell.until("No messages awaiting confirmation.");
    for (mut client, path) in [(bell, bell_path), (watson, watson_path)] {
        client.line("/quit");
        client.exit(true);
        check_trace(&path, &port);
    }
}
