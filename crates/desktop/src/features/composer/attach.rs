use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardEntry, Context, Div, Image, ImageFormat, ImageSource, ObjectFit, PathPromptOptions, Stateful,
    Window, div, img, px,
};
use shed_ui_core::fmt::{is_picture, too_large};
use shed_ui_core::mention::pasted_name;
use shed_ui_kit::{Icon, Kind, Theme, button, icon, icon_button, spinner};

use super::desk::file_drafts;
use super::drafts::Sent;
use super::{Begun, Composer};
use crate::base::here::{News, fresh};
use crate::base::part::Asks;
use crate::base::uploads::picture;

const LATE: &str = "It did not get there before the app was closed";
const GONE: &str = "It is not there any more";

type Bytes = Arc<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync>;

/// A file that goes with the next prompt.
#[derive(Clone)]
pub struct Attached {
    id: u64,
    pub name: String,
    /// What the service calls it, once it is there.
    pub upload: Option<String>,
    picture: Option<ImageSource>,
    bytes: Option<Bytes>,
    path: Option<PathBuf>,
    trouble: Option<String>,
}

impl Sent for Attached {
    fn id(&self) -> u64 {
        self.id
    }

    fn waits(&self) -> bool {
        self.upload.is_none() && self.trouble.is_none()
    }

    fn arrive(&mut self, name: &str) {
        self.upload = Some(name.to_owned());
        self.bytes = None;
    }

    fn fail(&mut self, why: &str) {
        self.trouble = Some(why.to_owned());
    }
}

impl Attached {
    /// A file the service already has.
    pub fn known(id: u64, name: String, upload: String) -> Self {
        Self {
            id,
            name,
            picture: picture(&upload).map(Into::into),
            upload: Some(upload),
            bytes: None,
            path: None,
            trouble: None,
        }
    }

    /// A file that did not get to the service before the app ended.
    pub fn lost(id: u64, name: String, path: &str) -> Self {
        let path = Some(PathBuf::from(path)).filter(|path| path.is_file());
        let own = path.clone();
        Self {
            id,
            picture: path.clone().filter(|_| is_picture(&name)).map(Into::into),
            name,
            upload: None,
            bytes: own.map(|own| -> Bytes { Arc::new(move || read(&own)) }),
            trouble: Some(if path.is_some() { LATE } else { GONE }.to_owned()),
            path,
        }
    }

    pub(crate) fn owed(&self) -> Option<(String, String)> {
        let path = || self.path.as_ref().map_or_default(|p| p.display().to_string());
        self.upload.is_none().then(|| (self.name.clone(), path()))
    }

    const fn is_away(&self) -> bool {
        self.trouble.is_some() && self.bytes.is_none()
    }

    pub(crate) const fn is_there(&self) -> bool {
        self.upload.is_some()
    }
}

const fn ending(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Svg => "svg",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
        ImageFormat::Ico => "ico",
        ImageFormat::Pnm => "pnm",
        ImageFormat::Png => "png",
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let about = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => GONE.to_owned(),
        _ => e.to_string(),
    })?;
    too_large(&name, about.len()).map_or_else(|| std::fs::read(path).map_err(|e| e.to_string()), Err)
}

impl Composer {
    fn attach(
        &mut self,
        name: String,
        path: Option<PathBuf>,
        picture: Option<ImageSource>,
        bytes: impl Fn() -> Result<Vec<u8>, String> + Send + Sync + 'static,
        cx: &mut Context<Self>,
    ) {
        let (id, bytes): (u64, Bytes) = (fresh(), Arc::new(bytes));
        self.attached.push(Attached {
            id,
            name: name.clone(),
            upload: None,
            picture,
            bytes: Some(Arc::clone(&bytes)),
            path,
            trouble: None,
        });
        self.write_down(cx);
        self.upload(id, name, bytes, cx);
    }

    fn upload(&self, id: u64, name: String, bytes: Bytes, cx: &mut Context<Self>) {
        let session = self.here.read(cx).session.clone();
        cx.notify();
        let sending = cx.background_executor().spawn(async move {
            let session = session.ok_or("The service is not running yet")?;
            session.upload(&name, bytes()?).await.map_err(|e| e.to_string())
        });
        cx.spawn(async move |_, cx| {
            let sent = sending.await;
            cx.update(|cx| {
                cx.default_global::<Begun>().done(id, sent);
                file_drafts(cx);
            });
        })
        .detach();
    }

    fn try_again(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(file) = self.attached.iter_mut().find(|a| a.id == id) else {
            return;
        };
        let Some(bytes) = file.bytes.clone() else { return };
        (file.id, file.trouble) = (fresh(), None);
        let (id, name) = (file.id, file.name.clone());
        self.upload(id, name, bytes, cx);
    }

    pub(super) fn unready(&self) -> Option<&'static str> {
        if self.attached.iter().any(|a| a.trouble.is_some()) {
            return Some("A file did not get there. Try it again, or remove it");
        }
        let waits = self.attached.iter().any(Sent::waits);
        waits.then_some("Wait until the attachments are ready")
    }

    pub(super) fn attach_paths(&mut self, paths: &[PathBuf], window: &Window, cx: &mut Context<Self>) {
        if !self.writes(cx) {
            return;
        }
        let (folders, files): (Vec<_>, Vec<_>) = paths.iter().partition(|p| p.is_dir());
        for folder in folders {
            self.put_words(&format!("`{}`", folder.display()), cx);
        }
        for path in files {
            let name = path
                .file_name()
                .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
            let shown = is_picture(&name).then(|| path.clone().into());
            let own = path.clone();
            self.attach(name, Some(path.clone()), shown, move || read(&own), cx);
        }
        Self::focus_later(window, cx);
    }

    pub(super) fn attach_kept(&mut self, name: &str, upload: &str, cx: &mut Context<Self>) {
        let file = Attached::known(fresh(), name.to_owned(), upload.to_owned());
        self.attached.push(file);
        self.write_down(cx);
        cx.notify();
    }

    fn focus_later(window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            this.update_in(cx, |this, window, cx| this.focus(window, cx)).ok();
        })
        .detach();
    }

    pub(super) fn attach_clipboard(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let files: Vec<PathBuf> = item
            .entries()
            .iter()
            .filter_map(|e| match e {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                _ => None,
            })
            .flatten()
            .collect();
        if !files.is_empty() {
            self.attach_paths(&files, window, cx);
            return;
        }
        for entry in item.entries() {
            if let (ClipboardEntry::String(text), 1) = (entry, item.entries().len()) {
                let taken: Vec<String> = self.attached.iter().map(|a| a.name.clone()).collect();
                let name = pasted_name(&taken);
                let bytes = text.text().replace("\r\n", "\n").into_bytes();
                self.attach(name, None, None, move || Ok(bytes.clone()), cx);
            }
            if let ClipboardEntry::Image(image) = entry {
                let name = format!("Pasted picture.{}", ending(image.format));
                let image: Arc<Image> = Arc::new(image.clone());
                let bytes = Arc::clone(&image);
                self.attach(name, None, Some(image.into()), move || Ok(bytes.bytes.clone()), cx);
            }
        }
    }

    pub(super) fn attach_png(&mut self, name: &str, png: Vec<u8>, window: &Window, cx: &mut Context<Self>) {
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, png.clone()));
        self.attach(name.to_owned(), None, Some(image.into()), move || Ok(png.clone()), cx);
        Self::focus_later(window, cx);
    }

    pub(super) fn pick_files(&self, window: &Window, cx: &mut Context<Self>) {
        if !self.writes(cx) {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                this.update_in(cx, |this, window, cx| this.attach_paths(&paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn face(file: &Attached, cx: &Context<Self>) -> AnyElement {
        match &file.picture {
            Some(picture) => img(picture.clone())
                .size(px(34.))
                .rounded(px(6.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => icon(Icon::File, 15., Theme::of(cx).muted).into_any_element(),
        }
    }

    fn chip(file: &Attached, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let id = file.id;
        let upload = file.upload.clone();
        div()
            .id(("attached", id))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .max_w(px(240.))
            .h(px(42.))
            .pl(px(if file.picture.is_some() { 4. } else { 10. }))
            .pr(px(4.))
            .rounded(px(10.))
            .border_1()
            .border_color(if file.trouble.is_some() { t.bad } else { t.border })
            .bg(t.hover)
            .text_size(px(12.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(upload) = &upload {
                    this.tell_all(News::Look(upload.clone()), cx);
                }
            }))
            .child(Self::face(file, cx))
            .child(div().min_w_0().truncate().child(file.name.clone()))
            .when(file.waits(), |s| s.child(spinner(format!("upload-{id}"), t.info, cx)))
            .when(file.is_away(), |s| {
                s.child(
                    div()
                        .flex_none()
                        .px(px(4.))
                        .text_color(t.bad)
                        .child("Not there any more"),
                )
            })
            .when(file.trouble.is_some() && !file.is_away(), |s| {
                let again = button(("again", id), "Try again", Kind::Ghost, cx)
                    .h(px(24.))
                    .px(px(7.));
                s.child(again.on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.try_again(id, cx);
                })))
            })
            .child(
                icon_button(("detach", id), Icon::Close, "Remove", cx)
                    .size(px(22.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.attached.retain(|a| a.id != id);
                        this.write_down(cx);
                        cx.notify();
                    })),
            )
    }

    pub(super) fn attached_view(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.attached.is_empty() {
            return None;
        }
        let chips = self.attached.iter().map(|file| Self::chip(file, cx));
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .px(px(12.))
                .pt(px(12.))
                .children(chips),
        )
    }
}
