//! Check a v3 onion address and ask Tor to open it without using local DNS.

use std::{
    str::FromStr,
    io::{Read, Write},
    time::{Duration, Instant},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
};

use sha3::{Digest, Sha3_256};
use data_encoding::BASE32_NOPAD;
use ed25519_dalek::VerifyingKey;

use crate::{Error, Result};
use super::{IO_TIMEOUT, DEFAULT_PORT, DeadlineReader};

/// ### Maximum wait for Tor to open a circuit and return a SOCKS5 reply
const CIRCUIT_TIMEOUT: Duration = Duration::from_secs(90);

/// ### A complete v3 onion hostname with no scheme, port or path
///
/// The checksum catches copying errors. Only a trusted source can tell the
/// user which service belongs to their relay. Keep the address out of logs.
#[derive(Clone, PartialEq, Eq)]
pub struct OnionAddress(String);

impl FromStr for OnionAddress {
    type Err = Error;

    /// ### Check the service key, version and checksum before contacting Tor
    ///
    /// #### Arguments
    ///
    /// * `hostname` - The 56 base32 characters followed by `.onion`
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidOnionAddress`] for a malformed or unsupported address
    fn from_str(hostname: &str) -> Result<Self> {
        let label = hostname
            .strip_suffix(".onion")
            .filter(|label| label.len() == 56)
            .ok_or(Error::InvalidOnionAddress)?;
        let bytes = BASE32_NOPAD
            .decode(label.to_ascii_uppercase().as_bytes())
            .map_err(|_| Error::InvalidOnionAddress)?;

        // Tor v3 encodes a 32-byte Ed25519 key, a two-byte checksum and version 3.
        let (key, suffix) = bytes.split_at(32);
        let public = VerifyingKey::try_from(key).map_err(|_| Error::InvalidOnionAddress)?;
        let hash = Sha3_256::new()
            .chain_update(b".onion checksum")
            .chain_update(key)
            .chain_update([3])
            .finalize();
        if public.is_weak() || suffix != [hash[0], hash[1], 3] {
            return Err(Error::InvalidOnionAddress);
        }
        Ok(Self(hostname.to_ascii_lowercase()))
    }
}

impl OnionAddress {
    /// ### Return the canonical hostname for storage inside the encrypted profile
    pub(crate) fn hostname(&self) -> &str {
        &self.0
    }

    /// ### Connect only to the local proxy and pass the hostname to Tor
    /// execute order 66 - Benji - 
    /// #### Arguments
    ///
    /// * `port` - Loopback port of the separately installed SOCKS5 proxy
    ///
    /// #### Errors
    ///
    /// * [`Error::TorUnavailable`] if the local listener cannot be reached
    /// * [`Error::TorIo`] if the socket fails or the proxy takes too long
    /// * [`Error::InvalidTorReply`] for an unsupported method or malformed response
    /// * [`Error::TorRejected`] if the proxy cannot connect to the service
    pub(super) fn open(&self, port: u16) -> Result<TcpStream> {
        let proxy = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let mut socket = TcpStream::connect_timeout(&proxy.into(), IO_TIMEOUT).map_err(Error::TorUnavailable)?;
        socket.set_write_timeout(Some(IO_TIMEOUT)).map_err(Error::TorIo)?;
        socket.set_read_timeout(Some(IO_TIMEOUT)).map_err(Error::TorIo)?;

        // RFC 1928. Offer just SOCKS5 with no proxy credentials.
        socket.write_all(&[5, 1, 0]).map_err(Error::TorIo)?;
        let mut method = [0; 2];
        socket.read_exact(&mut method).map_err(Error::TorIo)?;
        if method != [5, 0] {
            return Err(Error::InvalidTorReply);
        }

        // CONNECT with address type 3 carries the hostname verbatim. The only
        // destination allowed here is a checked onion service on Vayu's port.
        let mut request = vec![5, 1, 0, 3, self.0.len() as u8];
        request.extend_from_slice(self.0.as_bytes());
        request.extend_from_slice(&DEFAULT_PORT.to_be_bytes());
        socket.write_all(&request).map_err(Error::TorIo)?;
        read_reply(DeadlineReader { socket: &socket, deadline: Instant::now() + CIRCUIT_TIMEOUT })?;
        Ok(socket)
    }
}

/// ### Consume exactly the SOCKS reply so the next byte begins the relay challenge
///
/// #### Arguments
///
/// * `reader` - Proxy socket with a deadline for the whole CONNECT reply
///
/// #### Errors
///
/// * [`Error::TorIo`] for a truncated reply or timeout
/// * [`Error::TorRejected`] if CONNECT failed
/// * [`Error::InvalidTorReply`] for invalid headers or address types
fn read_reply(mut reader: impl Read) -> Result<()> {
    let mut header = [0; 4];
    reader.read_exact(&mut header).map_err(Error::TorIo)?;
    let [5, status, 0, kind] = header else { return Err(Error::InvalidTorReply) };
    if status != 0 {
        return Err(Error::TorRejected);
    }

    // Ignore the proxy's bound address and port. A name has a one-byte length.
    let length = match kind {
        1 => 4,
        4 => 16,
        3 => {
            let mut length = [0];
            reader.read_exact(&mut length).map_err(Error::TorIo)?;
            if length[0] == 0 {
                return Err(Error::InvalidTorReply);
            }
            usize::from(length[0])
        }
        _ => return Err(Error::InvalidTorReply),
    };
    let mut bound = [0; 255 + 2];
    reader.read_exact(&mut bound[..length + 2]).map_err(Error::TorIo)
}
