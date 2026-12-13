//! Reads relay events while the client waits for input or a forwarding response.

use std::{
    io,
    sync::mpsc::{
        self, Receiver, SyncSender
    },
    thread,
    time::Duration,
};

use vayu::{
    Error, Result,
    profile::MailboxAddress,
    relay::{Receipt, PayloadKind, RelayConnection, RelayEvent, RelaySender, Confirmation},
};

/// ### Maximum wait for a relay submission response
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(6);

/// ### Events handled by the terminal and profile owner
pub(super) enum Event {
    Input(io::Result<Option<String>>),
    Delivery(PayloadKind, Vec<u8>),
    Confirmed(Confirmation),
    RelayLost(Error),
}

/// ### What the relay did with the submitted payload
pub(super) enum Submission {
    Forwarded,
    Queued,
}

/// ### Match the current submission to its reply while deliveries arrive independently
pub(super) struct Link {
    sender: RelaySender,
    responses: Receiver<Result<Submission>>,
    failed: bool,
}

impl Link {
    /// ### Separate forwarding responses from unsolicited deliveries
    ///
    /// #### Arguments
    ///
    /// * `connection` - Registered relay connection to split
    /// * `events` - Channel for deliveries and connection failures
    ///
    /// #### Errors
    ///
    /// * `Error::RelayIo` if the connection cannot be split or the reader thread cannot start
    pub(super) fn start(connection: RelayConnection, events: SyncSender<Event>) -> Result<Self> {
        let (sender, mut reader) = connection.into_live()?;
        let (replies, responses) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("vayu-receive".into())
            .spawn(move || {
                loop {
                    let sent = match reader.next_event() {
                        Ok(RelayEvent::Delivery { kind, bytes }) => events.send(Event::Delivery(kind, bytes)).is_ok(),
                        Ok(RelayEvent::Confirmed(proof)) => events.send(Event::Confirmed(proof)).is_ok(),
                        Ok(RelayEvent::Accepted) => replies.try_send(Ok(Submission::Forwarded)).is_ok(), // its okay...
                        Ok(RelayEvent::Queued) => replies.try_send(Ok(Submission::Queued)).is_ok(),
                        Err(error @ (Error::RelayRecipientDisconnected | Error::RelayQueueFull)) => {
                            replies.try_send(Err(error)).is_ok()
                        }
                        Err(error) => {
                            drop(replies);
                            let _ = events.send(Event::RelayLost(error));
                            return;
                        }
                    };
                    if !sent {
                        break;
                    }
                }
            })
            .map_err(Error::RelayIo)?;
        Ok(Self { sender, responses, failed: false })
    }

    /// ### Submit once and wait for the relay's response
    ///
    /// A transport failure leaves acceptance unknown and ends this session.
    ///
    /// #### Arguments
    ///
    /// * `mailbox` - Verified address of the recipient
    /// * `kind` - Type of encoded MLS payload
    /// * `bytes` - Payload to submit
    ///
    /// #### Errors
    ///
    /// * `Error::RelayRecipientDisconnected` if the destination is unavailable
    /// * `Error::RelayQueueFull` if the relay refused to store this message
    /// * Frame validation errors or `Error::RelayIo` if the submission or response fails
    pub(super) fn forward(&mut self, mailbox: MailboxAddress, kind: PayloadKind, bytes: &[u8]) -> Result<Submission> {
        if let Err(error) = self.sender.submit(mailbox, kind, bytes) {
            self.failed = matches!(error, Error::RelayIo(_));
            return Err(error);
        }

        match self.responses.recv_timeout(RESPONSE_TIMEOUT) {
            Ok(response) => response,
            Err(error) => {
                self.failed = true;
                let kind = match error {
                    mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
                    mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
                };
                Err(Error::RelayIo(kind.into()))
            }
        }
    }

    /// ### Confirm a processed message without waiting for a submission response
    ///
    /// #### Arguments
    ///
    /// * `receipt` - Confirmation created after updating the receiving profile
    ///
    /// #### Errors
    ///
    /// * Signing or socket errors leave the receipt unconfirmed
    pub(super) fn acknowledge(&mut self, receipt: Receipt<'_>) -> Result<()> {
        self.sender.acknowledge(receipt)
    }

    /// ### Report a failed submission or uncertain relay response
    pub(super) fn failed(&self) -> bool {
        self.failed
    }
}
