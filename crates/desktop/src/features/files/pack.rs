use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::prelude::*;
use gpui::{AnyElement, Context, Window, div, px, uniform_list};
use shed_ui_core::fmt::upload_name;
use shed_ui_core::pack;
use shed_ui_kit::Theme;

use super::peek::Peek;
use crate::base::part::Asks;

const NAMES: usize = 5_000;

pub(super) struct Taken {
    pub(super) pack: PathBuf,
    pub(super) file: PathBuf,
}

impl Drop for Taken {
    fn drop(&mut self) {
        if let Some(folder) = self.file.parent() {
            std::fs::remove_dir_all(folder).ok();
        }
    }
}

pub(super) fn names(path: &Path) -> Result<Vec<String>, String> {
    let told = Command::new("/usr/bin/tar").arg("-tf").arg(path).output();
    let told = told.map_err(|e| e.to_string())?;
    if !told.status.success() {
        return Err("This archive cannot be opened here".into());
    }
    let text = String::from_utf8_lossy(&told.stdout);
    let mut names: Vec<String> = text.lines().take(NAMES).map(str::to_owned).collect();
    if text.lines().nth(NAMES).is_some() {
        names.push("and more".into());
    }
    Ok(names)
}

fn take(pack: &Path, name: &str) -> Result<Taken, String> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let own = format!(
        "shed-ui-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    );
    let folder = std::env::temp_dir().join(own);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let taken = Taken {
        pack: pack.to_owned(),
        file: folder.join(upload_name(name)),
    };
    let out = std::fs::File::create(&taken.file).map_err(|e| e.to_string())?;
    let done = Command::new("/usr/bin/tar")
        .arg("-xOf")
        .arg(pack)
        .args(["--", &pack::exact(name)])
        .stdout(out)
        .stderr(Stdio::null())
        .status();
    match done {
        Ok(code) if code.success() => Ok(taken),
        _ => Err("This file cannot be read from the archive".into()),
    }
}

impl Peek {
    fn open_inside(&self, name: String, window: &Window, cx: &Context<Self>) {
        let pack = self.path().to_owned();
        let work = cx.background_executor().spawn(async move { take(&pack, &name) });
        cx.spawn_in(window, async move |this, cx| {
            let taken = work.await;
            this.update_in(cx, |this, window, cx| match taken {
                Ok(taken) => Self::taken(&this.here().clone(), taken, window, cx),
                Err(why) => this.notice(why, true, cx),
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn packed(names: &Rc<Vec<String>>, cx: &Context<Self>) -> AnyElement {
        let (names, count) = (Rc::clone(names), names.len());
        let shown = cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            let t = Theme::of(cx);
            let from = range.start;
            let shown = names.get(range).unwrap_or_default().iter().enumerate();
            shown
                .map(|(i, name)| {
                    let file = !name.ends_with('/') && from + i < NAMES;
                    let wanted = name.clone();
                    div()
                        .id(("packed", from + i))
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(26.))
                        .px(px(14.))
                        .whitespace_nowrap()
                        .when(!file, |s| s.text_color(t.faint))
                        .when(file, |s| {
                            s.cursor_pointer().hover(move |s| s.bg(t.hover)).on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.open_inside(wanted.clone(), window, cx);
                                },
                            ))
                        })
                        .child(name.clone())
                })
                .collect()
        });
        uniform_list("peek-pack", count, shown)
            .size_full()
            .py(px(6.))
            .text_size(px(13.))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_shows_the_names_inside_and_gives_one_file() {
        let folder = std::env::temp_dir().join(format!("shed-ui-pack-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("in")).unwrap();
        std::fs::write(folder.join("in/a[1].txt"), "hello").unwrap();
        let pack = folder.join("a.tgz");
        let mut tar = Command::new("/usr/bin/tar");
        let made = tar.arg("-czf").arg(&pack).arg("-C").arg(&folder).arg("in").status();
        assert!(made.unwrap().success());
        assert_eq!(names(&pack).unwrap(), ["in/", "in/a[1].txt"]);
        assert!(names(&folder.join("in/a[1].txt")).is_err());
        let taken = take(&pack, "in/a[1].txt").unwrap();
        assert_eq!(std::fs::read_to_string(&taken.file).unwrap(), "hello");
        let file = taken.file.clone();
        drop(taken);
        assert!(!file.exists() && take(&pack, "in/none").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
