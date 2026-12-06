//! Runs Vayu's encrypted exchange using two temporary protected profiles.
//!
//! Bell and Watson each own a client. The demonstration passes public setup
//! information and serialised messages between them, then prints the recovered text.

#[cfg(all(test, feature = "sqlcipher"))]
#[path = "../tests/unit/exchange.rs"]
mod tests;

use std::process::ExitCode;

use vayu::{Result, profile::Profile};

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
/// * Any error from the profile, conversation or message operations
fn exchange() -> Result<(String, String)> {
    let directory = tempfile::tempdir()?;
    let mut bell = Profile::create(&directory.path().join("bell"), "Bell demo passphrase")?;
    let mut watson = Profile::create(&directory.path().join("watson"), "Watson demo passphrase")?;
    
    // In this demo the pins stand in for keys verified through a trusted channel.
    bell.verify_contact("Watson", &watson.contact_key()?)?;
    watson.verify_contact("Bell", &bell.contact_key()?)?;
    let key_package = watson.key_package()?;
    let welcome = bell.invite("Watson", &key_package)?;
    watson.join("Bell", &welcome)?;

    let encrypted = bell.encrypt(BELL_MESSAGE)?;
    let watson_received = watson.receive(&encrypted)?;
    let encrypted = watson.encrypt(WATSON_MESSAGE)?;
    let bell_received = bell.receive(&encrypted)?;

    Ok((watson_received, bell_received))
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
