//! Accepts loopback connections and forwards frames without inspecting MLS.

use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use crate::{Error, Result};
use super::{
    IO_TIMEOUT, Route,
    frame::{self, Kind},
};

/// ### Connected peers indexed by their relay-assigned route
type Routes = Mutex<HashMap<Route, Arc<Peer>>>;

/// ### Running relay bound to an IPv4 loopback port
///
/// Dropping the relay stops the listener and shuts down its client sockets.
pub struct LocalRelay {
    port: u16,
    routes: Arc<Routes>,
    stopping: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
}

/// ### Start a relay and expose its listening port
impl LocalRelay {
    /// ### Start a local relay on an available port
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayIo`] if the listener cannot be configured or started
    pub fn start() -> Result<Self> {
        Self::bind(0)
    }

    /// ### Start a relay on the specified loopback port
    ///
    /// Port zero requests an available port. Returns [`Error::RelayIo`] on failure.
    ///
    /// #### Arguments
    ///
    /// * `port` - Loopback port to bind, or zero to select an available port
    pub fn bind(port: u16) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(Error::RelayIo)?;
        let port = listener.local_addr().map_err(Error::RelayIo)?.port();
        listener.set_nonblocking(true).map_err(Error::RelayIo)?;
        let routes = Arc::new(Routes::default());
        let stopping = Arc::new(AtomicBool::new(false));
        let listener = {
            let routes = Arc::clone(&routes);
            let stopping = Arc::clone(&stopping);
            thread::Builder::new()
                .name("vayu-relay".into())
                .spawn(move || accept_connections(&listener, &routes, &stopping))
                .map_err(Error::RelayIo)?
        };
        Ok(Self { port, routes, stopping, listener: Some(listener) })
    }

    /// ### Return the port for loopback clients
    pub fn port(&self) -> u16 {
        self.port
    }
}

/// ### Stop accepting connections and close client sockets
impl Drop for LocalRelay {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        if let Some(listener) = self.listener.take() {
            listener.thread().unpark();
            let _ = listener.join();
        }
        for (_, peer) in self.routes.lock().unwrap().drain() {
            let _ = peer.socket.shutdown(Shutdown::Both);
        }
    }
}

/// ### Assign a fresh route to each accepted connection
///
/// #### Arguments
///
/// * `listener` - Non-blocking loopback listener
/// * `routes` - Shared map of connected peers
/// * `stopping` - Signals when the listener should stop
fn accept_connections(listener: &TcpListener, routes: &Arc<Routes>, stopping: &AtomicBool) {
    let mut routes_in_order = 1..=u64::MAX;
    while !stopping.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((socket, _)) => {
                let Some(id) = routes_in_order.next() else { return };
                let _ = attach(socket, Route(id), routes);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == ErrorKind::WouldBlock => thread::park_timeout(Duration::from_millis(10)),
            Err(_) => return,
        }
    }
}

/// ### Publish the route, write the registration and start reading submissions
///
/// #### Arguments
///
/// * `socket` - Newly accepted connection
/// * `route` - Route assigned to the connection
/// * `routes` - Shared map of connected peers
///
/// #### Errors
///
/// * [`Error::RelayIo`] if configuring the socket, registering or starting the worker fails
fn attach(socket: TcpStream, route: Route, routes: &Arc<Routes>) -> Result<()> {
    socket.set_nonblocking(false).map_err(Error::RelayIo)?;
    socket.set_write_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
    let peer = Arc::new(Peer { socket, writer: Mutex::new(()) });
    {
        // Publish before the client gets its ID, with the first write reserved for registration.
        let _writer = peer.writer.lock().unwrap();
        routes.lock().unwrap().insert(route, Arc::clone(&peer));
        if let Err(error) = frame::write(&peer.socket, Kind::Registered, route.0, &[]) {
            remove_peer(routes, route, &peer);
            return Err(error);
        }
    }
    let worker = {
        let routes = Arc::clone(routes);
        let peer = Arc::clone(&peer);
        thread::Builder::new().spawn(move || {
            serve(&peer, &routes);
            remove_peer(&routes, route, &peer);
        })
    };
    if let Err(error) = worker {
        remove_peer(routes, route, &peer);
        return Err(Error::RelayIo(error));
    }
    Ok(())
}

/// ### Remove a route before closing its socket
///
/// #### Arguments
///
/// * `routes` - Shared map of connected peers
/// * `route` - Route to remove
/// * `peer` - Peer whose socket will be closed
fn remove_peer(routes: &Routes, route: Route, peer: &Peer) {
    routes.lock().unwrap().remove(&route);
    let _ = peer.socket.shutdown(Shutdown::Both);
}

/// ### Read and respond to one peer's submissions until the connection closes
///
/// #### Arguments
///
/// * `peer` - Connection being served
/// * `routes` - Shared map used to find recipients
fn serve(peer: &Peer, routes: &Routes) {
    loop {
        let response = match frame::read(&peer.socket) {
            Ok(frame) if matches!(frame.kind, Kind::Welcome | Kind::Message) => forward(&frame, routes),
            Ok(_) | Err(Error::InvalidRelayFrame) => Kind::Invalid,
            Err(Error::RelayFrameTooLarge) => Kind::TooLarge,
            Err(_) => break,
        };
        if peer.write(response, 0, &[]).is_err() || matches!(response, Kind::Invalid | Kind::TooLarge) {
            break;
        }
    }
}

/// ### Attempt to forward a payload to the currently connected destination
///
/// #### Arguments
///
/// * `frame` - Submission containing the destination and payload
/// * `routes` - Shared map used to find the destination
fn forward(frame: &frame::Frame, routes: &Routes) -> Kind {
    let route = Route(frame.route);
    // Release the routes lock before a potentially blocking socket write.
    let recipient = routes.lock().unwrap().get(&route).cloned();
    let Some(recipient) = recipient else { return Kind::Disconnected };
    if recipient.write(frame.kind, frame.route, &frame.bytes).is_err() {
        remove_peer(routes, route, &recipient);
        return Kind::Disconnected;
    }
    Kind::Accepted
}

/// ### Socket with one reader and serialised writes
struct Peer {
    socket: TcpStream,
    writer: Mutex<()>,
}

/// ### Serialise writes to one peer
impl Peer {
    /// ### Write an entire frame without interleaving it with another sender's
    ///
    /// #### Arguments
    ///
    /// * `kind` - Wire frame kind
    /// * `route` - Route carried by the frame
    /// * `bytes` - Payload to send
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayFrameTooLarge`] or [`Error::InvalidRelayFrame`] if validation fails
    /// * [`Error::RelayIo`] if the socket write fails
    fn write(&self, kind: Kind, route: u64, bytes: &[u8]) -> Result<()> {
        let _writer = self.writer.lock().unwrap();
        let result = frame::write(&self.socket, kind, route, bytes);
        if result.is_err() {
            // A partial write leaves the stream out of sync.
            let _ = self.socket.shutdown(Shutdown::Both);
        }
        result
    }
}
