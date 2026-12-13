//! Binary frames shared by the loopback relay and its sketchy clients.

use std::io::{ErrorKind, Read, Write};

use crate::{Error, Result, profile::MailboxAddress};
use super::{PayloadKind, receipt::RECEIPT_BYTES, confirmations::CONFIRMATION_BYTES};

/// ### Maximum payload size in bytes for either MLS frame type
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
/// ### Supported wire protocol version
const VERSION: u8 = 6;
/// ### Version and kind shared by every frame
const HEADER_BYTES: usize = 2;
/// ### Destination key carried only by MLS frames
const ADDRESS_BYTES: usize = 32;

/// ### Wire frame kinds
#[derive(Clone, Copy)]
pub(super) enum Kind {
    /// The relay has authenticated this connection.
    Registered,
    /// Only MLS payloads carry a destination mailbox.
    Payload(PayloadKind, MailboxAddress),
    /// Forwarding succeeded or the relay already holds a signed receipt.
    Accepted,
    /// The destination mailbox is unavailable.
    Disconnected,
    /// The received frame is invalid.
    Invalid,
    /// The frame exceeds the payload limit.
    TooLarge,
    /// Fresh random bytes for this connection only.
    Challenge,
    /// Mailbox address followed by its signature over the login challenge.
    Proof,
    /// Failed login. The relay closes the socket after this response.
    Rejected,
    /// The owner already has an active connection.
    InUse,
    /// The relay stored the application message for an offline mailbox.
    Queued,
    /// The relay refused the message because a queue limit was reached.
    QueueFull,
    /// Recipient's message identifier and signature. No destination is supplied.
    Receipt,
    /// Original signed receipt and verification context returned to its sender.
    Confirmed,
}

/// ### Decoded frame
pub(super) struct Frame {
    /// Frame purpose, including transport control messages.
    pub kind: Kind,
    /// Encoded MLS payload, login data or receipt, empty for status responses.
    pub bytes: Vec<u8>,
}

/// ### Read a frame, validating its header before allocating the payload
///
/// #### Arguments
///
/// * `reader` - Source of the encoded frame
///
/// #### Errors
///
/// * [`Error::RelayFrameTooLarge`] if the length exceeds the limit
/// * [`Error::InvalidRelayFrame`] if the frame is malformed or truncated
/// * [`Error::RelayIo`] if reading fails, including a close before the frame starts
pub(super) fn read(mut reader: impl Read) -> Result<Frame> {
    let mut length = [0; 4];
    reader.read_exact(&mut length[..1]).map_err(Error::RelayIo)?;
    read_rest(&mut reader, &mut length[1..])?;
    let length = u32::from_be_bytes(length);
    if length > (HEADER_BYTES + ADDRESS_BYTES + MAX_PAYLOAD_BYTES) as u32 {
        return Err(Error::RelayFrameTooLarge);
    }
    let mut payload_length = (length as usize).checked_sub(HEADER_BYTES).ok_or(Error::InvalidRelayFrame)?;

    let mut header = [0; HEADER_BYTES];
    read_rest(&mut reader, &mut header)?;
    let [version, kind] = header;
    if version != VERSION {
        return Err(Error::InvalidRelayFrame);
    }
    let kind = match kind {
        1 => Kind::Registered,
        2 | 3 => {
            payload_length = payload_length.checked_sub(ADDRESS_BYTES).ok_or(Error::InvalidRelayFrame)?;
            let mut address = [0; ADDRESS_BYTES];
            read_rest(&mut reader, &mut address)?;
            let mailbox = MailboxAddress::parse(&address).map_err(|_| Error::InvalidRelayFrame)?;
            let payload = if kind == 2 { PayloadKind::Welcome } else { PayloadKind::Message };
            Kind::Payload(payload, mailbox)
        }
        4 => Kind::Accepted,
        5 => Kind::Disconnected,
        6 => Kind::Invalid,
        7 => Kind::TooLarge,
        8 => Kind::Challenge,
        9 => Kind::Proof,
        10 => Kind::Rejected,
        11 => Kind::InUse,
        12 => Kind::Queued,
        13 => Kind::QueueFull,
        14 => Kind::Receipt,
        15 => Kind::Confirmed,
        _ => return Err(Error::InvalidRelayFrame),
    };
    validate(kind, payload_length)?;
    let mut bytes = vec![0; payload_length];
    read_rest(&mut reader, &mut bytes)?;
    Ok(Frame { kind, bytes })
}

/// ### Validate and write a frame
///
/// #### Arguments
///
/// * `writer` - Destination for the encoded frame
/// * `kind` - Wire frame kind
/// * `bytes` - Payload to include in the frame
///
/// #### Errors
///
/// * [`Error::RelayFrameTooLarge`] if the payload exceeds the limit
/// * [`Error::InvalidRelayFrame`] if fields are invalid for the kind
/// * [`Error::RelayIo`] if writing fails, potentially after a partial frame
pub(super) fn write(mut writer: impl Write, kind: Kind, bytes: &[u8]) -> Result<()> {
    validate(kind, bytes.len())?;
    let mut prefix = [0; 4 + HEADER_BYTES + ADDRESS_BYTES];
    prefix[4] = VERSION;
    prefix[5] = match kind {
        Kind::Registered => 1,
        Kind::Payload(PayloadKind::Welcome, _) => 2,
        Kind::Payload(PayloadKind::Message, _) => 3,
        Kind::Accepted => 4,
        Kind::Disconnected => 5,
        Kind::Invalid => 6,
        Kind::TooLarge => 7,
        Kind::Challenge => 8,
        Kind::Proof => 9,
        Kind::Rejected => 10,
        Kind::InUse => 11,
        Kind::Queued => 12,
        Kind::QueueFull => 13,
        Kind::Receipt => 14,
        Kind::Confirmed => 15,
    };
    let header = if let Kind::Payload(_, mailbox) = kind {
        prefix[6..].copy_from_slice(mailbox.as_bytes());
        HEADER_BYTES + ADDRESS_BYTES
    } else {
        HEADER_BYTES
    };
    let length = (header + bytes.len()) as u32;
    prefix[..4].copy_from_slice(&length.to_be_bytes());
    writer.write_all(&prefix[..4 + header]).map_err(Error::RelayIo)?;
    writer.write_all(bytes).map_err(Error::RelayIo)
}

/// ### Check the fields permitted for each kind
///
/// #### Arguments
///
/// * `kind` - Wire frame kind
/// * `payload_length` - Payload length in bytes
///
/// #### Errors
///
/// * [`Error::RelayFrameTooLarge`] if the payload exceeds the limit
/// * [`Error::InvalidRelayFrame`] if the payload is invalid for the kind
fn validate(kind: Kind, payload_length: usize) -> Result<()> {
    if payload_length > MAX_PAYLOAD_BYTES {
        return Err(Error::RelayFrameTooLarge);
    }
    let valid = match kind {
        Kind::Payload(..) => payload_length != 0,
        Kind::Challenge => payload_length == 32,
        Kind::Proof => payload_length == 32 + 64,
        Kind::Receipt => payload_length == RECEIPT_BYTES,
        Kind::Confirmed => payload_length == CONFIRMATION_BYTES,
        _ => payload_length == 0,
    };
    if !valid {
        return Err(Error::InvalidRelayFrame);
    }
    Ok(())
}

/// ### Read the rest of a frame, distinguishing truncation from a clean close
///
/// #### Arguments
///
/// * `reader` - Source of the remaining frame bytes
/// * `bytes` - Buffer to fill
///
/// #### Errors
///
/// * [`Error::InvalidRelayFrame`] if the frame ends early
/// * [`Error::RelayIo`] if another read error occurs
fn read_rest(reader: &mut impl Read, bytes: &mut [u8]) -> Result<()> {
    reader.read_exact(bytes).map_err(|error| match error.kind() {
        ErrorKind::UnexpectedEof => Error::InvalidRelayFrame,
        _ => Error::RelayIo(error),
    })
}
