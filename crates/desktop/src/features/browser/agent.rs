use std::time::{Duration, Instant};

use gpui::{AsyncWindowContext, Context, WeakEntity, Window};
use shed_ui_core::job::site;
use shed_ui_core::{BrowserCall, Did, Job, Work};
use shed_ui_web::{Awake, Shot};

use super::{Browser, ID};
use crate::base::here::Wish;
use crate::base::part::Asks;

const LOADS: Duration = Duration::from_secs(20);
const SETTLES: Duration = Duration::from_millis(400);
const LOOKS: Duration = Duration::from_millis(100);

fn failed(why: &str) -> Did {
    Did {
        error: Some(why.to_owned()),
        ..Did::default()
    }
}

impl Browser {
    pub(super) fn take_jobs(&self, window: &Window, cx: &Context<Self>) {
        let jobs: Vec<Job> = match &self.here.read(cx).session {
            Some(session) => session
                .store()
                .jobs
                .drain(..)
                .rev()
                .filter(|j| self.minds(&j.thread, cx))
                .collect(),
            None => return,
        };
        for job in jobs {
            let id = job.id.clone();
            self.ask_or(
                BrowserCall::Take { id },
                window,
                cx,
                move |this, _, window, cx| this.start_job(job, window, cx),
                |_, _, _, _| (),
            );
        }
    }

    fn start_job(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let Job { id, thread, on, work } = job;
        if let Work::Open { url } = &work {
            if self.shown(&thread).is_none() && !self.add_leaf(&thread, window, cx) {
                self.end_job(id, failed("This window cannot show web pages"), window, cx);
                return;
            }
            let here = self.here.read(cx);
            if here.thread_id() == Some(&thread) && here.tab.is_none() {
                self.wish(Wish::Panel(ID), cx);
            }
            if let Some(leaf) = self.shown(&thread) {
                leaf.web.load(url);
            }
        }
        let Some(leaf) = self.shown(&thread) else {
            self.end_job(id, failed("No page is open. Use browser_open first"), window, cx);
            return;
        };
        if on.is_some() && on != site(&leaf.web.seen().url) {
            let why = "The page went to another site meanwhile. Look at it again";
            self.end_job(id, failed(why), window, cx);
            return;
        }
        let (tell, hear) = tokio::sync::oneshot::channel();
        match &work {
            Work::Back => leaf.web.back(),
            Work::Reload => leaf.web.reload(),
            _ => {}
        }
        if let Some(script) = work.script() {
            leaf.web.run(&script, move |said| drop(tell.send(Ok(Did::said(said)))));
        } else if work == Work::Picture {
            leaf.web.picture(Shot::Whole, move |png| drop(tell.send(Err(png))));
        } else {
            tell.send(Ok(Did::default())).ok();
        }
        let (page, awake) = (leaf.id, Awake::new("An agent uses the browser"));
        cx.spawn_in(window, async move |this, cx| {
            let mut did = match hear.await {
                Ok(Ok(did)) => did,
                Ok(Err(Some(png))) => Self::send_picture(&this, png, cx).await,
                _ => failed("The page gave no picture"),
            };
            if work.moves() {
                Self::settle(&this, page, cx).await;
            }
            this.update_in(cx, |this, window, cx| {
                if let Some(leaf) = this.leaf_mut(page) {
                    did.url = leaf.web.seen().url;
                }
                this.end_job(id, did, window, cx);
            })
            .ok();
            drop(awake);
        })
        .detach();
    }

    async fn settle(this: &WeakEntity<Self>, page: u64, cx: &mut AsyncWindowContext) {
        let until = Instant::now() + LOADS;
        cx.background_executor().timer(SETTLES).await;
        loop {
            let loading = this.update(cx, |this, _| {
                let leaf = this.leaf_mut(page);
                leaf.is_some_and(|l| l.web.seen().loading)
            });
            if !loading.unwrap_or(false) || Instant::now() > until {
                return;
            }
            cx.background_executor().timer(LOOKS).await;
        }
    }

    async fn send_picture(this: &WeakEntity<Self>, png: Vec<u8>, cx: &mut AsyncWindowContext) -> Did {
        let session = this.update(cx, |this, cx| this.here.read(cx).session.clone());
        let Ok(Some(session)) = session else {
            return failed("The app lost the service");
        };
        match session.upload("Page.png", png).await {
            Ok(upload) => Did {
                upload: Some(upload),
                ..Did::default()
            },
            Err(why) => failed(&why.to_string()),
        }
    }

    fn end_job(&self, id: String, did: Did, window: &Window, cx: &Context<Self>) {
        self.ask_or(
            BrowserCall::Did { id, did },
            window,
            cx,
            |_, _, _, _| (),
            |_, _, _, _| (),
        );
    }
}
