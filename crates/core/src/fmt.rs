/// A short age such as `now`, `7m`, `2h` or `3d`.
#[must_use]
pub fn ago(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => "now".to_owned(),
        60..3_600 => format!("{}m", secs / 60),
        3_600..86_400 => format!("{}h", secs / 3_600),
        86_400..604_800 => format!("{}d", secs / 86_400),
        _ => format!("{}w", secs / 604_800),
    }
}

/// An age inside a sentence, such as `just now` or `7m ago`.
#[must_use]
pub fn since(now: u64, then: u64) -> String {
    match ago(now, then).as_str() {
        "now" => "just now".to_owned(),
        age => format!("{age} ago"),
    }
}

/// A running time such as `20s`, `2m 14s` or `1h 3m`.
#[must_use]
pub fn duration(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3_600 => format!("{}m {}s", secs / 60, secs % 60),
        3_600..172_800 => format!("{}h {}m", secs / 3_600, secs % 3_600 / 60),
        _ => format!("{}d {}h", secs / 86_400, secs % 86_400 / 3_600),
    }
}

/// The name of a tool an agent used, without how an MCP server's tools are spelled.
#[must_use]
pub fn tool(name: &str) -> String {
    let parts = name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__"));
    parts.map_or_else(
        || name.to_owned(),
        |(server, tool)| format!("{server}: {}", tool.replace('_', " ")),
    )
}

/// A large number such as `950`, `12.3k` or `4.0M`.
#[must_use]
pub fn count(n: u64) -> String {
    let short = |unit: u64, name: &str| {
        let tenths = n / (unit / 10);
        format!("{}.{}{name}", tenths / 10, tenths % 10)
    };
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => short(1_000, "k"),
        1_000_000..1_000_000_000 => short(1_000_000, "M"),
        _ => short(1_000_000_000, "B"),
    }
}

/// A size such as `512 KB` or `1.4 GB`.
#[must_use]
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1_000)),
        1_000_000..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ => format!("{}.{} GB", bytes / 1_000_000_000, bytes / 100_000_000 % 10),
    }
}

/// The file name in what an upload answered.
#[must_use]
pub fn upload_name(upload: &str) -> &str {
    upload.rsplit('/').next().unwrap_or(upload)
}

/// Whether a file name has one of these endings.
#[must_use]
pub fn ends_in(name: &str, kinds: &[&str]) -> bool {
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    kinds.contains(&kind.to_lowercase().as_str())
}

/// Whether a file is shown as a picture.
#[must_use]
pub fn is_picture(name: &str) -> bool {
    ends_in(name, &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"])
}

/// Whether a file is shown as a video.
#[must_use]
pub fn is_video(name: &str) -> bool {
    ends_in(name, &["mov", "mp4", "m4v", "webm", "mkv", "avi"])
}

/// The largest file a message can carry.
pub const UPLOAD_LIMIT: usize = 50 << 20;

/// Why a file is too large to go with a message.
#[must_use]
pub fn too_large(name: &str, bytes: u64) -> Option<String> {
    let fits = usize::try_from(bytes).is_ok_and(|bytes| bytes <= UPLOAD_LIMIT);
    (!fits).then(|| {
        format!(
            "{name} is too large: {}. A message can take files of up to {} MB",
            size(bytes),
            UPLOAD_LIMIT >> 20
        )
    })
}

/// Whether a file is shown as a written document.
#[must_use]
pub fn is_prose(name: &str) -> bool {
    ends_in(name, &["md", "markdown", "mdx"])
}

/// The two letters a project's badge shows.
#[must_use]
pub fn monogram(name: &str) -> String {
    let mut words = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let first = words.next().unwrap_or("?");
    let letters: String = match words.next() {
        Some(second) => first.chars().take(1).chain(second.chars().take(1)).collect(),
        None => first.chars().take(2).collect(),
    };
    letters.to_uppercase()
}

/// A steady number for `name` below `count`, used to pick its colour.
#[must_use]
pub fn tint(name: &str, count: u32) -> u32 {
    let sum = name.bytes().fold(5_381_u32, |h, b| h.wrapping_mul(33) ^ u32::from(b));
    sum.checked_rem(count).unwrap_or(0)
}

/// An agent's short name, from the id shed gives it.
#[must_use]
pub fn agent_name(id: &str) -> String {
    let name = id.trim_end_matches("-acp");
    let mut chars = name.chars();
    chars.next().map_or_default(|c| c.to_uppercase().chain(chars).collect())
}

/// Who works in a thread: its model when that is known, else its agent.
#[must_use]
pub fn worker(thread: &crate::Thread, agents: &[crate::Agent]) -> String {
    let models = agents.iter().filter(|a| a.id == thread.agent).flat_map(|a| &a.models);
    let own = |m: &&crate::Named| m.id != "default" && Some(&m.id) == thread.model.as_ref();
    models
        .into_iter()
        .find(own)
        .map_or_else(|| agent_name(&thread.agent), |m| m.name.clone())
}

/// A thread's title until it is renamed: the first line of its first prompt.
#[must_use]
pub fn title_from(prompt: &str) -> String {
    let prompt: String = crate::mention::said(prompt).into_iter().map(|s| s.text).collect();
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("New thread");
    if line.chars().count() <= 60 {
        return line.to_owned();
    }
    let cut: String = line.chars().take(59).collect();
    let end = cut.rfind(' ').filter(|&i| i > 30).unwrap_or(cut.len());
    format!("{}…", cut.get(..end).unwrap_or(&cut))
}

/// What stands for the project of a thread that has none.
pub const NO_PROJECT: &str = "No project";

/// What to call the folder of a thread that has no project.
#[must_use]
pub fn folder_name(path: &str) -> &str {
    let mut parts = path.rsplit('/');
    match (parts.next(), parts.next()) {
        (Some("") | None, _) | (_, Some("scratch")) => NO_PROJECT,
        (Some(name), _) => name,
    }
}

/// A branch-safe form of `text`.
#[must_use]
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if out.len() >= 40 {
            break;
        }
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "thread".to_owned()
    } else {
        out.to_owned()
    }
}

/// Text as a quote that an answer can follow.
#[must_use]
pub fn quoted(text: &str) -> String {
    let lines: Vec<String> = text
        .trim()
        .lines()
        .map(|l| format!("> {l}").trim_end().to_owned())
        .collect();
    format!("{}\n\n", lines.join("\n"))
}

/// A text as one line of plain words, at most `most` characters long.
#[must_use]
pub fn plain(text: &str, most: usize) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let kept: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !(c.is_control() || turns(*c)))
        .collect();
    let line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_of_an_agent_becomes_one_plain_line() {
        assert_eq!(plain(" All\n\t**fine** \u{202e}now\u{0} ", 40), "All **fine** now");
        assert_eq!(plain("abcdef ghi", 8), "abcdef…");
    }

    #[test]
    fn a_file_is_known_by_its_ending() {
        assert!(is_picture("a/Shot.PNG") && !is_picture("notes.txt") && !is_picture("png"));
        assert!(is_prose("README.md") && !is_prose("md"));
        assert!(is_video("Video 1.MOV") && !is_video("mov") && !is_video("a.png"));
    }

    #[test]
    fn a_file_over_the_limit_is_told_with_its_size() {
        assert_eq!(too_large("a.mov", 50 << 20), None);
        assert_eq!(
            too_large("a.mov", 180_000_000).unwrap(),
            "a.mov is too large: 180 MB. A message can take files of up to 50 MB"
        );
    }

    #[test]
    fn a_folder_of_its_own_is_no_project() {
        assert_eq!(folder_name("/home/me/app"), "app");
        assert_eq!(folder_name("/data/scratch/2030-01-01-try-1a2b"), "No project");
        assert_eq!([folder_name(""), folder_name("/")], ["No project"; 2]);
    }

    #[test]
    fn ages_and_durations_are_short() {
        assert_eq!(ago(100, 90), "now");
        assert_eq!(ago(10_000, 2_800), "2h");
        assert_eq!(ago(5, 90), "now");
        assert_eq!(duration(134), "2m 14s");
        assert_eq!(duration(3_780), "1h 3m");
        assert_eq!(tool("mcp__shed-ui__task_save"), "shed-ui: task save");
        assert_eq!(tool("Edit"), "Edit");
        assert_eq!(duration(326_040), "3d 18h");
        assert_eq!([count(950), count(12_345), count(4_000_000)], ["950", "12.3k", "4.0M"]);
        assert_eq!(
            [size(1), size(5_300_000), size(1_450_000_000)],
            ["1 KB", "5 MB", "1.4 GB"]
        );
    }

    #[test]
    fn names_become_badges_titles_and_branches() {
        assert_eq!(monogram("harbor-api"), "HA");
        assert_eq!(monogram("dotfiles"), "DO");
        assert_eq!(monogram(""), "?");
        assert_eq!(slug("Fix the *cart* total!"), "fix-the-cart-total");
        assert_eq!(slug("แก้ไข"), "thread");
        assert_eq!(title_from("\n  hello \nmore"), "hello");
        assert!(title_from(&"word ".repeat(40)).chars().count() <= 60);
    }

    #[test]
    fn agents_read_as_names() {
        assert_eq!(agent_name("claude-acp"), "Claude");
        assert_eq!(agent_name("copilot-365"), "Copilot-365");
        assert_eq!(agent_name(""), "");
    }

    #[test]
    fn a_quote_marks_every_line() {
        assert_eq!(quoted("one\n\ntwo\n"), "> one\n>\n> two\n\n");
    }
}
