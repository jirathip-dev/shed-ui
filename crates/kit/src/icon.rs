use gpui::{Hsla, Styled as _, Svg, px, svg};

/// The app's icons, drawn on a 24-point grid with one stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Mark,
    Sidebar,
    Search,
    Plus,
    Minus,
    Folder,
    Compose,
    Close,
    Check,
    Down,
    Right,
    Up,
    Stop,
    Branch,
    Tree,
    Terminal,
    File,
    Diff,
    Gear,
    Alert,
    Copy,
    Trash,
    Pin,
    Archive,
    More,
    Pull,
    Lock,
    Unlock,
    Phone,
    Refresh,
    Spark,
    Edit,
    Clock,
    Filter,
    Panel,
    Info,
    Back,
    Chart,
    Chat,
    Flow,
    Issue,
    Key,
    Machine,
    Person,
    Clip,
    Out,
    Bell,
    Keys,
    Moon,
    Eye,
    Play,
    Split,
    Image,
    Undo,
    Home,
    Power,
    Redo,
    Globe,
    Target,
    Mic,
    Speaker,
    Pause,
    Stash,
    Window,
    Ask,
    Fail,
    Done,
    Code,
    Tested,
    Book,
    Sliders,
    Star,
    Hexagon,
    Binoculars,
}

const BRANCH: &str = "M6 8.5v7M6 15.5c0-4 12-2 12-7M8.5 6a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M8.5 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M20.5 6a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0";
const GEAR: &str = "M10.4 5.6L10.7 3.1L13.3 3.1L13.6 5.6L15.4 6.4L17.3 4.8L19.2 6.7L17.6 8.6L18.4 10.4L20.9 10.7L20.9 13.3L18.4 13.6L17.6 15.4L19.2 17.3L17.3 19.2L15.4 17.6L13.6 18.4L13.3 20.9L10.7 20.9L10.4 18.4L8.6 17.6L6.7 19.2L4.8 17.3L6.4 15.4L5.6 13.6L3.1 13.3L3.1 10.7L5.6 10.4L6.4 8.6L4.8 6.7L6.7 4.8L8.6 6.4zM14.8 12a2.8 2.8 0 1 1-5.6 0 2.8 2.8 0 1 1 5.6 0";
const PULL: &str = "M6 8.500v7M18 15.500V9q0-3-3-3h-3m2.500-2.500L12 6l2.500 2.500M8.500 6a2.500 2.500 0 1 1-5 0 2.500 2.500 0 1 1 5 0M8.500 18a2.500 2.500 0 1 1-5 0 2.500 2.500 0 1 1 5 0M20.500 18a2.500 2.500 0 1 1-5 0 2.500 2.500 0 1 1 5 0";
const CLIP: &str = "M19.500 11.500l-7.800 7.800a4.600 4.600 0 0 1-6.500-6.500l8-8a3 3 0 0 1 4.300 4.300l-8 8a1.500 1.500 0 0 1-2.100-2.100l7.200-7.200";
const GLOBE: &str =
    "M20.500 12a8.500 8.500 0 1 1-17 0 8.500 8.500 0 1 1 17 0M3.500 12h17M12 3.500c-5 5-5 12 0 17 5-5 5-12 0-17";

const fn rest(icon: Icon) -> &'static str {
    match icon {
        Icon::Speaker => {
            "M4 9.500v5h3.500L12 18.500v-13L7.500 9.500zM15.500 9a4.500 4.500 0 0 1 0 6M18 6.500a8 8 0 0 1 0 11"
        }
        Icon::Minus => "M5 12h14",
        Icon::Pause => "M8.500 5v14M15.500 5v14",
        Icon::Stash => "M4 13.500V20h16v-6.500M4 13.500h5l1.500 2.500h3l1.500-2.500h5M12 3.500v8m-3-3 3 3 3-3",
        Icon::Window => "M9 4h11v9H9zM15 16.500V20H4V9.500h2",
        Icon::Home => "M4 11.500 12 4.500l8 7M6 10v10h12V10",
        Icon::Ask => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7.500V13M12 16.300v.1",
        Icon::Fail => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M9 9l6 6M15 9l-6 6",
        Icon::Done => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12.300l2.800 2.800L16 9.500",
        Icon::Code => "M8 7l-5 5 5 5M16 7l5 5-5 5M13.500 5l-3 14",
        Icon::Tested => "M5 4.500h14v16H5zM9 4.500V3h6v1.500M8.500 12.500l2.500 2.500 4.500-5",
        Icon::Book => {
            "M12 6.500C10 5 7 4.500 4 5v13c3-.5 6 0 8 1.500 2-1.500 5-2 8-1.500V5c-3-.5-6 0-8 1.500zM12 6.500v13"
        }
        Icon::Sliders => {
            "M4 7h10M18 7h2M4 17h2M10 17h10M18 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M10 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0"
        }
        Icon::Star => "M12 4l1.800 5.200L19 11l-5.200 1.800L12 18l-1.800-5.200L5 11l5.200-1.800z",
        Icon::Hexagon => "M12 4l7 4v8l-7 4-7-4V8zM14.500 12a2.500 2.500 0 1 1-5 0 2.500 2.500 0 1 1 5 0",
        Icon::Binoculars => {
            "M10.500 16.500a3.500 3.500 0 1 1-7 0 3.500 3.500 0 1 1 7 0M20.500 16.500a3.500 3.500 0 1 1-7 0 3.500 3.500 0 1 1 7 0M3.700 15.500 6 6h4.500v10.500M20.300 15.500 18 6h-4.500v10.500M10.500 11h3"
        }
        Icon::Power => "M12 3.500v8M7 6.500a7.500 7.500 0 1 0 10 0",
        Icon::Redo => "m16 5 4 4-4 4M20 9H10a5.500 5.500 0 0 0 0 11h5",
        _ => "M9 6.500a3 3 0 0 1 6 0v5a3 3 0 0 1-6 0zM5.500 11.500a6.500 6.500 0 0 0 13 0M12 18v3",
    }
}

const fn path(icon: Icon) -> &'static str {
    match icon {
        Icon::Mark => "M3 11 12 4l9 7M5.5 9.5V20h13V9.5M9 20v-6h6v6",
        Icon::Sidebar => "M4 4h16v16H4zM9.5 4v16",
        Icon::Panel => "M4 4h16v16H4zM14.5 4v16",
        Icon::Search => "m20 20-4.5-4.5M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0",
        Icon::Plus => "M12 5v14M5 12h14",
        Icon::Folder => "M3 6.5h6.5l2 2.5H21v10H3z",
        Icon::Compose => "M12 4H5v15h15v-7M10 14l1-4 8-7 2.5 2.5-7.5 8z",
        Icon::Close => "m6 6 12 12M18 6 6 18",
        Icon::Check => "m5 12.5 4.5 4.5L19 7",
        Icon::Down => "m6 9.5 6 6 6-6",
        Icon::Right => "m9.5 6 6 6-6 6",
        Icon::Up => "M12 19V5m-6 6 6-6 6 6",
        Icon::Stop => "M7 7h10v10H7z",
        Icon::Branch => BRANCH,
        Icon::Tree => "M5 4v14h6M5 9h6M12 6.5h8v5h-8zM12 15.5h8v5h-8z",
        Icon::Terminal => "M3 5h18v14H3zM7 9.5l3 2.5-3 2.5M12.5 15H17",
        Icon::File => "M6 3h8l4 4.5V21H6zM14 3v5h4",
        Icon::Diff => "M12 5v8M8 9h8M8 18h8",
        Icon::Gear => GEAR,
        Icon::Alert => "M12 4 2.5 20h19zM12 10v4.5m0 2.5v.2",
        Icon::Info => "M20.5 12a8.5 8.5 0 1 1-17 0 8.5 8.5 0 1 1 17 0M12 11v5m0-8.2V8",
        Icon::Copy => "M9 9h11v11H9zM15 9V4H4v11h5",
        Icon::Trash => "M4 6.5h16M9 6V3.5h6V6M6 6.5 7 21h10l1-14.5M10 11v6m4-6v6",
        Icon::Pin => "M9 3.5h6l-1 6 3.5 3.5h-11L10 9.500zM12 13v7.500",
        Icon::Archive => "M3.500 4.500h17v4h-17zM5 8.500V20h14V8.500M9.500 12.500h5",
        Icon::More => "M5.500 12v.1M12 12v.1M18.500 12v.1",
        Icon::Pull => PULL,
        Icon::Lock => "M5 11h14v9.500H5zM8 11V8a4 4 0 0 1 8 0v3",
        Icon::Unlock => "M5 11h14v9.500H5zM8 11V7.500a4 4 0 0 1 7.700-1.500",
        Icon::Phone => "M7 2.500h10v19H7zM11 18.500h2",
        Icon::Refresh => "M19.500 12a7.500 7.500 0 1 1-2.200-5.300L20 9.500M20 4v5.500h-5.500",
        Icon::Spark => "M12 3v6m0 6v6M3 12h6m6 0h6M6.500 6.500l3 3m5 5 3 3m0-11-3 3m-5 5-3 3",
        Icon::Edit => "M4 20l1-5L16.500 3.500l4 4L9 19zM14 6l4 4",
        Icon::Clock => "M20.500 12a8.500 8.500 0 1 1-17 0 8.500 8.500 0 1 1 17 0M12 7v5.500l3.500 2",
        Icon::Filter => "M4 6.500h16M7 12h10m-7 5.500h4",
        Icon::Back => "m14.500 6-6 6 6 6",
        Icon::Chart => "M4 20h16M7 20v-7M12 20V5M17 20v-10",
        Icon::Chat => "M4 5h16v11H11l-4.500 4V16H4z",
        Icon::Flow => "M4 4h6v6H4zM14 14h6v6h-6zM7 10v7h7",
        Icon::Issue => "M20.500 12a8.500 8.500 0 1 1-17 0 8.500 8.500 0 1 1 17 0M13 12a1 1 0 1 1-2 0 1 1 0 1 1 2 0",
        Icon::Key => "M12 14.500a4.500 4.500 0 1 1-9 0 4.500 4.500 0 1 1 9 0M10.700 11.300 19 3M16 6l3 3",
        Icon::Machine => "M3 4.500h18v11.500H3zM8.500 20h7M12 16v4",
        Icon::Person => "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4.500 20.500q.5-6 7.500-6t7.500 6",
        Icon::Clip => CLIP,
        Icon::Out => "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6",
        Icon::Bell => "M6 16.500V10.500a6 6 0 0 1 12 0v6l1.500 1.500h-15zM10 20.500h4",
        Icon::Keys => "M3 6h18v12H3zM7 10h.1M10.500 10h.1M14 10h.1M17.500 10h.1M8 14h8",
        Icon::Moon => "M20 14.500A8.500 8.500 0 1 1 9.500 4a7 7 0 0 0 10.500 10.500",
        Icon::Eye => {
            "M2.500 12s3.500-6.500 9.500-6.500S21.500 12 21.500 12s-3.500 6.500-9.500 6.500S2.500 12 2.500 12M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
        }
        Icon::Play => "M7 4.500v15l12-7.500z",
        Icon::Split => "M4 4h16v16H4zM4 12h16",
        Icon::Image => "M4 4h16v16H4zM4 16l4.500-4.500L13 16l3-3 4 4M15.500 8.500h.1",
        Icon::Globe => GLOBE,
        Icon::Target => "M18 12a6 6 0 1 1-12 0 6 6 0 1 1 12 0M12 2.500v5M12 16.500v5M2.500 12h5M16.500 12h5",
        Icon::Undo => "M8 5 4 9l4 4M4 9h10a5.500 5.500 0 0 1 0 11H9",
        _ => rest(icon),
    }
}

/// An icon in `color`, `size` points square.
#[must_use]
pub fn icon(icon: Icon, size: f32, color: Hsla) -> Svg {
    let width = if icon == Icon::More { "3" } else { "1.7" };
    let data = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='#000' stroke-width='{width}' \
         stroke-linecap='round' stroke-linejoin='round'><path d='{}'/></svg>",
        path(icon)
    );
    svg().data(data.as_bytes()).size(px(size)).flex_none().text_color(color)
}
