use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    ClipboardEntry, Context, Image, ImageFormat, ImageSource, ObjectFit, PathPromptOptions, Window, div, img, px,
};
use shed_ui_core::fmt::is_picture;
use shed_ui_core::mention::pasted_name;
use shed_ui_kit::{Icon, Theme, icon, icon_button, spinner};

use super::{Composer, Drafts};
use crate::base::here::{News, fresh};
use crate::base::part::Asks;
use crate::base::uploads::picture;

const LIMIT: u64 = 50 << 20;

/// A file that goes with the next prompt.
#[derive(Clone)]
pub struct Attached {
    id: u64,
    pub name: String,
    /// What the service calls it, once it is there.
    pub upload: Option<String>,
    picture: Option<ImageSource>,
}

impl Attached {
    /// A file the service already has.
    pub fn known(id: u64, name: String, upload: String) -> Self {
        Self {
            id,
            name,
            picture: picture(&upload).map(Into::into),
            upload: Some(upload),
        }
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
    let about = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if about.len() > LIMIT {
        return Err("That file is larger than 50 MB".into());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

impl Composer {
    fn attach(
        &mut self,
        name: String,
        picture: Option<ImageSource>,
        bytes: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.here.read(cx).session.clone() else {
            return;
        };
        let id = fresh();
        self.attached.push(Attached {
            id,
            name: name.clone(),
            upload: None,
            picture,
        });
        cx.notify();
        let sending = cx.background_executor().spawn(async move {
            let bytes = bytes()?;
            session.upload(&name, bytes).await.map_err(|e| e.to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let sent = sending.await;
            this.update(cx, |this, cx| {
                match sent {
                    Ok(upload) => {
                        let kept = cx
                            .default_global::<Drafts>()
                            .0
                            .values_mut()
                            .flat_map(|(_, files)| files);
                        if let Some(file) = this.attached.iter_mut().chain(kept).find(|a| a.id == id) {
                            file.upload = Some(upload);
                        }
                    }
                    Err(why) => {
                        this.attached.retain(|a| a.id != id);
                        this.notice(why, true, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn attach_paths(&mut self, paths: &[PathBuf], window: &Window, cx: &mut Context<Self>) {
        if self.on_page(cx) {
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
            let path = path.clone();
            self.attach(name, shown, move || read(&path), window, cx);
        }
        Self::focus_later(window, cx);
    }

    pub(super) fn attach_kept(&mut self, name: &str, upload: &str, cx: &mut Context<Self>) {
        self.attached.push(Attached {
            id: fresh(),
            name: name.to_owned(),
            upload: Some(upload.to_owned()),
            picture: None,
        });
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
                self.attach(name, None, move || Ok(bytes), window, cx);
            }
            if let ClipboardEntry::Image(image) = entry {
                let name = format!("Pasted picture.{}", ending(image.format));
                let image: Arc<Image> = Arc::new(image.clone());
                let bytes = Arc::clone(&image);
                self.attach(name, Some(image.into()), move || Ok(bytes.bytes.clone()), window, cx);
            }
        }
    }

    pub(super) fn attach_png(&mut self, name: &str, png: Vec<u8>, window: &Window, cx: &mut Context<Self>) {
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, png.clone()));
        self.attach(name.to_owned(), Some(image.into()), move || Ok(png), window, cx);
        Self::focus_later(window, cx);
    }

    pub(super) fn pick_files(&self, window: &Window, cx: &mut Context<Self>) {
        if self.on_page(cx) {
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

    pub(super) fn attached_view(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        if self.attached.is_empty() {
            return None;
        }
        let chips = self.attached.iter().map(|file| {
            let id = file.id;
            let face = match &file.picture {
                Some(picture) => img(picture.clone())
                    .size(px(34.))
                    .rounded(px(6.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => icon(Icon::File, 15., t.muted).into_any_element(),
            };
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
                .border_color(t.border)
                .bg(t.hover)
                .text_size(px(12.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(upload) = &upload {
                        this.tell_all(News::Look(upload.clone()), cx);
                    }
                }))
                .child(face)
                .child(div().min_w_0().truncate().child(file.name.clone()))
                .when(file.upload.is_none(), |s| {
                    s.child(spinner(format!("upload-{id}"), t.info, cx))
                })
                .child(
                    icon_button(("detach", id), Icon::Close, "Remove", cx)
                        .size(px(22.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.attached.retain(|a| a.id != id);
                            cx.notify();
                        })),
                )
        });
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
