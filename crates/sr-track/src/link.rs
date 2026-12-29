//! The live link's wire protocol (`docs/06-track-editor.md`, "The live link protocol"): framed
//! messages over TCP, `"SRL1"`, type, length, payload. The server side lives here, generic
//! over a [`Handler`], so the protocol is tested without a game; the editor game provides
//! the handler (compile, serve, reload).

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::scene::Props;

pub const MAGIC: &[u8; 4] = b"SRL1";
pub const PROTOCOL: u32 = 1;
pub const DEFAULT_PORT: u16 = 47820;
/// Largest message accepted (a scene with its textures).
pub const MAX_MESSAGE: usize = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hello = 1,
    Scene = 2,
    Status = 3,
    Ping = 4,
    Command = 5,
    Log = 6,
}

impl Kind {
    pub fn from_u32(v: u32) -> Option<Kind> {
        Some(match v {
            1 => Kind::Hello,
            2 => Kind::Scene,
            3 => Kind::Status,
            4 => Kind::Ping,
            5 => Kind::Command,
            6 => Kind::Log,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub kind: Kind,
    pub payload: Vec<u8>,
}

impl Message {
    pub fn props(kind: Kind, props: &Props) -> Message {
        Message { kind, payload: props.to_text().into_bytes() }
    }

    pub fn text(kind: Kind, text: &str) -> Message {
        Message { kind, payload: text.as_bytes().to_vec() }
    }

    pub fn as_props(&self) -> Props {
        Props::parse(&String::from_utf8_lossy(&self.payload))
    }
}

pub fn write_message(w: &mut impl Write, m: &Message) -> io::Result<()> {
    let mut head = [0u8; 12];
    head[..4].copy_from_slice(MAGIC);
    head[4..8].copy_from_slice(&(m.kind as u32).to_le_bytes());
    head[8..12].copy_from_slice(&(m.payload.len() as u32).to_le_bytes());
    w.write_all(&head)?;
    w.write_all(&m.payload)?;
    w.flush()
}

/// Read one message. Unknown message types are skipped; a wrong magic is an error (the
/// stream is out of step).
pub fn read_message(r: &mut impl Read) -> io::Result<Message> {
    loop {
        let mut head = [0u8; 12];
        r.read_exact(&mut head)?;
        if &head[..4] != MAGIC {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Screamer Rally link message"));
        }
        let kind = u32::from_le_bytes(head[4..8].try_into().unwrap());
        let len = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
        if len > MAX_MESSAGE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("message of {len} bytes is too large")));
        }
        let mut payload = vec![0u8; len];
        r.read_exact(&mut payload)?;
        if let Some(kind) = Kind::from_u32(kind) {
            return Ok(Message { kind, payload });
        }
    }
}

/// Sends messages to the connected client from any thread (status updates while the game
/// loads, log lines). Sending with no client connected does nothing.
#[derive(Clone, Default)]
pub struct Outbox(Arc<Mutex<Option<TcpStream>>>);

impl Outbox {
    pub fn send(&self, m: &Message) {
        let mut g = self.0.lock().unwrap();
        if let Some(s) = g.as_mut()
            && write_message(s, m).is_err()
        {
            *g = None;
        }
    }

    pub fn status(&self, props: &Props) {
        self.send(&Message::props(Kind::Status, props));
    }

    pub fn log(&self, line: &str) {
        self.send(&Message::text(Kind::Log, line));
    }

    pub fn connected(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
}

/// What the server does with the client's messages.
pub trait Handler: Send + 'static {
    /// Props of the server's HELLO (`server`, `textures`, ...).
    fn hello(&mut self, client: &Props) -> Props;
    /// A scene arrived (SRTS bytes). Status goes back through `out`.
    fn scene(&mut self, srts: Vec<u8>, out: &Outbox);
    /// A command (`cmd=...`).
    fn command(&mut self, props: &Props, out: &Outbox);
    /// The client connected or went away.
    fn connection(&mut self, _connected: bool) {}
}

/// The running server: its address and a way to stop it.
pub struct Server {
    pub addr: SocketAddr,
    pub outbox: Outbox,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Listen on `127.0.0.1:port` (0: any free port) and serve one client at a time on a
    /// thread of its own. A new client replaces the current one.
    pub fn start(port: u16, handler: impl Handler) -> io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let outbox = Outbox::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (out2, stop2) = (outbox.clone(), stop.clone());
        let thread = std::thread::Builder::new().name("track-link".into()).spawn(move || serve(listener, handler, out2, stop2))?;
        Ok(Server { addr, outbox, stop, thread: Some(thread) })
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(s) = self.outbox.0.lock().unwrap().take() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn serve(listener: TcpListener, mut handler: impl Handler, out: Outbox, stop: Arc<AtomicBool>) {
    let mut client: Option<TcpStream> = None;
    while !stop.load(Ordering::Relaxed) {
        // a new client replaces the current one
        match listener.accept() {
            Ok((s, _)) => {
                if client.take().is_some() {
                    handler.connection(false);
                }
                let _ = s.set_nonblocking(false);
                let _ = s.set_nodelay(true);
                let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
                *out.0.lock().unwrap() = s.try_clone().ok();
                client = Some(s);
                handler.connection(true);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
        let Some(s) = client.as_mut() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        match poll_message(s) {
            Ok(None) => {}
            Ok(Some(m)) => match m.kind {
                Kind::Hello => {
                    let reply = handler.hello(&m.as_props());
                    out.send(&Message::props(Kind::Hello, &reply));
                }
                Kind::Scene => handler.scene(m.payload, &out),
                Kind::Command => handler.command(&m.as_props(), &out),
                Kind::Ping => out.send(&Message { kind: Kind::Ping, payload: Vec::new() }),
                Kind::Status | Kind::Log => {}
            },
            Err(_) => {
                client = None;
                *out.0.lock().unwrap() = None;
                handler.connection(false);
            }
        }
    }
}

/// One message if one starts within the read timeout (then read whole, waiting as long as
/// the rest takes), `None` if nothing came.
fn poll_message(s: &mut TcpStream) -> io::Result<Option<Message>> {
    let mut first = [0u8; 1];
    match s.peek(&mut first) {
        Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "client closed")),
        Ok(_) => {}
        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => return Ok(None),
        Err(e) => return Err(e),
    }
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    let r = read_message(s);
    s.set_read_timeout(Some(Duration::from_millis(100)))?;
    r.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    struct Echo(mpsc::Sender<String>);

    impl Handler for Echo {
        fn hello(&mut self, client: &Props) -> Props {
            let mut p = Props::default();
            p.set("server", "test");
            p.set("client_was", client.get("client").unwrap_or("?"));
            p
        }

        fn scene(&mut self, srts: Vec<u8>, out: &Outbox) {
            let mut p = Props::default();
            p.set("state", "ready");
            p.set("bytes", srts.len().to_string());
            out.status(&p);
            self.0.send(format!("scene {}", srts.len())).unwrap();
        }

        fn command(&mut self, props: &Props, out: &Outbox) {
            out.log(&format!("did {}", props.get("cmd").unwrap_or("")));
        }

        fn connection(&mut self, connected: bool) {
            let _ = self.0.send(format!("connected {connected}"));
        }
    }

    #[test]
    fn framing() {
        let m = Message::text(Kind::Log, "hello");
        let mut buf = Vec::new();
        write_message(&mut buf, &m).unwrap();
        // an unknown type before it is skipped
        let mut stream = Vec::new();
        stream.extend_from_slice(MAGIC);
        stream.extend_from_slice(&99u32.to_le_bytes());
        stream.extend_from_slice(&3u32.to_le_bytes());
        stream.extend_from_slice(b"abc");
        stream.extend_from_slice(&buf);
        assert_eq!(read_message(&mut stream.as_slice()).unwrap(), m);
        assert!(read_message(&mut &b"XXXX\0\0\0\0\0\0\0\0"[..]).is_err());
    }

    #[test]
    fn server_round_trip() {
        let (tx, rx) = mpsc::channel();
        let server = Server::start(0, Echo(tx)).unwrap();
        let mut c = TcpStream::connect(server.addr).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "connected true");
        write_message(&mut c, &Message::text(Kind::Hello, "client=unit")).unwrap();
        let hello = read_message(&mut c).unwrap();
        assert_eq!(hello.kind, Kind::Hello);
        assert_eq!(hello.as_props().get("client_was"), Some("unit"));
        // a large scene arrives whole
        let big = vec![7u8; 3 << 20];
        write_message(&mut c, &Message { kind: Kind::Scene, payload: big }).unwrap();
        let st = read_message(&mut c).unwrap();
        assert_eq!(st.as_props().get("bytes"), Some("3145728"));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "scene 3145728");
        write_message(&mut c, &Message { kind: Kind::Ping, payload: Vec::new() }).unwrap();
        assert_eq!(read_message(&mut c).unwrap().kind, Kind::Ping);
        write_message(&mut c, &Message::text(Kind::Command, "cmd=restart")).unwrap();
        assert_eq!(read_message(&mut c).unwrap().payload, b"did restart");
        // a second client replaces the first
        let _c2 = TcpStream::connect(server.addr).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "connected false");
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "connected true");
        server.stop();
    }
}
