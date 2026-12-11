//! Runs Vayu's encrypted exchange using two temporary protected profiles.
//!
//! Bell and Watson exchange public keys and a key package directly. Their MLS
//! Welcome and application messages travel over TCP through a loopback relay.

#[cfg(all(test, feature = "sqlcipher"))]
#[path = "../tests/unit/exchange.rs"]
mod tests;

use std::process::ExitCode;

use vayu::{
    Error, Result,
    profile::Profile,
    relay::{LocalRelay, PayloadKind, RelayConnection, RelayEvent},
};

/// ### Message sent by Bell in the demonstration
const BELL_MESSAGE: &str = "Mr. Watson, come here, I want to see you,";
/// ### Message sent by Watson in the demonstration
const WATSON_MESSAGE: &str = "Mr. Bell, do you understand what I say?";

/// ### Exchange a message in each direction
///
/// Returns the text received by Watson followed by the text received by Bell.
///
/// #### Errors
///
/// * [`vayu::Error::Io`] if the temporary directory cannot be created
/// * Any error from the relay, profile, conversation or message operations
fn exchange() -> Result<(String, String)> {
    let directory = tempfile::tempdir()?;
    let mut bell = Profile::create(&directory.path().join("bell"), "Bell demo passphrase")?;
    let mut watson = Profile::create(&directory.path().join("watson"), "Watson demo passphrase")?;
    let relay = LocalRelay::start()?;
    let mut bell_connection = RelayConnection::connect(relay.port())?;
    let mut watson_connection = RelayConnection::connect(relay.port())?;

    // In this demo the pins stand in for keys verified through a trusted channel.
    bell.verify_contact("Watson", &watson.contact_key()?)?;
    watson.verify_contact("Bell", &bell.contact_key()?)?;
    let key_package = watson.key_package()?;
    let welcome = bell.invite("Watson", &key_package)?;
    let welcome = forward(&mut bell_connection, &mut watson_connection, PayloadKind::Welcome, &welcome)?;
    watson.join("Bell", &welcome)?;

    let encrypted = bell.encrypt(BELL_MESSAGE)?;
    let delivered = forward(&mut bell_connection, &mut watson_connection, PayloadKind::Message, &encrypted)?;
    let watson_received = watson.receive(&delivered)?;
    let encrypted = watson.encrypt(WATSON_MESSAGE)?;
    let delivered = forward(&mut watson_connection, &mut bell_connection, PayloadKind::Message, &encrypted)?;
    let bell_received = bell.receive(&delivered)?;

    Ok((watson_received, bell_received))
}

/// ### Forward one payload in the turn-by-turn demo
///
/// #### Arguments
///
/// * `sender` - Connection submitting the payload
/// * `recipient` - Connection receiving the payload
/// * `kind` - Type of MLS payload
/// * `bytes` - Encoded payload to forward
///
/// #### Errors
///
/// * Relay submission and receive errors, including an unavailable recipient
/// * [`Error::InvalidRelayFrame`] if the reply or delivery differs from what the demo expects
fn forward(
    sender: &mut RelayConnection,
    recipient: &mut RelayConnection,
    kind: PayloadKind,
    bytes: &[u8],
) -> Result<Vec<u8>> {
    sender.submit(recipient.route(), kind, bytes)?;
    if sender.next_event()? != RelayEvent::Accepted {
        return Err(Error::InvalidRelayFrame);
    }
    match recipient.next_event()? {
        RelayEvent::Delivery { kind: received_kind, bytes } if received_kind == kind => Ok(bytes),
        _ => Err(Error::InvalidRelayFrame),
    }
}

/// ### Run and display the local exchange
///
/// Returns a failed exit status if the exchange fails or the recovered text differs.
fn main() -> ExitCode {
    let (watson_received, bell_received) = match exchange() {
        Ok(messages) => messages,
        Err(error) => {
            eprintln!("Error: {error}");
            return ExitCode::FAILURE;
        }
    };
    if watson_received != BELL_MESSAGE || bell_received != WATSON_MESSAGE {
        eprintln!("Error: The recovered messages differ from the original text");
        return ExitCode::FAILURE;
    }

    println!("Watson received: {watson_received}");
    println!("Bell received: {bell_received}");
    ExitCode::SUCCESS
}
