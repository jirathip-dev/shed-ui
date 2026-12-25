use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::bench::{Bench, word};
use super::list::Make;
use super::{Opened, Sizes, still};
use crate::hub::Hub;

const UNSEEN: Duration = Duration::from_secs(10);
const AGAIN: Duration = Duration::from_mins(1);
const BARELY: Duration = Duration::from_secs(5);
const APART: Duration = Duration::from_millis(15);
const QUIET: Duration = Duration::from_millis(400);
const LOOKS: Duration = Duration::from_millis(100);
const MOST: usize = 32 << 20;

#[derive(Default)]
struct Cutter {
    held: Vec<u8>,
    seen: usize,
    begun: bool,
}

impl Cutter {
    fn find(&self, what: &[u8]) -> Option<usize> {
        let rest = self.held.get(self.seen..)?;
        rest.windows(what.len())
            .position(|w| w == what)
            .map(|at| at + self.seen)
    }

    fn push(&mut self, new: &[u8]) -> Option<Vec<u8>> {
        self.held.extend_from_slice(new);
        let mut last = None;
        loop {
            let what: &[u8] = if self.begun { b"\xff\xd9" } else { b"\xff\xd8\xff" };
            let Some(at) = self.find(what) else {
                self.seen = self.held.len().saturating_sub(what.len() - 1).max(self.seen);
                break;
            };
            if self.begun {
                last = Some(self.held.drain(..at + 2).collect());
                self.seen = 0;
            } else {
                self.held.drain(..at);
                self.seen = 2;
            }
            self.begun = !self.begun;
        }
        if self.held.len() > MOST {
            *self = Self::default();
        }
        last
    }
}

#[derive(Clone, Copy)]
enum End {
    Unseen,
    Failed(Instant),
}

struct Now {
    mark: String,
    bytes: Vec<u8>,
    came: Instant,
    asked: Instant,
    settled: bool,
    end: Option<End>,
}

/// What a film has for somebody who looks.
pub enum Next {
    New(String, Vec<u8>),
    Same,
    Nothing,
}

/// The live video of a device, of which only the newest picture is kept.
pub struct Film {
    now: Mutex<Now>,
    news: Condvar,
}

impl Film {
    fn new() -> Self {
        let began = Instant::now();
        let now = Now {
            mark: String::new(),
            bytes: Vec::new(),
            came: began,
            asked: began,
            settled: true,
            end: None,
        };
        Self {
            now: Mutex::new(now),
            news: Condvar::new(),
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, bytes: Vec<u8>) {
        let mark = crate::auth::hash_bytes(&bytes);
        let mut now = self.now();
        if now.mark != mark {
            (now.mark, now.bytes) = (mark, bytes);
            self.news.notify_all();
        }
    }

    /// Wait for a picture that differs from the `last` one.
    pub fn next(&self, last: &str, until: Instant) -> Next {
        let mut now = self.now();
        loop {
            now.asked = Instant::now();
            if now.end.is_some() || now.mark.is_empty() {
                return Next::Nothing;
            }
            if now.mark != last {
                return Next::New(now.mark.clone(), now.bytes.clone());
            }
            let left = until.saturating_duration_since(now.asked);
            if left.is_zero() {
                return Next::Same;
            }
            now = self
                .news
                .wait_timeout(now, left)
                .map_or_else(|e| e.into_inner().0, |waited| waited.0);
        }
    }

    fn finish(&self, end: End) {
        self.now().end.get_or_insert(end);
        self.news.notify_all();
    }

    fn unseen(&self) -> bool {
        let now = self.now();
        now.end.is_some() || now.asked.elapsed() > UNSEEN
    }

    fn worn(&self) -> bool {
        match self.now().end {
            Some(End::Unseen) => true,
            Some(End::Failed(at)) => at.elapsed() > AGAIN,
            None => false,
        }
    }

    fn read(&self, mut from: impl Read) -> u64 {
        let (mut cutter, mut room, mut count) = (Cutter::default(), vec![0; 1 << 16], 0);
        while let Ok(size) = from.read(&mut room) {
            if size == 0 {
                break;
            }
            let Some(picture) = room.get(..size).and_then(|new| cutter.push(new)) else {
                continue;
            };
            count += 1;
            let early = {
                let mut now = self.now();
                let early = count > 1 && now.came.elapsed() < APART;
                if !early {
                    now.came = Instant::now();
                }
                now.settled = false;
                early
            };
            if !early {
                self.put(picture);
            }
        }
        count
    }

    fn rests(&self) -> bool {
        let mut now = self.now();
        let rests = !now.settled && now.came.elapsed() > QUIET;
        now.settled |= rests;
        rests
    }

    fn roll(self: &Arc<Self>, bench: &Bench, one: &Opened, sizes: &Sizes) {
        let android = one.make == Make::Android;
        let look = || {
            if let Ok(bytes) = still(bench, one, sizes) {
                self.put(bytes);
            }
        };
        loop {
            if android {
                look();
            }
            let began = Instant::now();
            let Ok(mut child) = bench.begin(&script(one), false) else {
                return self.finish(End::Failed(began));
            };
            let from = child.stdout.take();
            let film = Arc::clone(self);
            let reader = std::thread::spawn(move || from.map_or(0, |from| film.read(from)));
            while !reader.is_finished() && !self.unseen() {
                if android && self.rests() {
                    look();
                }
                std::thread::sleep(LOOKS);
            }
            Bench::end(&mut child);
            let count = reader.join().unwrap_or_default();
            if self.unseen() {
                return self.finish(End::Unseen);
            }
            if count == 0 && began.elapsed() < BARELY {
                return self.finish(End::Failed(Instant::now()));
            }
        }
    }
}

fn script(one: &Opened) -> String {
    let id = word(&one.id);
    match one.make {
        Make::Apple => format!(
            r#"
url=$(serve_sim --detach -q {id} | sed -n 's/.*"streamUrl":"\([^"]*\)".*/\1/p')
[ -n "$url" ] || exit 1
curl -s -m 10 "${{url%stream.mjpeg}}config" | grep -q '"orientation":"portrait"' || exit 1
exec curl -s -N "$url""#
        ),
        Make::Android => format!(
            r#"
command -v ffmpeg >/dev/null || exit 1
at() {{ adb -s {id} shell dumpsys window displays | grep -m 1 -o 'mCurrentRotation=[A-Z0-9_]*'; }}
was=$(at)
adb -s {id} exec-out screenrecord --output-format=h264 --time-limit=180 - |
  ffmpeg -v quiet -threads 1 -flags low_delay -probesize 32 -f h264 -i - -f image2pipe -c:v mjpeg -q:v 5 - &
film=$!
while kill -0 $film 2>/dev/null && [ "$(at)" = "$was" ]; do sleep 2; done
kill $film 2>/dev/null
exit 0"#
        ),
    }
}

/// The films of the devices that somebody looks at.
#[derive(Default)]
pub struct Films(Mutex<BTreeMap<String, Arc<Film>>>);

impl Films {
    fn all(&self) -> MutexGuard<'_, BTreeMap<String, Arc<Film>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stop a film. The next look starts a new one.
    pub fn stop(&self, slot: &str) {
        if let Some(film) = self.all().remove(slot) {
            film.finish(End::Unseen);
        }
    }
}

impl Hub {
    /// The film of a device, which begins when somebody looks.
    pub fn device_film(&self, slot: &str) -> Option<Arc<Film>> {
        let mut all = self.films.all();
        if let Some(film) = all.get(slot).filter(|f| !f.worn()) {
            return Some(Arc::clone(film));
        }
        let one = self.device_beside(slot).ok()?;
        let film = Arc::new(Film::new());
        all.insert(slot.to_owned(), Arc::clone(&film));
        drop(all);
        let (bench, sizes, own) = (self.bench(&one.host), self.sizes.clone(), Arc::clone(&film));
        std::thread::spawn(move || own.roll(&bench, &one, &sizes));
        Some(film)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(name: &str) -> Vec<u8> {
        [b"\xff\xd8\xff", name.as_bytes(), b"\xff\xd9"].concat()
    }

    #[test]
    fn pictures_are_cut_out_of_a_stream_in_any_pieces() {
        let part = |name: &str| [b"--frame\r\nContent-Length: 6\r\n\r\n", &*picture(name), b"\r\n"].concat();
        let stream = [part("one"), part("two")].concat();
        for size in [1, 2, 7, 31, stream.len()] {
            let mut cutter = Cutter::default();
            let found: Vec<_> = stream.chunks(size).filter_map(|c| cutter.push(c)).collect();
            assert_eq!(found.last(), Some(&picture("two")), "{size}");
        }
        let mut cutter = Cutter::default();
        assert_eq!(cutter.push(&picture("a")[..5]), None);
        assert_eq!(cutter.held.len(), 5);
        cutter.push(&vec![0; MOST]);
        assert_eq!(cutter.held.len(), 0);
    }

    #[test]
    fn a_film_gives_only_what_is_new() {
        let film = Film::new();
        let past = film.now().asked;
        assert!(matches!(film.next("", past), Next::Nothing));
        assert_eq!(film.read(&*picture("one")), 1);
        let Next::New(mark, bytes) = film.next("", past) else {
            panic!("no picture");
        };
        assert_eq!(bytes, picture("one"));
        assert!(matches!(film.next(&mark, past), Next::Same));
        assert!(!film.worn() && !film.unseen());
        film.finish(End::Failed(past));
        film.finish(End::Unseen);
        assert!(film.unseen() && !film.worn());
        assert!(matches!(film.next("", past), Next::Nothing));
    }
}
