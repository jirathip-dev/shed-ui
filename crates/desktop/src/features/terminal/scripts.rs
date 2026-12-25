use std::net::{TcpStream, ToSocketAddrs as _};
use std::time::Duration;

use gpui::{Context, Div, Entity, Window, actions};

use super::{ID, Terminal};
use crate::base::here::{News, Wish};
use crate::base::part::{Asks, on};

const TRIES: usize = 60;

actions!(terminal, [Script1, Script2, Script3, Script4, Script5]);

pub(super) fn actions(root: Div, this: &Entity<Terminal>) -> Div {
    let root = on::<_, Script1>(root, this, |this, window, cx| this.run_at(0, window, cx));
    let root = on::<_, Script2>(root, this, |this, window, cx| this.run_at(1, window, cx));
    let root = on::<_, Script3>(root, this, |this, window, cx| this.run_at(2, window, cx));
    let root = on::<_, Script4>(root, this, |this, window, cx| this.run_at(3, window, cx));
    on::<_, Script5>(root, this, |this, window, cx| this.run_at(4, window, cx))
}

fn server(page: &str) -> Option<String> {
    let host = page.strip_prefix("http://")?.split(['/', '?', '#']).next()?;
    let local = ["localhost", "127.0.0.1", "[::1]"];
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let whole = if host == name {
        format!("{host}:80")
    } else {
        host.to_owned()
    };
    local.contains(&name).then_some(whole)
}

fn answers(server: &str) -> bool {
    let all = server.to_socket_addrs().into_iter().flatten();
    all.into_iter()
        .any(|at| TcpStream::connect_timeout(&at, Duration::from_millis(300)).is_ok())
}

impl Terminal {
    fn run_at(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        match self.here.read(cx).scripts().get(index) {
            Some(script) => self.run(&script.name, window, cx),
            None => self.notice("This project has no such script", false, cx),
        }
    }

    pub(super) fn run(&mut self, name: &str, window: &Window, cx: &mut Context<Self>) {
        let Some(script) = self.here.read(cx).scripts().into_iter().find(|s| s.name == name) else {
            return;
        };
        self.start(Some(script.name), window, cx);
        if self.here.read(cx).tab != Some(ID) {
            self.wish(Wish::Panel(ID), cx);
        }
        if let (Some(page), Some(thread)) = (script.page, self.thread_id(cx)) {
            Self::open_when_ready(page, thread, window, cx);
        }
    }

    fn open_when_ready(page: String, thread: String, window: &Window, cx: &Context<Self>) {
        let server = server(&page);
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..TRIES {
                let Some(server) = server.clone() else { break };
                let up = cx.background_executor().spawn(async move { answers(&server) }).await;
                if up {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(500)).await;
            }
            this.update(cx, |this, cx| {
                if this.thread_id(cx).as_ref() == Some(&thread) {
                    this.tell_all(News::Address(page), cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::server;

    #[test]
    fn only_a_server_on_this_computer_is_waited_for() {
        assert_eq!(server("http://localhost:3000/a").as_deref(), Some("localhost:3000"));
        assert_eq!(server("http://localhost").as_deref(), Some("localhost:80"));
        assert_eq!(server("https://example.com/"), None);
        assert_eq!(server("http://example.com:3000"), None);
    }
}
