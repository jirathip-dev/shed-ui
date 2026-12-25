use std::time::{Duration, Instant};

use gpui::{Context, Window};
use shed_ui_core::film::{Shot, film};
use shed_ui_core::web::{TRACE, UNTRACE};
use shed_ui_web::Shot as Take;

use super::Browser;
use crate::base::here::News;
use crate::base::part::Asks;

const PACE: Duration = Duration::from_millis(200);
const LONGEST: Duration = Duration::from_mins(2);
const LARGEST: usize = 24 << 20;
const WIDTH: f64 = 480.;

/// A recording of one page.
pub struct Film {
    pub leaf: u64,
    shots: Vec<Shot>,
    begun: Instant,
    last: Instant,
    bytes: usize,
}

impl Film {
    fn new(leaf: u64) -> Self {
        let now = Instant::now();
        Self {
            leaf,
            shots: Vec::new(),
            begun: now,
            last: now,
            bytes: 0,
        }
    }

    fn add(&mut self, png: Vec<u8>, after: Duration) {
        let after = u16::try_from(after.as_millis()).unwrap_or(u16::MAX);
        if let Some((same, stands)) = self.shots.last_mut() {
            *stands = stands.saturating_add(after);
            if *same == png {
                return;
            }
        }
        self.bytes += png.len();
        self.shots.push((png, 0));
    }

    fn full(&self) -> bool {
        self.begun.elapsed() > LONGEST || self.bytes > LARGEST
    }
}

impl Browser {
    pub(super) fn record(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.film.is_some() {
            self.end_film(window, cx);
            return;
        }
        let Some(leaf) = self.leaf(cx) else { return };
        self.film = Some(Film::new(leaf.id));
        Self::roll(window, cx);
        cx.notify();
    }

    fn roll(window: &Window, cx: &Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(PACE).await;
                match this.update_in(cx, Self::shoot) {
                    Ok(true) => {}
                    _ => return,
                }
            }
        })
        .detach();
    }

    fn shoot(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(film) = &self.film else { return false };
        let Some(leaf) = self.leaves.iter().find(|l| l.id == film.leaf) else {
            self.film = None;
            return false;
        };
        if film.full() {
            self.end_film(window, cx);
            return false;
        }
        let this = cx.weak_entity();
        let mut cx = window.to_async(cx);
        leaf.web.run(TRACE, |_| ());
        leaf.web.picture(Take::Small(WIDTH), move |png| {
            this.update_in(&mut cx, |this, _, _| {
                if let (Some(film), Some(png)) = (&mut this.film, png) {
                    let after = film.last.elapsed();
                    film.last = Instant::now();
                    film.add(png, after);
                }
            })
            .ok();
        });
        true
    }

    fn end_film(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(taken) = self.film.take() else { return };
        if let Some(leaf) = self.leaf_mut(taken.leaf) {
            leaf.web.run(UNTRACE, |_| ());
        }
        let mut shots = taken.shots;
        if let Some((_, stands)) = shots.last_mut() {
            *stands = 1000;
        }
        let made = cx.background_executor().spawn(async move { film(&shots) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            this.update_in(cx, |this, _, cx| match made {
                Some(png) => this.tell_all(News::Picture("Recording.png".into(), png), cx),
                None => this.notice("Nothing was recorded", true, cx),
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_stands_still_takes_one_picture() {
        let mut film = Film::new(1);
        let pace = Duration::from_millis(200);
        for png in [1, 1, 2, 2, 2, 1] {
            film.add(vec![png], pace);
        }
        let stands: Vec<u16> = film.shots.iter().map(|(_, stands)| *stands).collect();
        assert_eq!(stands, [400, 600, 0]);
        let seen: Vec<u8> = film.shots.iter().filter_map(|(png, _)| png.first().copied()).collect();
        assert_eq!((seen, film.bytes), (vec![1, 2, 1], 3));
    }
}
