use crate::fmt::{ends_in, is_picture, is_prose};

const TABLES: &[&str] = &["csv", "tsv"];
const PAGES: &[&str] = &["html", "htm", "webm", "ogg", "ogv", "oga", "opus"];
const PAPERS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "pages", "numbers", "key", "epub",
    "mp4", "mov", "m4v", "mp3", "m4a", "wav", "aac", "flac", "aiff", "heic", "heif", "tif", "tiff", "ico", "icns",
    "psd", "ttf", "otf", "woff", "usdz",
];
const PACKS: &[&str] = &["zip", "tar", "tgz", "gz", "xz", "bz2", "7z", "jar"];

/// How a file is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Picture,
    Prose,
    Table,
    Page,
    Paper,
    Pack,
    Code,
}

impl Face {
    /// How a file with this name is shown.
    #[must_use]
    pub fn of(name: &str) -> Self {
        let is = |kinds| ends_in(name, kinds);
        match name {
            _ if is_picture(name) => Self::Picture,
            _ if is_prose(name) => Self::Prose,
            _ if is(TABLES) => Self::Table,
            _ if is(PAGES) => Self::Page,
            _ if is(PAPERS) => Self::Paper,
            _ if is(PACKS) => Self::Pack,
            _ => Self::Code,
        }
    }
}

/// Whether a file with this name holds text that can be read and changed.
#[must_use]
pub fn is_text(name: &str) -> bool {
    match Face::of(name) {
        Face::Prose | Face::Table | Face::Code => true,
        Face::Page => ends_in(name, &["html", "htm"]),
        Face::Picture | Face::Paper | Face::Pack => false,
    }
}

/// The cells of a table that is kept as text. Every row is as long as the longest one.
#[must_use]
pub fn cells(name: &str, text: &str) -> Vec<Vec<String>> {
    let head = text.lines().next().unwrap_or_default();
    let more = |a: char, b: char| head.matches(a).count() > head.matches(b).count();
    let mark = match () {
        () if ends_in(name, &["tsv"]) => '\t',
        () if more(';', ',') => ';',
        () => ',',
    };
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            '\r' if !quoted && chars.peek() == Some(&'\n') => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c if c == mark && !quoted => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    let wide = rows.iter().map(Vec::len).max().unwrap_or_default();
    for row in &mut rows {
        row.resize(wide, String::new());
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_how_a_file_is_shown() {
        let faces = [
            ("a/shot.PNG", Face::Picture, false),
            ("README.md", Face::Prose, true),
            ("data.csv", Face::Table, true),
            ("index.html", Face::Page, true),
            ("talk.webm", Face::Page, false),
            ("Letter.PDF", Face::Paper, false),
            ("code.zip", Face::Pack, false),
            ("Makefile", Face::Code, true),
        ];
        for (name, face, text) in faces {
            assert_eq!((Face::of(name), is_text(name)), (face, text), "{name}");
        }
    }

    #[test]
    fn a_table_keeps_marks_and_lines_inside_quotes() {
        let rows = cells("a.csv", "\u{feff}name,says\r\nAda,\"one, \"\"two\"\"\nthree\"\nBo\n");
        assert_eq!(rows, [["name", "says"], ["Ada", "one, \"two\"\nthree"], ["Bo", ""]]);
        assert_eq!(cells("a.tsv", "a,b\tc"), [["a,b", "c"]]);
        assert_eq!(cells("a.csv", "a;b;c\n1,5;2;3"), [["a", "b", "c"], ["1,5", "2", "3"]]);
        assert_eq!(cells("a.csv", "\n"), [[""]]);
    }
}
