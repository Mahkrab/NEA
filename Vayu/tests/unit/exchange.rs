//! Checks the local two-client exchange.

use super::*;

/// ### Check both clients recover the expected text
#[test]
fn both_clients_recover_the_expected_text() -> Result<()> {
    let (watson_received, bell_received) = exchange()?;
    assert_eq!(watson_received, BELL_MESSAGE);
    assert_eq!(bell_received, WATSON_MESSAGE);
    Ok(())
}
