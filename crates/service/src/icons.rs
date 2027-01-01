use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::panic::catch_unwind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use resvg::tiny_skia::{ColorU8, FilterQuality, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};
use resvg::usvg::roxmltree::{Attribute, Document, Node, ParsingOptions};
use resvg::usvg::{ImageHrefResolver, Options, Tree};
use serde::{Deserialize, Serialize};
use shed_client::Calls as _;
use shed_ui_core::Emblem;
use shed_ui_core::aim::unescaped;
use shed_ui_core::applet::unfold;
use shed_ui_core::sketch::fold;

use crate::auth::hash;
use crate::db::Db;
use crate::hub::Hub;
use crate::{Error, now};

const KEPT: &str = "icons";
const LIMIT: usize = 128 << 10;
const NODES: u32 = 2_000;
const PATIENCE: Duration = Duration::from_secs(10);
const DAY: u64 = 24 * 60 * 60;
const HOUR: u64 = 60 * 60;
const ICON_PX: u16 = 84;
const WIDEST: u32 = 1_024;
const SVG: &str = "http://www.w3.org/2000/svg";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const INK: [u8; 3] = [0x1b, 0x1b, 0x1b];
const CHALK: [u8; 3] = [0xf2, 0xf2, 0xf2];
const ALLOWED_SVG_ELEMENTS: [&str; 15] = [
    "svg",
    "g",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "defs",
    "linearGradient",
    "radialGradient",
    "stop",
    "title",
    "desc",
];
const BLOCKED_ATTRIBUTES: [&str; 6] = ["href", "mask", "clip-path", "filter", "marker", "stroke-dasharray"];
const DEEPEST: usize = 32;
static READING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct CachedIcon {
    from: String,
    at: u64,
    emblem: Option<Emblem>,
}

impl CachedIcon {
    fn is_due(&self, from: &str, now: u64) -> bool {
        let rest = if self.emblem.is_some() { DAY } else { HOUR };
        if from.starts_with("data:") {
            return false;
        }
        !from.starts_with("https://") || now >= self.at.saturating_add(rest)
    }
}

pub struct Icons(BTreeMap<String, CachedIcon>);

impl Icons {
    /// The icon of an agent, once it was drawn from where shed says it is.
    pub fn of(&self, agent: &str, from: Option<&str>) -> Option<Emblem> {
        let from = versioned_source_hash(from?);
        self.0.get(agent).filter(|d| d.from == from)?.emblem.clone()
    }
}

fn versioned_source_hash(from: &str) -> String {
    hash(&format!("1 {from}"))
}

/// The icons as they were drawn last. What cannot be read is drawn again.
pub fn kept(db: &Db) -> Icons {
    Icons(db.get(KEPT).ok().flatten().unwrap_or_default())
}

impl Hub {
    /// Draw the icons that shed names and that are new, changed or a day old. One that cannot be had now stays as it was.
    pub fn draw_icons(&self) -> Result<(), Error> {
        let named = |icon: Option<String>| icon.filter(|i| !i.is_empty());
        let agents = self.shed().agents()?.into_iter();
        let named: BTreeMap<String, String> = agents.filter_map(|a| Some((a.id, named(a.icon)?))).collect();
        let before = self::kept(&self.world().db).0;
        let mut kept = before.clone();
        kept.retain(|id, _| named.contains_key(id));
        for (id, from) in named {
            let (now, key) = (now(), versioned_source_hash(&from));
            let was = kept.get(&id).filter(|d| d.from == key);
            if was.is_some_and(|d| !d.is_due(&from, now)) {
                continue;
            }
            let new = fetch(&from).and_then(|bytes| catch_unwind(|| draw_for_both_themes(&bytes)).ok().flatten());
            let emblem = new.or_else(|| was.and_then(|d| d.emblem.clone()));
            let at = if from.starts_with("https://") { now } else { 0 };
            kept.insert(id, CachedIcon { from: key, at, emblem });
        }
        if kept == before {
            return Ok(());
        }
        self.world().db.set(KEPT, &kept)?;
        self.refresh_agents()
    }
}

fn fetch(from: &str) -> Option<Vec<u8>> {
    if let Some(inside) = from.strip_prefix("data:") {
        let (kind, held) = inside.split_once(',')?;
        let held = Some(held).filter(|h| h.len() <= LIMIT * 2)?;
        let bytes = if kind.ends_with(";base64") {
            unfold(held)?
        } else {
            unescaped(held).into_bytes()
        };
        return read_with_limits(bytes.as_slice());
    }
    if from.starts_with("https://") {
        let client = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .timeout(PATIENCE);
        let answer = client.build().ok()?.get(from).send().ok()?;
        return read_with_limits(Some(answer).filter(|a| a.status().is_success())?);
    }
    let path = from.strip_prefix("file://").map_or_else(|| from.to_owned(), unescaped);
    let path = Path::new(&path);
    let path = path.is_absolute().then(|| path.to_owned())?;
    in_time(&READING, PATIENCE, move || {
        let file = path.metadata().ok()?.is_file();
        read_with_limits(File::open(file.then_some(path)?).ok()?)
    })
}

fn in_time(
    reading: &'static AtomicBool,
    patience: Duration,
    read: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
) -> Option<Vec<u8>> {
    if reading.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (tell, told) = channel();
    std::thread::spawn(move || {
        let bytes = read();
        reading.store(false, Ordering::Release);
        tell.send(bytes).ok();
    });
    told.recv_timeout(patience).ok().flatten()
}

fn read_with_limits(from: impl Read) -> Option<Vec<u8>> {
    let start = Instant::now();
    read_until(from, || start.elapsed())
}

fn read_until(mut from: impl Read, elapsed: impl Fn() -> Duration) -> Option<Vec<u8>> {
    let (mut bytes, mut part) = (Vec::new(), [0; 8 << 10]);
    loop {
        let read = from.read(&mut part).ok()?;
        bytes.extend_from_slice(part.get(..read)?);
        if bytes.len() > LIMIT || elapsed() > PATIENCE {
            return None;
        }
        if read == 0 {
            return Some(bytes);
        }
    }
}

fn draw_for_both_themes(bytes: &[u8]) -> Option<Emblem> {
    let map = if bytes.starts_with(PNG) {
        raster(bytes)?
    } else {
        vector(bytes)?
    };
    if map.pixels().iter().all(|p| p.alpha() == 0) {
        return None;
    }
    let packed = |map: &Pixmap| Some(fold(&map.encode_png().ok()?));
    let Some([red, green, blue]) = single_solid_color(&map) else {
        return Some(Emblem {
            day: packed(&map)?,
            night: None,
        });
    };
    let own = [red, green, blue];
    let grey = red.max(green).max(blue) - red.min(green).min(blue) <= 16;
    let on = |ground, other| {
        if grey || wcag_contrast_ratio(own, ground) < 3. {
            inked(&map, other)
        } else {
            map.clone()
        }
    };
    let (day, night) = (packed(&on(CHALK, INK))?, packed(&on(INK, CHALK))?);
    Some(Emblem {
        night: Some(night).filter(|n| *n != day),
        day,
    })
}

fn vector(bytes: &[u8]) -> Option<Pixmap> {
    let options = ParsingOptions {
        nodes_limit: NODES,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(std::str::from_utf8(bytes).ok()?, options).ok()?;
    if !uses_only_plain_shapes(&doc) {
        return None;
    }
    let options = Options {
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    };
    let tree = Tree::from_xmltree(&doc, &options).ok()?;
    let mut map = Pixmap::new(ICON_PX.into(), ICON_PX.into())?;
    resvg::render(&tree, fit(tree.size().width(), tree.size().height()), &mut map.as_mut());
    Some(map)
}

fn uses_only_plain_shapes(doc: &Document<'_>) -> bool {
    let root = doc.root_element();
    root.has_tag_name((SVG, "svg"))
        && doc.descendants().filter(Node::is_element).all(|node| {
            let name = node.tag_name();
            let drawn = name.namespace().is_none_or(|n| n == SVG);
            (!drawn || ALLOWED_SVG_ELEMENTS.contains(&name.name()))
                && (name.name() != "svg" || node == root)
                && name.name() != "style"
                && node.ancestors().count() <= DEEPEST
                && node.attributes().all(|a| is_plain(&a))
        })
}

fn is_plain(given: &Attribute<'_, '_>) -> bool {
    let value = given.value().to_lowercase();
    let mut links = value.split("url(").skip(1);
    let inside = links.all(|l| l.trim_start_matches([' ', '\'', '"']).starts_with('#'));
    let may = |name: &str, value: &str| value.trim() == "none" || !BLOCKED_ATTRIBUTES.iter().any(|r| name.contains(r));
    if given.name() != "style" {
        return inside && may(given.name(), &value);
    }
    let odd = ["/*", "\\", "{", "}", "@"].iter().any(|w| value.contains(w));
    let mut rules = value.split(';').map(|l| l.split_once(':').unwrap_or((l, "")));
    inside && !odd && rules.all(|(name, value)| may(name, value) && !value.contains(':'))
}

fn raster(bytes: &[u8]) -> Option<Pixmap> {
    let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if side(16)?.max(side(20)?) > WIDEST {
        return None;
    }
    let mut map = Pixmap::decode_png(bytes).ok()?;
    while map.width().max(map.height()) > u32::from(ICON_PX) * 2 {
        let half = (map.width().div_ceil(2), map.height().div_ceil(2));
        map = laid(&map, half, Transform::from_scale(0.5, 0.5))?;
    }
    let (wide, high) = (u16::try_from(map.width()).ok()?, u16::try_from(map.height()).ok()?);
    laid(&map, (ICON_PX.into(), ICON_PX.into()), fit(wide.into(), high.into()))
}

fn laid(from: &Pixmap, (wide, high): (u32, u32), by: Transform) -> Option<Pixmap> {
    let mut to = Pixmap::new(wide, high)?;
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    to.draw_pixmap(0, 0, from.as_ref(), &paint, by, None);
    Some(to)
}

fn fit(wide: f32, high: f32) -> Transform {
    let side = f32::from(ICON_PX);
    let by = side / wide.max(high);
    Transform::from_scale(by, by).post_translate(wide.mul_add(-by, side) / 2., high.mul_add(-by, side) / 2.)
}

fn wcag_contrast_ratio(one: [u8; 3], other: [u8; 3]) -> f32 {
    let light = |color: [u8; 3]| {
        let [red, green, blue] = color.map(|c| (f32::from(c) / 255.).powf(2.2));
        0.2126f32.mul_add(red, 0.7152f32.mul_add(green, 0.0722 * blue)) + 0.05
    };
    let (one, other) = (light(one), light(other));
    one.max(other) / one.min(other)
}

fn single_solid_color(map: &Pixmap) -> Option<[u8; 3]> {
    let solid = map.pixels().iter().filter(|p| p.alpha() > 127);
    let mut all = solid
        .map(PremultipliedColorU8::demultiply)
        .map(|c| [c.red(), c.green(), c.blue()]);
    let first = all.next().unwrap_or(INK);
    let near = |color: [u8; 3]| first.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 24);
    all.all(near).then_some(first)
}

fn inked(map: &Pixmap, [red, green, blue]: [u8; 3]) -> Pixmap {
    let mut out = map.clone();
    for pixel in out.pixels_mut() {
        *pixel = ColorU8::from_rgba(red, green, blue, pixel.alpha()).premultiply();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(inside: &str) -> String {
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 8\">{inside}</svg>")
    }

    fn drawn(inside: &str) -> Option<Emblem> {
        draw_for_both_themes(svg(inside).as_bytes())
    }

    #[test]
    fn a_grey_icon_is_dark_on_light_and_light_on_dark_and_a_coloured_one_stays() {
        let grey = drawn("<path fill=\"currentColor\" d=\"M0 0h16v8H0z\"/>").unwrap();
        let ink = |packed: &str| {
            let map = Pixmap::decode_png(&unfold(packed).unwrap()).unwrap();
            assert_eq!((map.width(), map.height()), (84, 84));
            assert_eq!(map.pixel(42, 5).unwrap().alpha(), 0);
            map.pixel(42, 42).unwrap().red()
        };
        assert_eq!((ink(grey.on(false)), ink(grey.on(true))), (0x1b, 0xf2));
        let red = drawn("<path fill=\"#e03020\" d=\"M0 0h16v8H0z\"/>").unwrap();
        assert_eq!((red.night.as_deref(), ink(red.on(true))), (None, 0xe0));
        let again = draw_for_both_themes(&unfold(&red.day).unwrap()).unwrap();
        assert_eq!(ink(again.on(true)), 0xe0);
    }

    #[test]
    fn what_could_run_load_or_is_no_picture_is_refused() {
        let shape = "<path d=\"M0 0h9v8H0z\"/>";
        assert!(drawn(shape).is_some());
        for bad in [
            "<script>alert(1)</script>",
            "<image href=\"https://example.com/a.png\"/>",
            "<image href=\"/etc/hosts\"/>",
            "<foreignObject/>",
            "<g id=\"a\"/><use href=\"#a\"/>",
            "<a href=\"https://example.com\"/>",
            "<g fill=\"url(https://example.com/a.svg#b)\"/>",
            "<text>Hello</text>",
            "<g style=\"fill:url(https://example.com/a.svg#b)\"/>",
        ] {
            assert_eq!(drawn(&format!("{shape}{bad}")), None, "{bad}");
        }
        assert_eq!(drawn(""), None);
        assert_eq!(drawn(&"<g/>".repeat(3_000)), None);
        assert_eq!(draw_for_both_themes(b"<html><body>Not found</body></html>"), None);
        assert_eq!(draw_for_both_themes(b"\x89PNG\r\n\x1a\n and nothing"), None);
    }

    fn is_taken(whole: &str) -> bool {
        uses_only_plain_shapes(&Document::parse(whole).unwrap())
    }

    #[test]
    fn what_could_repeat_itself_is_refused_before_it_is_drawn() {
        let shape = "<path d='M0 0h9v8H0z'/>";
        assert!(is_taken(&svg(shape)));
        for name in ["mask", "clip-path", "filter", "marker", "marker-mid"] {
            for by in ["url(#a)", "inherit"] {
                assert!(!is_taken(&svg(&format!("<g {name}='{by}'>{shape}</g>"))), "{name} {by}");
                assert!(
                    !is_taken(&svg(&format!("<g style='fill:red; {name} : {by}'>{shape}</g>"))),
                    "{name} {by}"
                );
            }
        }
        let parts = [
            "mask", "clipPath", "pattern", "marker", "filter", "use", "symbol", "style", "svg", "text",
        ];
        for part in parts {
            assert!(!is_taken(&svg(&format!("{shape}<{part}/>"))), "{part}");
            let bare = format!("<s:svg xmlns:s='{SVG}'>{shape}<{part}/></s:svg>");
            assert!(!is_taken(&bare), "{part}");
        }
        for bad in [
            "<linearGradient id='b' href='#c'/>",
            "<linearGradient id='b' xmlns:x='http://www.w3.org/1999/xlink' x:href='#c'/>",
            "<path stroke-dasharray='.001'/>",
            "<path style='stroke-dasharray:.001'/>",
            "<path style='a:b/*;*/mask:url(#a)'/>",
            "<x:style xmlns:x='urn:x'>a,a{x:1;x:1}</x:style>",
        ] {
            assert!(!is_taken(&svg(bad)), "{bad}");
        }
        assert!(is_taken(&svg(
            "<path style='stroke-dasharray:none;marker:none;fill:url(#a)'/>"
        )));
        assert!(!is_taken(&svg(&format!("{}{}", "<g>".repeat(40), "</g>".repeat(40)))));
    }

    #[test]
    fn a_gradient_is_drawn() {
        let stops = "<stop stop-color='red'/><stop offset='1' stop-color='blue'/>";
        let shape = "<path fill='url(#a)' d='M0 0h16v8H0z'/>";
        let own = drawn(&format!(
            "<defs><linearGradient id='a'>{stops}</linearGradient></defs>{shape}"
        ));
        assert_eq!(own.unwrap().night, None);
    }

    #[test]
    fn one_dark_or_light_colour_changes_only_where_it_cannot_be_seen() {
        let own = |color: &str| drawn(&format!("<path fill=\"{color}\" d=\"M0 0h16v8H0z\"/>")).unwrap();
        let middle = |packed: &str| {
            let map = Pixmap::decode_png(&unfold(packed).unwrap()).unwrap();
            let color = map.pixel(42, 42).unwrap();
            [color.red(), color.green(), color.blue()]
        };
        let (navy, lemon) = (own("#101060"), own("#ffff80"));
        assert_eq!(own("#ff0000").night, None);
        assert_eq!(
            (middle(navy.on(false)), middle(navy.on(true))),
            ([0x10, 0x10, 0x60], CHALK)
        );
        assert_eq!(
            (middle(lemon.on(false)), middle(lemon.on(true))),
            (INK, [0xff, 0xff, 0x80])
        );
        let both = "<path fill='#101060' d='M0 0h8v8H0z'/><path fill='#ffff80' d='M8 0h8v8H8z'/>";
        assert_eq!(drawn(both).unwrap().night, None);
    }

    #[test]
    fn a_source_that_never_ends_is_left_in_time() {
        let limit = u64::try_from(LIMIT).unwrap();
        let mut slow = std::io::repeat(0).take(limit);
        assert_eq!(read_until(&mut slow, || PATIENCE + Duration::from_secs(1)), None);
        assert!(slow.limit() > 0);
        let large = std::io::repeat(0).take(limit + 1);
        assert_eq!(read_until(large, || Duration::ZERO), None);
    }

    #[test]
    fn a_file_that_hangs_holds_nothing_up() {
        static HANGING: AtomicBool = AtomicBool::new(false);
        let (go, waits) = channel::<()>();
        let hangs = move || waits.recv().is_err().then(Vec::new);
        assert_eq!(in_time(&HANGING, Duration::ZERO, hangs), None);
        assert_eq!(in_time(&HANGING, PATIENCE, || Some(vec![1])), None);
        drop(go);
        while HANGING.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        assert_eq!(in_time(&HANGING, PATIENCE, || Some(vec![1])), Some(vec![1]));
    }

    #[test]
    fn only_https_a_named_file_or_the_text_itself_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.svg");
        std::fs::write(&file, "one").unwrap();
        let path = file.to_str().unwrap();
        assert_eq!(fetch(path).as_deref(), Some(&b"one"[..]));
        assert_eq!(fetch(&format!("file://{path}")).as_deref(), Some(&b"one"[..]));
        assert_eq!(fetch("data:image/svg+xml,%3Csvg%3E").as_deref(), Some(&b"<svg>"[..]));
        assert_eq!(
            fetch("data:image/svg+xml;base64,PHN2Zz4=").as_deref(),
            Some(&b"<svg>"[..])
        );
        for bad in [
            "http://127.0.0.1:9/a.svg",
            "a.svg",
            "../a.svg",
            dir.path().to_str().unwrap(),
        ] {
            assert_eq!(fetch(bad), None, "{bad}");
        }
        std::fs::write(&file, vec![b' '; 130 << 10]).unwrap();
        assert_eq!(fetch(path), None);
    }

    #[test]
    fn an_address_is_asked_again_after_a_day_or_an_hour_when_it_failed() {
        let had = CachedIcon {
            at: 100,
            emblem: Some(Emblem::default()),
            ..CachedIcon::default()
        };
        let failed = CachedIcon {
            at: 100,
            ..CachedIcon::default()
        };
        let due = |d: &CachedIcon, now| d.is_due("https://example.com/a.svg", now);
        assert_eq!((due(&had, 100 + HOUR), due(&had, 100 + DAY)), (false, true));
        assert_eq!((due(&failed, 99 + HOUR), due(&failed, 100 + HOUR)), (false, true));
        assert!(!failed.is_due("data:,x", DAY) && had.is_due("/a.svg", 100));
    }
}
