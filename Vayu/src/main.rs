//! Runs Vayu's in-memory encrypted exchange.
//!
//! Bell and Watson each own a client. The demonstration passes public setup
//! information and serialised messages between them, then prints the recovered text.

mod client;

use client::{Client, Result};

const BELL_MESSAGE: &str = "Mr. Watson, come here, I want to see you,";
const WATSON_MESSAGE: &str = "Mr. Bell, do you understand what I say?";

/// Exchanges one message in each direction using independently created clients.
///
/// Returns the text received by Watson followed by the text received by Bell.
fn exchange() -> Result<(String, String)> {
    let mut bell = Client::new()?;
    let mut watson = Client::new()?;

    // In this demo the pins stand in for keys verified through a trusted channel.
    let bell_key = bell.contact_key().to_vec();
    let watson_key = watson.contact_key().to_vec();
    let key_package = watson.key_package()?;
    let welcome = bell.invite(&key_package, &watson_key)?;
    watson.join(&welcome, &bell_key)?;

    let encrypted = bell.encrypt(BELL_MESSAGE)?;
    let watson_received = watson.receive(&encrypted)?;
    let encrypted = watson.encrypt(WATSON_MESSAGE)?;
    let bell_received = bell.receive(&encrypted)?;

    Ok((watson_received, bell_received))
}

fn main() -> Result<()> {
    let (watson_received, bell_received) = exchange()?;
    if watson_received != BELL_MESSAGE || bell_received != WATSON_MESSAGE {
        return Err("The recovered messages differ from the original text".into());
    }

    println!("Watson received: {watson_received}");
    println!("Bell received: {bell_received}");
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/exchange.rs"]
mod tests;
