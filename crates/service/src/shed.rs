use std::io::{self, BufRead as _, BufReader, ErrorKind, Write as _};
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use shed_client::proto::{
    ErrorCode, Event, EventsParams, Hello, Method, Request, Response, ScreenUpdate, Target, WatchParams,
};
use shed_client::{Calls, Error, MIN_PROTOCOL, Streamed};
use socket2::{Domain, SockAddr, Socket, Type};

use crate::hub::SOURCE;

pub(crate) const SILENT: &str = "shed did not answer";
const LIMIT: Duration = if cfg!(test) {
    Duration::from_millis(150)
} else {
    Duration::from_secs(10)
};
const DRAFT: f64 = if cfg!(test) { 0.0 } else { 60.0 };

/// One limit covers the whole call, from connecting through the last piece of the answer. With `timeout(None)`, the usual limit still applies until a stream opens.
pub struct Shed {
    path: PathBuf,
    idle: Mutex<Option<Connection>>,
    limit: Duration,
}

struct Connection {
    reader: BufReader<UnixStream>,
    server: Hello,
    next: u64,
}

#[derive(Clone, Copy)]
struct Deadline {
    start: Instant,
    limit: Duration,
}

impl Deadline {
    fn new(limit: Duration) -> Self {
        Self {
            start: Instant::now(),
            limit,
        }
    }

    fn left(self) -> io::Result<Duration> {
        let left = self.limit.saturating_sub(self.start.elapsed());
        if left.is_zero() {
            return Err(io::Error::new(ErrorKind::TimedOut, SILENT));
        }
        Ok(left.max(Duration::from_millis(1)))
    }

    fn dial(self, path: &Path) -> io::Result<UnixStream> {
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
        socket.set_write_timeout(Some(self.left()?))?;
        socket.connect(&SockAddr::unix(path)?).map_err(|e| {
            if transient(&e) {
                io::Error::new(ErrorKind::TimedOut, SILENT)
            } else {
                e
            }
        })?;
        socket.set_write_timeout(None)?;
        socket.set_nonblocking(true)?;
        Ok(OwnedFd::from(socket).into())
    }

    fn ready(self, stream: &UnixStream, flags: PollFlags) -> io::Result<()> {
        let mut fds = [PollFd::new(stream.as_fd(), flags)];
        loop {
            let timeout = PollTimeout::try_from(self.left()?.as_millis() + 1).unwrap_or(PollTimeout::MAX);
            match poll(&mut fds, timeout) {
                Ok(0) | Err(Errno::EINTR) => {}
                Ok(_) => return Ok(()),
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn send(self, mut stream: &UnixStream, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            self.ready(stream, PollFlags::POLLOUT)?;
            match stream.write(bytes) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => bytes = bytes.split_at(n).1,
                Err(e) if transient(&e) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn line(self, reader: &mut BufReader<UnixStream>) -> io::Result<Vec<u8>> {
        let mut line = Vec::new();
        loop {
            if reader.buffer().is_empty() {
                self.ready(reader.get_ref(), PollFlags::POLLIN)?;
            }
            let bytes = match reader.fill_buf() {
                Ok([]) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(bytes) => bytes,
                Err(e) if transient(&e) => continue,
                Err(e) => return Err(e),
            };
            let end = bytes.iter().position(|&b| b == b'\n');
            let n = end.map_or(bytes.len(), |i| i + 1);
            line.extend_from_slice(bytes.split_at(n).0);
            reader.consume(n);
            if end.is_some() {
                return Ok(line);
            }
        }
    }
}

fn transient(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}

fn extra(method: Method, params: &Value) -> Duration {
    let seconds = |key: &str| params.pointer(key).and_then(Value::as_f64);
    let wait = match method {
        Method::Wait => seconds("/timeout").unwrap_or_default(),
        Method::Exec => seconds("/timeout").unwrap_or_default() + seconds("/slot/wait_s").unwrap_or_default(),
        Method::Send => seconds("/draft_wait").unwrap_or(DRAFT),
        Method::Handover => 10.0,
        _ => 0.0,
    };
    Duration::try_from_secs_f64(wait).unwrap_or_default()
}

fn json<T>(value: serde_json::Result<T>) -> Result<T, Error> {
    value.map_err(|e| Error::Bad(e.to_string()))
}

fn ours() -> Hello {
    Hello {
        oldest: Some(MIN_PROTOCOL),
        client: Some(SOURCE.into()),
        ..Hello::ours()
    }
}

fn version(theirs: Option<Hello>, needs: Option<String>) -> Error {
    Error::Version {
        ours: Box::new(ours()),
        theirs: theirs.map(Box::new),
        refusal: None,
        needs,
    }
}

fn early(e: Error) -> Error {
    let kind = match &e {
        Error::Version { .. } | Error::Rpc(_) => return e,
        Error::Io { source, .. } => source.kind(),
        Error::Bad(_) => ErrorKind::InvalidData,
    };
    Error::Io {
        socket: PathBuf::new(),
        source: io::Error::new(kind, e),
    }
}

pub(crate) fn before_call(source: &io::Error) -> bool {
    matches!(source.get_ref(), Some(e) if e.is::<Error>())
}

impl Connection {
    fn alive(&self) -> bool {
        let fd = PollFd::new(self.reader.get_ref().as_fd(), PollFlags::POLLIN);
        self.reader.buffer().is_empty() && matches!(poll(&mut [fd], PollTimeout::ZERO), Ok(0))
    }

    fn exchange(&mut self, method: Method, params: Value, write: Deadline, wait: Duration) -> Result<Value, Error> {
        let request = Request::new(self.next, method, params);
        self.next += 1;
        let mut bytes = json(serde_json::to_vec(&request))?;
        bytes.push(b'\n');

        write.send(self.reader.get_ref(), &bytes).map_err(stream_error)?;
        let read = Deadline {
            limit: write.limit.saturating_add(wait),
            ..write
        };
        let line = read.line(&mut self.reader).map_err(stream_error)?;
        let reply: Response = json(serde_json::from_slice(&line))?;
        if reply.jsonrpc != request.jsonrpc || Some(reply.id) != request.id {
            return Err(Error::Bad("unexpected answer".into()));
        }
        if let Some(e) = reply.error {
            if reply.result.is_some() {
                return Err(Error::Bad("both result and error".into()));
            }
            if method == Method::Hello && e.code == ErrorCode::Version.code() {
                return Err(Error::Version {
                    ours: Box::new(ours()),
                    theirs: None,
                    refusal: Some(e),
                    needs: None,
                });
            }
            let needs = if e.code == ErrorCode::MethodNotFound.code() {
                Some(method.name())
            } else {
                e.message.strip_prefix("INVALID_PARAMS: unknown field ")
            };
            if let Some(name) = needs {
                return Err(version(Some(self.server.clone()), Some(name.to_owned())));
            }
            return Err(Error::Rpc(e));
        }
        reply.result.ok_or_else(|| Error::Bad("missing answer".into()))
    }
}

impl Shed {
    #[must_use]
    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            idle: Mutex::default(),
            limit: LIMIT,
        }
    }

    #[must_use]
    pub fn timeout(mut self, limit: Option<Duration>) -> Self {
        self.limit = limit.unwrap_or(LIMIT);
        self
    }

    fn connect(&self, deadline: Deadline) -> Result<Connection, Error> {
        let stream = deadline.dial(&self.path).map_err(|source| Error::Io {
            socket: self.path.clone(),
            source,
        })?;
        let mut conn = Connection {
            reader: BufReader::new(stream),
            server: ours(),
            next: 1,
        };
        let params = json(serde_json::to_value(&conn.server))?;
        let reply = conn.exchange(Method::Hello, params, deadline, Duration::ZERO)?;
        let server: Hello = json(serde_json::from_value(reply))?;
        if !server.compatible() || server.protocol < MIN_PROTOCOL {
            return Err(version(Some(server), None));
        }
        conn.server = server;
        Ok(conn)
    }

    fn using<T>(&self, call: impl FnOnce(&mut Connection, Deadline) -> Result<T, Error>) -> Result<T, Error> {
        let deadline = Deadline::new(self.limit);
        let idle = || self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = idle().take();
        let mut conn = match kept.filter(Connection::alive) {
            Some(conn) => conn,
            None => self.connect(deadline).map_err(early)?,
        };
        let result = call(&mut conn, deadline);
        if matches!(result, Ok(_) | Err(Error::Rpc(_))) {
            *idle() = Some(conn);
        }
        result
    }

    pub fn hello(&self) -> Result<Hello, Error> {
        self.using(|conn, _| Ok(conn.server.clone()))
    }

    fn open(&self, method: Method, params: &impl Serialize) -> Result<BufReader<UnixStream>, Error> {
        let deadline = Deadline::new(self.limit);
        let mut conn = self.connect(deadline).map_err(early)?;
        let params = json(serde_json::to_value(params))?;
        conn.exchange(method, params, deadline, Duration::ZERO)?;
        conn.reader.get_ref().set_nonblocking(false).map_err(stream_error)?;
        Ok(conn.reader)
    }

    pub fn events(&self, params: &EventsParams) -> Result<Stream<Event>, Error> {
        self.open(Method::Events, params).map(Stream::new)
    }

    pub fn watch(&self, name: &str, since: Option<u64>) -> Result<Stream<ScreenUpdate>, Error> {
        let params = WatchParams {
            terminal: name.into(),
            since,
        };
        self.open(Method::ScreenWatch, &params).map(Stream::new)
    }

    pub fn attach(&self, name: &str) -> Result<(BufReader<UnixStream>, UnixStream), Error> {
        let reader = self.open(Method::Attach, &Target { name: name.into() })?;
        let writer = reader.get_ref().try_clone().map_err(stream_error)?;
        Ok((reader, writer))
    }
}

fn stream_error(source: io::Error) -> Error {
    Error::Io {
        socket: PathBuf::new(),
        source,
    }
}

impl Calls for Shed {
    fn call_raw(&self, method: Method, params: Value) -> Result<Value, Error> {
        let wait = extra(method, &params);
        self.using(|conn, deadline| conn.exchange(method, params, deadline, wait))
    }
}

pub struct Stream<T> {
    reader: BufReader<UnixStream>,
    line: Vec<u8>,
    item: std::marker::PhantomData<fn() -> T>,
}

impl<T> Stream<T> {
    fn new(reader: BufReader<UnixStream>) -> Self {
        Self {
            reader,
            line: Vec::new(),
            item: std::marker::PhantomData,
        }
    }

    #[must_use]
    pub fn tick(self, every: Duration) -> Self {
        self.reader.get_ref().set_read_timeout(Some(every)).ok();
        self
    }
}

impl<T: DeserializeOwned> Iterator for Stream<T> {
    type Item = Streamed<T>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.reader.read_until(b'\n', &mut self.line) {
            Err(e) if transient(&e) || e.kind() == ErrorKind::TimedOut => return Some(Streamed::Quiet),
            Ok(0) | Err(_) => return None,
            Ok(_) => {}
        }
        let line = self.line.trim_ascii_end();
        let item = serde_json::from_slice::<Value>(line).ok().and_then(|v| {
            let seq = v.pointer("/params/seq").and_then(Value::as_u64);
            match (v.get("method").and_then(Value::as_str), seq) {
                (Some("heartbeat"), _) => Some(Streamed::Quiet),
                (Some("reset"), Some(n)) => Some(Streamed::Reset(n)),
                (Some("lagged"), Some(n)) => Some(Streamed::Lagged(n)),
                _ => serde_json::from_value(v).ok().map(Streamed::Item),
            }
        });
        let item = item.unwrap_or_else(|| Streamed::Skipped(String::from_utf8_lossy(line).into_owned()));
        self.line.clear();
        Some(item)
    }
}

#[cfg(test)]
mod tests;
