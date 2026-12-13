//! Return signed receipts to the original sender, including after a reconnect.

use std::{fmt, collections::VecDeque, time::Instant};

use crate::{Error, Result, profile::MailboxAddress};
use super::{login::Session, queue::RETENTION, receipt::MessageId};

/// ### Recipient mailbox and login challenge followed by the original signed receipt
pub(super) const CONFIRMATION_BYTES: usize = 64 + super::receipt::RECEIPT_BYTES;

/// ### Maximum number of recent proofs retained across all senders
const HISTORY_LIMIT: usize = 1024;

/// ### Recipient signature checked against the mailbox included in the proof
///
/// The sender must also match this mailbox and identifier against its own
/// pending message with [`crate::profile::Profile::confirm_delivery`].
#[derive(PartialEq, Eq)]
pub struct Confirmation {
    pub(crate) recipient: MailboxAddress,
    pub(crate) id: MessageId,
}

impl Confirmation {
    /// ### Reconstruct the recipient's signing context and check it independently
    ///
    /// #### Arguments
    ///
    /// * `bytes` - Recipient address, challenge, identifier and signature
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidRelayFrame`] if the proof is incomplete or invalid
    pub(super) fn verify(bytes: &[u8]) -> Result<Self> {
        let (address, rest) = bytes.split_first_chunk::<32>().ok_or(Error::InvalidRelayFrame)?;
        let (challenge, receipt) = rest.split_first_chunk::<32>().ok_or(Error::InvalidRelayFrame)?;
        let mailbox = MailboxAddress::parse(address).map_err(|_| Error::InvalidRelayFrame)?;
        let session = Session { mailbox, challenge: *challenge };
        let id = session.verify_receipt(receipt).ok_or(Error::InvalidRelayFrame)?;
        Ok(Self { recipient: mailbox, id })
    }
}

/// ### Keep identifiers and contact addresses out of diagnostics
impl fmt::Debug for Confirmation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Confirmation").finish_non_exhaustive()
    }
}

/// ### A verified receipt that can answer a repeat of the original submission
struct Entry {
    sender: MailboxAddress,
    recipient: MailboxAddress,
    id: MessageId,
    recorded: Instant,
    proof: Vec<u8>,
}

/// ### Short history of proofs without message contents
#[derive(Default)]
pub(super) struct History(VecDeque<Entry>);

impl History {
    /// ### Keep a proof before attempting to notify the sender
    ///
    /// #### Arguments
    ///
    /// * `sender` - Authenticated mailbox that submitted the original ciphertext
    /// * `session` - Recipient connection on which the signature was checked
    /// * `id` - Verified message identifier
    /// * `receipt` - Identifier and original signature
    /// * `now` - Time the relay accepted the receipt
    pub(super) fn record(
        &mut self,
        sender: MailboxAddress,
        session: &Session,
        id: MessageId,
        receipt: &[u8],
        now: Instant,
    ) -> Vec<u8> {
        let proof = [session.mailbox.as_bytes().as_slice(), &session.challenge, receipt].concat();
        self.expire(now);
        if self.0.len() == HISTORY_LIMIT {
            self.0.pop_front();
        }
        self.0
            .push_back(Entry { sender, recipient: session.mailbox, id, recorded: now, proof: proof.clone() });
        proof
    }

    /// ### Return the proof only to the original sender for this destination
    ///
    /// #### Arguments
    ///
    /// * `sender` - Authenticated submitting mailbox
    /// * `recipient` - Requested destination
    /// * `id` - Hash of the resubmitted bytes
    /// * `now` - Relay time at submission
    pub(super) fn find(
        &mut self,
        sender: MailboxAddress,
        recipient: MailboxAddress,
        id: MessageId,
        now: Instant,
    ) -> Option<Vec<u8>> {
        self.expire(now);
        self.0
            .iter()
            .find(|entry| entry.sender == sender && entry.recipient == recipient && entry.id == id)
            .map(|entry| entry.proof.clone())
    }

    /// ### Discard old proofs even while no users are connected
    ///
    /// #### Arguments
    ///
    /// * `now` - Current relay time
    pub(super) fn expire(&mut self, now: Instant) {
        while self
            .0
            .front()
            .is_some_and(|entry| now.duration_since(entry.recorded) >= RETENTION)
        {
            self.0.pop_front();
        }
    }
}
