//! Accepts loopback connections and routes frames without inspecting MLS.

use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{Error, Result, profile::MailboxAddress};
use super::{
    IO_TIMEOUT, login, PayloadKind,
    queue::Queue,
    receipt::MessageId,
    confirmations::History,
    frame::{self, Kind},
};

/// ### Private socket identifier that never appears in a client's frames
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Route(u64);

/// ### Keep authenticated routes, waiting copies and receipts consistent
#[derive(Default)]
struct Registry {
    connections: HashMap<Route, Connection>,
    mailboxes: HashMap<MailboxAddress, Route>,
    queue: Queue,
    history: History,
}

impl Registry {
    /// ### Keep a socket handle so writes can happen outside the registry lock
    ///
    /// #### Arguments
    ///
    /// * `mailbox` - Authenticated destination to look up
    fn lookup(&self, mailbox: MailboxAddress) -> Option<(Route, Arc<Peer>)> {
        let route = *self.mailboxes.get(&mailbox)?;
        Some((route, Arc::clone(&self.connections.get(&route)?.peer)))
    }
}

/// ### Track pending sockets for shutdown without making them reachable
struct Connection {
    peer: Arc<Peer>,
    mailbox: Option<MailboxAddress>,
}

/// ### Share access to the live registry across connection workers
type Routes = Mutex<Registry>;

/// ### Running relay bound to an IPv4 loopback port
///
/// Dropping the relay stops the listener and shuts down its client sockets.
/// A new relay always starts with an empty queue.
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
        let mut registry = self.routes.lock().unwrap();
        registry.mailboxes.clear();
        for (_, connection) in registry.connections.drain() {
            let _ = connection.peer.socket.shutdown(Shutdown::Both);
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
    let mut last_cleanup = Instant::now();
    while !stopping.load(Ordering::Relaxed) {
        // Reclaim expired messages even when nobody connects or sends anything.
        if last_cleanup.elapsed() >= Duration::from_secs(1) {
            let mut registry = routes.lock().unwrap();
            last_cleanup = Instant::now();
            registry.queue.expire(last_cleanup);
            registry.history.expire(last_cleanup);
        }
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

/// ### Start a login worker so a slow client cannot stall the listener
///
/// #### Arguments
///
/// * `socket` - Newly accepted connection
/// * `route` - Route assigned to the connection
/// * `routes` - Shared map of connected peers
///
/// #### Errors
///
/// * [`Error::RelayIo`] if configuring the socket or starting the worker fails
fn attach(socket: TcpStream, route: Route, routes: &Arc<Routes>) -> Result<()> {
    socket.set_nonblocking(false).map_err(Error::RelayIo)?;
    socket.set_write_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
    let peer = Arc::new(Peer { socket, writer: Mutex::new(()) });
    let pending = Connection { peer: Arc::clone(&peer), mailbox: None };
    routes.lock().unwrap().connections.insert(route, pending);
    let worker = {
        let routes = Arc::clone(routes);
        let peer = Arc::clone(&peer);
        thread::Builder::new().spawn(move || {
            match register(&peer, route, &routes) {
                Ok(session) => serve(&peer, &routes, &session),
                Err(Error::MailboxInUse) => {
                    let _ = peer.write(Kind::InUse, &[]);
                }
                Err(Error::RelayIo(_)) => {}
                Err(_) => {
                    let _ = peer.write(Kind::Rejected, &[]);
                }
            }
            remove_peer(&routes, route, &peer);
        })
    };
    if let Err(error) = worker {
        remove_peer(routes, route, &peer);
        return Err(Error::RelayIo(error));
    }
    Ok(())
}

/// ### Register the authenticated owner and send waiting messages before live traffic
///
/// #### Arguments
///
/// * `peer` - Pending client whose first response must prove ownership
/// * `route` - Connection identifier reserved by the listener
/// * `routes` - Pending sockets and live mailbox owners
///
/// #### Errors
///
/// * [`Error::MailboxInUse`] if the same mailbox is already live
/// * [`Error::RelayAuthenticationFailed`] if login fails or shutdown removed the socket
/// * Login or socket errors if the proof exchange, registration or collection fails
fn register(peer: &Peer, route: Route, routes: &Routes) -> Result<login::Session> {
    let session = login::authenticate(&peer.socket)?;
    let mailbox = session.mailbox;
    peer.socket.set_read_timeout(None).map_err(Error::RelayIo)?;

    // A sender can find this route as soon as we release the registry. Reserve
    // this socket's writer first so live traffic waits behind the entire queue.
    let _writer = peer.writer.lock().unwrap();
    let waiting = {
        let mut registry = routes.lock().unwrap();
        if registry.mailboxes.contains_key(&mailbox) {
            return Err(Error::MailboxInUse);
        }
        let connection = registry.connections.get_mut(&route).ok_or(Error::RelayAuthenticationFailed)?;
        connection.mailbox = Some(mailbox);
        registry.mailboxes.insert(mailbox, route);
        registry.queue.waiting(mailbox, Instant::now())
    };

    peer.write_locked(Kind::Registered, &[])?;
    for message in waiting {
        if let Some(bytes) = message.payload_at(Instant::now()) {
            peer.write_locked(Kind::Payload(PayloadKind::Message, mailbox), bytes)?;
        }
    }
    Ok(session)
}

/// ### Remove a route before closing its socket
///
/// #### Arguments
///
/// * `routes` - Shared map of connected peers
/// * `route` - Route to remove
/// * `peer` - Peer whose socket will be closed
fn remove_peer(routes: &Routes, route: Route, peer: &Peer) {
    {
        let mut registry = routes.lock().unwrap();
        // A failed second login must never remove the first connection's mailbox.
        if let Some(connection) = registry.connections.remove(&route)
            && let Some(mailbox) = connection.mailbox
        {
            registry.mailboxes.remove(&mailbox);
        }
    }
    let _ = peer.socket.shutdown(Shutdown::Both);
}

/// ### Handle submissions and one-way receipts on an authenticated connection
///
/// #### Arguments
///
/// * `peer` - Connection being served
/// * `routes` - Shared mailbox routes and queue
/// * `session` - Authenticated owner and challenge for this socket
fn serve(peer: &Peer, routes: &Routes, session: &login::Session) {
    loop {
        let response = match frame::read(&peer.socket) {
            Ok(frame::Frame { kind: Kind::Payload(kind, mailbox), bytes }) => {
                forward(peer, session.mailbox, mailbox, kind, &bytes, routes)
            }
            Ok(frame::Frame { kind: Kind::Receipt, bytes }) => {
                if let Some(id) = session.verify_receipt(&bytes) {
                    confirm(routes, session, id, &bytes);
                    // A reply here could be mistaken for the next submission's status.
                    continue;
                }
                Kind::Invalid
            }
            Ok(_) | Err(Error::InvalidRelayFrame) => Kind::Invalid,
            Err(Error::RelayFrameTooLarge) => Kind::TooLarge,
            Err(_) => break,
        };
        if peer.write(response, &[]).is_err() || matches!(response, Kind::Invalid | Kind::TooLarge) {
            break;
        }
    }
}

/// ### Save a verified receipt and notify the original sender if connected
///
/// #### Arguments
///
/// * `routes` - Live connections and retained messages
/// * `session` - Recipient login used to verify the receipt
/// * `id` - Message identifier covered by the signature
/// * `receipt` - Signed receipt bytes to pass on unchanged
fn confirm(routes: &Routes, session: &login::Session, id: MessageId, receipt: &[u8]) {
    let (route, sender, proof) = {
        let mut registry = routes.lock().unwrap();
        let now = Instant::now();
        let Some(owner) = registry.queue.acknowledge(session.mailbox, id, now) else { return };
        let proof = registry.history.record(owner, session, id, receipt, now);
        let Some((route, sender)) = registry.lookup(owner) else { return };
        (route, sender, proof)
    };
    if sender.write(Kind::Confirmed, &proof).is_err() {
        remove_peer(routes, route, &sender);
    }
}

/// ### Retain application messages until receipt, even during a live exchange
///
/// #### Arguments
///
/// * `peer` - Submitting socket, used to return a previously saved proof
/// * `sender` - Mailbox authenticated on that socket
/// * `mailbox` - Address supplied by the sender
/// * `kind` - Welcome or application message
/// * `bytes` - Unmodified MLS payload
/// * `routes` - Current authenticated connections and pending deliveries
fn forward(
    peer: &Peer,
    sender: MailboxAddress,
    mailbox: MailboxAddress,
    kind: PayloadKind,
    bytes: &[u8],
    routes: &Routes,
) -> Kind {
    let id = (kind == PayloadKind::Message).then(|| MessageId::from_ciphertext(bytes));
    let (route, recipient) = {
        let mut registry = routes.lock().unwrap();
        if let Some(id) = id {
            let now = Instant::now();
            if let Some(proof) = registry.history.find(sender, mailbox, id, now) {
                // The sender missed a receipt. No second delivery is necessary.
                drop(registry);
                let _ = peer.write(Kind::Confirmed, &proof);
                return Kind::Accepted;
            }
            if !registry.queue.try_push(sender, mailbox, id, bytes, now) {
                return Kind::QueueFull;
            }
        }
        let Some(destination) = registry.lookup(mailbox) else {
            return unavailable(kind);
        };
        destination
    };
    if recipient.write(Kind::Payload(kind, mailbox), bytes).is_err() {
        // The retained copy survives a disconnect during the write.
        remove_peer(routes, route, &recipient);
        return unavailable(kind);
    }
    Kind::Accepted
}

/// ### A failed Welcome rolls back the chat, while text remains queued
///
/// #### Arguments
///
/// * `kind` - Payload that could not reach a live socket
fn unavailable(kind: PayloadKind) -> Kind {
    match kind {
        PayloadKind::Welcome => Kind::Disconnected,
        PayloadKind::Message => Kind::Queued,
    }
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
    /// * `bytes` - Payload to send
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayFrameTooLarge`] or [`Error::InvalidRelayFrame`] if validation fails
    /// * [`Error::RelayIo`] if the socket write fails
    fn write(&self, kind: Kind, bytes: &[u8]) -> Result<()> {
        let _writer = self.writer.lock().unwrap();
        self.write_locked(kind, bytes)
    }

    /// ### Write one frame while the caller holds the socket's writer lock
    ///
    /// #### Arguments
    ///
    /// * `kind` - Wire frame kind
    /// * `bytes` - Payload to send
    ///
    /// #### Errors
    ///
    /// * Frame validation errors or [`Error::RelayIo`] close the socket before
    ///   another writer can append to a partial frame
    fn write_locked(&self, kind: Kind, bytes: &[u8]) -> Result<()> {
        frame::write(&self.socket, kind, bytes).inspect_err(|_| {
            let _ = self.socket.shutdown(Shutdown::Both);
        })
    }
}
