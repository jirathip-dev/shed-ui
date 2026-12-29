use std::sync::Arc;
use std::sync::atomic::Ordering;

use shed_ui_core::{Command, Reply};
use tokio::task::JoinHandle;

use crate::letter::Packed;
use crate::outbox::{clock, new_id, passed};
use crate::{Error, Session, Shared, lock};

type Answer = Result<Option<Reply>, Error>;

impl Shared {
    pub(crate) fn hears(&self) {
        self.heard.store(clock().as_secs(), Ordering::SeqCst);
    }
}

impl Session {
    /// When the service last said anything, also only that it is there. It counts from when everything was loaded.
    pub fn heard(&self) -> Option<u64> {
        Some(self.shared.heard.load(Ordering::SeqCst)).filter(|at| *at > 0)
    }

    /// Do it now, or keep it until the service is back. Says what came of it, or none when it waits.
    pub fn post(&self, command: Command, files: Vec<Packed>) -> impl Future<Output = Answer> + Send + use<> {
        self.post_as(new_id(), command, files)
    }

    /// The same under a name of its own. Asked for twice, it is one message. It is in the line when this returns; only the answer has to be awaited.
    pub fn post_as(
        &self,
        id: String,
        command: Command,
        files: Vec<Packed>,
    ) -> impl Future<Output = Answer> + Send + use<> {
        let work = self.line_up(id, command, files);
        async move { work?.await.map_err(|e| Error::Offline(e.to_string()))? }
    }

    fn line_up(&self, id: String, command: Command, files: Vec<Packed>) -> Result<JoinHandle<Answer>, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Error::Refused("That is not a name for a message".into()));
        }
        let online = self.shared.is_online();
        let keeps = {
            let kept = lock(&self.shared.kept);
            kept.folder.is_some() || kept.loose
        };
        if online && !keeps {
            let work = Arc::clone(&self.shared).unkept(id, command, files);
            return Ok(runtime.spawn(async move { work.await.map(Some) }));
        }
        #[cfg(test)]
        {
            let gap = lock(&self.shared.kept).gap.take();
            if let Some(gap) = gap {
                gap();
            }
        }
        let mut direct = files.is_empty() && online;
        {
            let mut kept = lock(&self.shared.kept);
            kept.put(id.clone(), command.clone(), &files)?;
            direct = direct && kept.may_go(&id, passed());
            if direct && kept.goes(&id, false).is_err() {
                kept.rest(&id, passed());
                direct = false;
            }
        }
        let shared = Arc::clone(&self.shared);
        Ok(runtime.spawn(async move {
            if direct && let Some(reply) = Arc::clone(&shared).at_once(id, command).await? {
                return Ok(Some(reply));
            }
            (shared.changed)();
            if shared.is_online() {
                tokio::spawn(shared.deliver());
            }
            Ok(None)
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use shed_ui_core::{Event, Snapshot, ThreadCall};

    use super::*;
    use crate::Link;

    const LONG: Duration = Duration::from_secs(20);

    fn send(session: &Session, id: &str) -> impl Future<Output = Answer> + use<> {
        let call = ThreadCall::Send {
            thread: "t".into(),
            text: "And the hall".into(),
            files: Vec::new(),
            now: false,
        };
        session.post_as(id.into(), call.into(), Vec::new())
    }

    fn wait<T>(session: &Session, work: impl Future<Output = T>) -> T {
        session.runtime.as_ref().unwrap().block_on(work)
    }

    fn service(told: &Arc<AtomicUsize>) -> (Session, TcpListener, TcpStream) {
        let told = Arc::clone(told);
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", door.local_addr().unwrap());
        let session = Session::open_waiting(&url, "x", move || {
            told.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        let stream = door.accept().unwrap().0;
        (session, door, stream)
    }

    fn answers(door: TcpListener, told: Arc<AtomicUsize>) -> Receiver<(String, usize)> {
        let (tell, heard) = channel();
        std::thread::spawn(move || {
            let (mut client, _) = door.accept().unwrap();
            let (mut asked, mut part) = (String::new(), [0; 4096]);
            while !asked.contains("And the hall") {
                let count = client.read(&mut part).unwrap();
                asked.push_str(&String::from_utf8_lossy(&part[..count]));
            }
            tell.send((asked, told.load(Ordering::SeqCst))).unwrap();
            let done = serde_json::to_string(&Reply::Done).unwrap();
            write!(
                client,
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{done}",
                done.len()
            )
            .unwrap();
        });
        heard
    }

    #[test]
    fn a_message_goes_when_the_connection_comes_back_just_before_it_is_in_the_line() {
        let told = Arc::default();
        let (session, door, _stream) = service(&told);
        let heard = answers(door, told);
        let shared = Arc::clone(&session.shared);
        let back = move || {
            *lock(&shared.link) = Link::Online;
            let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
            runtime.block_on(Arc::clone(&shared).deliver());
            assert_eq!(lock(&shared.kept).letters, []);
        };
        lock(&session.shared.kept).gap = Some(Box::new(back));
        assert_eq!(wait(&session, send(&session, "1")), Ok(None));
        let (asked, told) = heard.recv_timeout(LONG).unwrap();
        assert!(asked.contains("x-once: 1"));
        assert_eq!(told, 2, "once that it waits, and once that it goes");
    }

    #[test]
    fn the_service_counts_as_heard_once_everything_was_loaded() {
        let told = Arc::default();
        let (session, door, mut stream) = service(&told);
        let mut part = [0; 4096];
        assert!(stream.read(&mut part).unwrap() > 0);
        let again = serde_json::to_string(&Event::Resync).unwrap();
        let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n: here\n\n";
        write!(stream, "{head}data: {again}\n\n").unwrap();
        let mut asked = door.accept().unwrap().0;
        assert!(asked.read(&mut part).unwrap() > 0);
        assert_eq!(session.heard(), None);
        let all = serde_json::to_string(&Snapshot::default()).unwrap();
        let long = all.len();
        write!(asked, "HTTP/1.1 200 OK\r\ncontent-length: {long}\r\n\r\n{all}").unwrap();
        wait(&session, async {
            while session.heard().is_none() {
                tokio::task::yield_now().await;
            }
        });
        let now = crate::outbox::clock().as_secs();
        assert!(session.heard().is_some_and(|at| at <= now && now < at + 60));
    }

    #[test]
    fn a_message_that_never_left_still_waits_and_can_come_back() {
        let (session, door, _stream) = service(&Arc::default());
        drop(door);
        *lock(&session.shared.link) = Link::Online;
        assert_eq!(wait(&session, send(&session, "1")), Ok(None));
        let state = || {
            let letters = session.letters();
            (letters[0].says().to_owned(), letters[0].can_come_back())
        };
        wait(&session, async {
            while lock(&session.shared.kept).sending || lock(&session.shared.kept).going.contains_key("1") {
                tokio::task::yield_now().await;
            }
        });
        assert_eq!(state(), ("Waiting to send".into(), true));
        assert!(session.take_back("1").unwrap().is_some());
    }
}
