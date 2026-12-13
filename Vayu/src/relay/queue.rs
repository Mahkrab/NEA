//! Holds unconfirmed messages in acceptance order for the lifetime of one relay.

#[cfg(test)]
#[path = "../../tests/unit/queue.rs"]
mod tests;

use std::{
    sync::Arc,
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::profile::MailboxAddress;
use super::receipt::MessageId;

/// ### Lifetime measured from acceptance on the relay's clock
pub(super) const RETENTION: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// ### Maximum number of waiting messages for one destination
pub const MAILBOX_LIMIT: usize = 64;

/// ### Bound the number of entries even for very small submissions
const MESSAGE_LIMIT: usize = 1024;

/// ### Maximum combined payload size across all mailboxes
const BYTE_LIMIT: usize = 16 * 1024 * 1024;

/// ### One application frame held without inspecting its contents
pub(super) struct Message {
    sender: MailboxAddress,
    mailbox: MailboxAddress,
    id: MessageId,
    accepted_at: Instant,
    bytes: Vec<u8>,
}

impl Message {
    /// ### Check the lifetime again just before writing to a reconnecting client
    ///
    /// An earlier write may have blocked long enough for this message to expire.
    ///
    /// #### Arguments
    ///
    /// * `now` - Relay time when the payload is needed
    pub(super) fn payload_at(&self, now: Instant) -> Option<&[u8]> {
        (now.duration_since(self.accepted_at) < RETENTION).then_some(&self.bytes)
    }
}

/// ### Share one queue across mailboxes so the oldest message always expires first
#[derive(Default)]
pub(super) struct Queue {
    messages: VecDeque<Arc<Message>>,
    payload_bytes: usize,
}

impl Queue {
    /// ### Keep a message only if it fits without displacing another
    ///
    /// The relay samples the clock under the same lock it uses to append messages.
    /// A full queue returns `false` and leaves every unexpired message in place.
    ///
    /// #### Arguments
    ///
    /// * `sender` - Authenticated mailbox that should receive the receipt
    /// * `mailbox` - Destination of the message
    /// * `id` - Digest calculated for the receipt lookup before locking the registry
    /// * `bytes` - Payload already checked against the relay frame limit
    /// * `now` - Relay time at the point of submission
    pub(super) fn try_push(
        &mut self,
        sender: MailboxAddress,
        mailbox: MailboxAddress,
        id: MessageId,
        bytes: &[u8],
        now: Instant,
    ) -> bool {
        self.expire(now);
        // One receipt must identify one copy. A repeat cannot extend its deadline.
        if let Some(previous) = self
            .messages
            .iter()
            .find(|message| message.mailbox == mailbox && message.id == id)
        {
            return previous.sender == sender;
        }
        if self.messages.len() >= MESSAGE_LIMIT || self.payload_bytes + bytes.len() > BYTE_LIMIT {
            return false;
        }

        let waiting = self.messages.iter().filter(|message| message.mailbox == mailbox).count();
        if waiting >= MAILBOX_LIMIT {
            return false;
        }

        self.payload_bytes += bytes.len();
        self.messages
            .push_back(Arc::new(Message { sender, mailbox, id, accepted_at: now, bytes: bytes.to_vec() }));
        true
    }

    /// ### Select one owner's messages in acceptance order without removing them
    ///
    /// Sharing the entries lets the worker release the registry lock before any
    /// socket writes. A disconnect part way through leaves the originals queued.
    ///
    /// #### Arguments
    ///
    /// * `owner` - Mailbox authenticated on the new connection
    /// * `now` - Relay time at registration
    pub(super) fn waiting(&mut self, owner: MailboxAddress, now: Instant) -> Vec<Arc<Message>> {
        self.expire(now);
        self.messages
            .iter()
            .filter(|message| message.mailbox == owner)
            .cloned()
            .collect()
    }

    /// ### Remove only the waiting copy covered by a verified receipt
    ///
    /// Return the original sender. Expired or previously confirmed messages have no entry.
    ///
    /// #### Arguments
    ///
    /// * `owner` - Mailbox authenticated on the connection that sent the receipt
    /// * `id` - Identifier covered by the owner's signature
    /// * `now` - Relay time when applying the receipt
    pub(super) fn acknowledge(&mut self, owner: MailboxAddress, id: MessageId, now: Instant) -> Option<MailboxAddress> {
        self.expire(now);
        let index = self
            .messages
            .iter()
            .position(|message| message.mailbox == owner && message.id == id)?;
        let message = self.messages.remove(index)?;
        self.payload_bytes -= message.bytes.len();
        Some(message.sender)
    }

    /// ### Release expired payloads and their share of the byte allowance
    ///
    /// #### Arguments
    ///
    /// * `now` - Relay time to check against the original acceptance times
    pub(super) fn expire(&mut self, now: Instant) {
        while let Some(oldest) = self.messages.front()
            && oldest.payload_at(now).is_none()
        {
            self.payload_bytes -= oldest.bytes.len();
            self.messages.pop_front();
        }
    }
}
