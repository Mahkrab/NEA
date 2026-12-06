//! Binary frames shared by the loopback relay and its clients.
//!
//! A big-endian u32 gives the number of bytes after the length field. The body
//! begins with a version byte, a kind byte and a big-endian u64 routing ID.

use std::io::{ErrorKind, Read, Write};

use crate::{Error, Result};

/// ### Maximum payload size in bytes for either MLS frame type
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
const VERSION: u8 = 1;
const HEADER_BYTES: usize = 10;

/// ### Wire frame kinds
#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum Kind {
    Registered = 1,
    Welcome = 2,
    Message = 3,
    Accepted = 4,
    Disconnected = 5,
    Invalid = 6,
    TooLarge = 7,
}

/// ### Decoded frame
pub(super) struct Frame {
    pub kind: Kind,
    pub route: u64,
    pub bytes: Vec<u8>,
}

/// ### Read a frame, validating its header before allocating the payload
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
        _ => return Err(Error::InvalidRelayFrame),
    };
    let route = u64::from_be_bytes(route);
    validate(kind, route, payload_length)?;
    let mut bytes = vec![0; payload_length];
    read_rest(&mut reader, &mut bytes)?;
    Ok(Frame { kind, route, bytes })
}

/// ### Validate and write a frame
pub(super) fn write(mut writer: impl Write, kind: Kind, route: u64, bytes: &[u8]) -> Result<()> {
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
fn validate(kind: Kind, route: u64, payload_length: usize) -> Result<()> {
    if payload_length > MAX_PAYLOAD_BYTES {
        return Err(Error::RelayFrameTooLarge);
    }
    let valid = match kind {
        Kind::Welcome | Kind::Message => route != 0 && payload_length != 0,
        Kind::Registered => route != 0 && payload_length == 0,
        _ => route == 0 && payload_length == 0,
    };
    if !valid {
        return Err(Error::InvalidRelayFrame);
    }
    Ok(())
}

/// ### Read the rest of a frame, distinguishing truncation from a clean close
fn read_rest(reader: &mut impl Read, bytes: &mut [u8]) -> Result<()> {
    reader.read_exact(bytes).map_err(|error| match error.kind() {
        ErrorKind::UnexpectedEof => Error::InvalidRelayFrame,
        _ => Error::RelayIo(error),
    })
}
