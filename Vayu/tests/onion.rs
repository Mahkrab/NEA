//! Check the Tor boundary offline with a synthetic address and a loopback SOCKS5 proxy.

use vayu::{Error, relay::OnionAddress};

/// ### RFC 8032 test key encoded independently as a v3 address
const HOST: &str = "25njqamcweflpvkl73j4szahhihoc4xt3ktcgjnpaingr5yhkenl5sid.onion";

/// ### Accept a complete v3 address and reject typos, other destinations and weak keys
#[test]
fn check_host_before_connecting() {
    assert!(HOST.parse::<OnionAddress>().is_ok());
    for invalid in [
        "",
        "localhost",
        "127.0.0.1",
        "example.org",
        "abcdefghijklmnop.onion",
        // A matching checksum alone cannot make a weak Ed25519 key valid.
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaam2dqd.onion",
        &HOST.replace("5sid", "5sad"),
        &HOST.replace("5sid", "5sic"),
        &HOST.replace('2', "0"),
        &format!("http://{HOST}"),
        &format!("{HOST}:7000"),
        &format!("{HOST}/path"),
        &format!("{HOST}.example.org"),
    ] {
        let Err(error) = invalid.parse::<OnionAddress>() else { panic!("accepted invalid hostname") };
        assert!(matches!(error, Error::InvalidOnionAddress));
        assert!(invalid.is_empty() || !format!("{error:?}").contains(invalid));
    }
}

#[cfg(feature = "sqlcipher")]
mod proxy {
    use std::{
        thread,
        time::Duration,
        io::{Read, Write},
        net::{TcpStream, TcpListener, Shutdown},
    };

    use vayu::{
        Error,
        profile::{Profile, RelayRoute},
        relay::RelayConnection,
    };

    use super::HOST;

    /// ### Run a single client against a disposable proxy and check its initial greeting
    ///
    /// #### Arguments
    ///
    /// * `profile` - Unlocked test mailbox
    /// * `respond` - Proxy behaviour after reading the greeting
    ///
    /// #### Errors
    ///
    /// * Return the actual client error so each test can check the failure
    fn connect(profile: &Profile, respond: impl FnOnce(TcpStream) + Send + 'static) -> vayu::Result<RelayConnection> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let proxy = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut greeting = [0; 3];
            socket.read_exact(&mut greeting).unwrap();
            assert_eq!(greeting, [5, 1, 0]);
            respond(socket);
        });
        let result = RelayConnection::connect_onion(&HOST.parse().unwrap(), port, profile);
        proxy.join().unwrap();
        result
    }

    /// ### Require a domain request containing the original hostname and port 7000
    ///
    /// #### Arguments
    ///
    /// * `socket` - Local proxy's end of the connection
    fn request(socket: &mut TcpStream) {
        socket.write_all(&[5, 0]).unwrap();
        let mut bytes = [0; 69];
        socket.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes[..5], [5, 1, 0, 3, 62]);
        assert_eq!(&bytes[5..67], HOST.as_bytes());
        assert_eq!(bytes[67..], 7000_u16.to_be_bytes());
    }

    /// ### Preserve a challenge sent immediately after each form of bound address
    #[test]
    fn login_starts_at_the_first_byte_after_socks() {
        let directory = tempfile::tempdir().unwrap();
        let profile = Profile::create(directory.path(), "fixture").unwrap();
        for bound in [vec![1, 0, 0, 0, 0], vec![3, 1, b'x'], vec![4; 17]] {
            let connection = connect(&profile, move |mut socket| {
                request(&mut socket);
                let mut response = vec![5, 0, 0];
                response.extend(bound);
                response.extend([0, 0]); // Bound port
                response.extend([0, 0, 0, 34, 6, 8]); // Vayu challenge
                response.extend([42; 32]);
                socket.write_all(&response).unwrap();
                let mut proof = [0; 102];
                socket.read_exact(&mut proof).unwrap();
                assert_eq!(proof[..6], [0, 0, 0, 98, 6, 9]);
                socket.write_all(&[0, 0, 0, 2, 6, 1]).unwrap();
            })
            .unwrap();
            assert!(connection.mailbox_address() == profile.mailbox_address());
        }
        drop(profile);
        let profile = Profile::open(directory.path(), "fixture").unwrap();
        assert!(profile.relay_route().unwrap() == Some(RelayRoute::Tor(HOST.parse().unwrap())));
        assert!(matches!(RelayConnection::connect(7000, &profile), Err(Error::RelayChanged)));
    }

    /// ### A SOCKS success alone must never save a relay
    #[test]
    fn failed_mailbox_login_leaves_setup_open() {
        let directory = tempfile::tempdir().unwrap();
        let profile = Profile::create(directory.path(), "fixture").unwrap();
        let rejected = connect(&profile, |mut socket| {
            request(&mut socket);
            socket.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
            socket.write_all(&[0, 0, 0, 34, 6, 8]).unwrap();
            socket.write_all(&[42; 32]).unwrap();
            socket.read_exact(&mut [0; 102]).unwrap();
            socket.write_all(&[0, 0, 0, 2, 6, 10]).unwrap();
        });
        assert!(matches!(rejected, Err(Error::RelayAuthenticationFailed)));
        assert!(profile.relay_route().unwrap().is_none());
    }

    /// ### Return a proxy error if the selected loopback port has no listener
    #[test]
    fn missing_proxy_stops_the_connection() {
        let directory = tempfile::tempdir().unwrap();
        let profile = Profile::create(directory.path(), "fixture").unwrap();
        let proxy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = proxy.local_addr().unwrap().port();
        drop(proxy);
        let result = RelayConnection::connect_onion(&HOST.parse().unwrap(), port, &profile);
        assert!(matches!(result, Err(Error::TorUnavailable(_))));
        assert!(profile.relay_route().unwrap().is_none());
    }

    /// ### Never send a login after an unsupported method or failed CONNECT
    #[test]
    fn stop_on_proxy_errors() {
        let directory = tempfile::tempdir().unwrap();
        let profile = Profile::create(directory.path(), "fixture").unwrap();
        let refused = connect(&profile, |mut socket| {
            socket.write_all(&[5, 2]).unwrap();
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        assert!(matches!(refused, Err(Error::InvalidTorReply)));

        let replies: &[&[u8]] = &[
            &[5, 4, 0, 1],    // Host unreachable
            &[4, 0, 0, 1],    // Wrong SOCKS version
            &[5, 0, 1, 1],    // Reserved byte set
            &[5, 0, 0, 2],    // Unknown address type
            &[5, 0, 0, 3, 0], // Empty name
            &[5, 0, 0, 1, 0], // Truncated IPv4 address
        ];
        for &reply in replies {
            let result = connect(&profile, move |mut socket| {
                request(&mut socket);
                socket.write_all(reply).unwrap();
                socket.shutdown(Shutdown::Write).unwrap();
                assert_eq!(socket.read(&mut [0]).unwrap(), 0);
            });
            match reply {
                [5, 4, ..] => assert!(matches!(result, Err(Error::TorRejected))),
                [5, 0, 0, 1, 0] => assert!(matches!(result, Err(Error::TorIo(_)))),
                _ => assert!(matches!(result, Err(Error::InvalidTorReply))),
            }
        }
    }
}
