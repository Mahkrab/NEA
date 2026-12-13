//! Binary frames shared by the loopback relay and its sketchy clients.

use std::io::{ErrorKind, Read, Write};

use crate::{Error, Result};

/// ### Maximum payload size in bytes for either MLS frame type
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
/// ### Supported wire protocol version
const VERSION: u8 = 2;
/// ### Length of the version, kind and route fields in bytes
const HEADER_BYTES: usize = 10;

/// ### Wire frame kinds
#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum Kind {
    /// Route assigned to a newly connected client.
    Registered = 1,
    /// MLS Welcome payload.
    Welcome = 2,
    /// Encrypted application message payload.
    Message = 3,
    /// Forwarding to the recipient socket succeeded.
    Accepted = 4,
    /// The destination route is unavailable.
    Disconnected = 5,
    /// The received frame is invalid.
    Invalid = 6,
    /// The frame exceeds the payload limit.
    TooLarge = 7,
    /// Fresh random bytes for this connection only.
    Challenge = 8,
    /// Mailbox address followed by its signature over the login challenge.
    Proof = 9,
    /// Failed login. The relay closes the socket after this response.
    Rejected = 10,
    /// The owner already has an active connection.
    InUse = 11,
}

/// ### Decoded frame
pub(super) struct Frame {
    /// Frame purpose, including transport control messages.
    pub kind: Kind,
    /// Destination or assigned route, or zero for control responses.
    pub route: u64,
    /// Encoded MLS payload or login data, empty for status responses.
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
    if length > (HEADER_BYTES + MAX_PAYLOAD_BYTES) as u32 {
        return Err(Error::RelayFrameTooLarge);
    }
    let payload_length = (length as usize).checked_sub(HEADER_BYTES).ok_or(Error::InvalidRelayFrame)?;

    let mut header = [0; HEADER_BYTES];
    read_rest(&mut reader, &mut header)?;
    let [version, kind, route @ ..] = header;
    if version != VERSION {
        return Err(Error::InvalidRelayFrame);
    }
    let kind = match kind {
        1 => Kind::Registered,
        2 => Kind::Welcome,
        3 => Kind::Message,
        4 => Kind::Accepted,
        5 => Kind::Disconnected,
        6 => Kind::Invalid,
        7 => Kind::TooLarge,
        8 => Kind::Challenge,
        9 => Kind::Proof,
        10 => Kind::Rejected,
        11 => Kind::InUse,
        _ => return Err(Error::InvalidRelayFrame),
    };
    let route = u64::from_be_bytes(route);
    validate(kind, route, payload_length)?;
    let mut bytes = vec![0; payload_length];
    read_rest(&mut reader, &mut bytes)?;
    Ok(Frame { kind, route, bytes })
}

/// ### Validate and write a frame
///
/// #### Arguments
///
/// * `writer` - Destination for the encoded frame
/// * `kind` - Wire frame kind
/// * `route` - Destination or assigned route, or zero for a control response
/// * `bytes` - Payload to include in the frame
///
/// #### Errors
///
/// * [`Error::RelayFrameTooLarge`] if the payload exceeds the limit
/// * [`Error::InvalidRelayFrame`] if fields are invalid for the kind
/// * [`Error::RelayIo`] if writing fails, potentially after a partial frame
pub(super) fn write(
    mut writer: impl Write, 
    kind: Kind, route: u64, 
    bytes: &[u8]
) -> Result<()> {
    validate(kind, route, bytes.len())?;
    let length = (HEADER_BYTES + bytes.len()) as u32;
    let mut prefix = [0; 4 + HEADER_BYTES];
    prefix[..4].copy_from_slice(&length.to_be_bytes());
    prefix[4] = VERSION;
    prefix[5] = kind as u8;
    prefix[6..].copy_from_slice(&route.to_be_bytes());
    writer.write_all(&prefix).map_err(Error::RelayIo)?;
    writer.write_all(bytes).map_err(Error::RelayIo)
}

/// ### Check the fields permitted for each kind
///
/// #### Arguments
///
/// * `kind` - Wire frame kind 
/// * `route` - Route encoded in the frame
/// * `payload_length` - Payload length in bytes
///
/// #### Errors
///
/// * [`Error::RelayFrameTooLarge`] if the payload exceeds the limit
/// * [`Error::InvalidRelayFrame`] if the route or payload is invalid for the kind
fn validate(kind: Kind, route: u64, payload_length: usize) -> Result<()> {
    if payload_length > MAX_PAYLOAD_BYTES {
        return Err(Error::RelayFrameTooLarge);
    }
    let valid = match kind {
        Kind::Welcome | Kind::Message => route != 0 && payload_length != 0,
        Kind::Registered => route != 0 && payload_length == 0,
        Kind::Challenge => route == 0 && payload_length == 32,
        Kind::Proof => route == 0 && payload_length == 32 + 64,
        _ => route == 0 && payload_length == 0,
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
