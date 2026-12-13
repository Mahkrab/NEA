//! Holds offline messages in acceptance order for the lifetime of one relay.

#[cfg(test)]
#[path = "../../tests/unit/queue.rs"]
mod tests;

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::profile::MailboxAddress;

/// ### Lifetime measured from acceptance on the relay's clock
const RETENTION: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// ### Maximum number of waiting messages for one destination
const MAILBOX_LIMIT: usize = 64;

/// ### Bound the number of entries even for very small submissions
const MESSAGE_LIMIT: usize = 1024;

/// ### Maximum combined payload size across all mailboxes
const BYTE_LIMIT: usize = 16 * 1024 * 1024;

/// ### One application frame held without inspecting its contents
struct Message {
    mailbox: MailboxAddress,
    accepted_at: Instant,
    bytes: Vec<u8>,
}

/// ### Share one queue across mailboxes so the oldest message always expires first
#[derive(Default)]
pub(super) struct Queue {
    messages: VecDeque<Message>,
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
    /// * `mailbox` - Destination of the offline message
    /// * `bytes` - Payload already checked against the relay frame limit
    /// * `now` - Relay time at the point of submission
    pub(super) fn try_push(&mut self, mailbox: MailboxAddress, bytes: Vec<u8>, now: Instant) -> bool {
        self.expire(now);
        if self.messages.len() >= MESSAGE_LIMIT || self.payload_bytes + bytes.len() > BYTE_LIMIT {
            return false;
        }

        let waiting = self.messages.iter().filter(|message| message.mailbox == mailbox).count();
        if waiting >= MAILBOX_LIMIT {
            return false;
        }

        self.payload_bytes += bytes.len();
        self.messages.push_back(Message { mailbox, accepted_at: now, bytes });
        true
    }

    /// ### Release expired payloads and their share of the byte allowance
    ///
    /// #### Arguments
    ///
    /// * `now` - Relay time to check against the original acceptance times
    pub(super) fn expire(&mut self, now: Instant) {
        while let Some(oldest) = self.messages.front()
            && now.duration_since(oldest.accepted_at) >= RETENTION
        {
            self.payload_bytes -= oldest.bytes.len();
            self.messages.pop_front();
        }
    }
}
