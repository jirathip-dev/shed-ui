use shed_ui_core::diff::{self, File, Line};
use shed_ui_core::{Action, Patch, Remark};

/// A changed file of a [`Patch`], with what was said on it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FileRuns {
    pub path: String,
    pub note: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub seen: bool,
    pub stale: bool,
    pub runs: Vec<LineRun>,
}

/// Lines up to one that something was said on, and what.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct LineRun {
    pub lines: Vec<Line>,
    pub marks: Vec<Remark>,
}

fn runs(path: &str, lines: Vec<Line>, all: &[Remark]) -> Vec<LineRun> {
    let mut out = Vec::new();
    let mut run = LineRun::default();
    for line in lines {
        let here = all.iter().filter(|m| m.is_on(path, &line));
        run.marks = here.cloned().collect();
        run.lines.push(line);
        if !run.marks.is_empty() {
            out.push(std::mem::take(&mut run));
        }
    }
    if !run.lines.is_empty() {
        out.push(run);
    }
    out
}

pub fn leaves(patch: &Patch) -> Vec<FileRuns> {
    let leaf = |file: File| FileRuns {
        seen: patch.seen.contains(&file.path),
        stale: patch.stale.contains(&file.path),
        runs: runs(&file.path, file.lines, &patch.marks),
        path: file.path,
        note: file.note,
        additions: file.additions,
        deletions: file.deletions,
    };
    diff::parse(&patch.text).into_iter().map(leaf).collect()
}

/// What pressing a line does.
#[uniffi::export]
#[must_use]
pub fn action_on_line(action: Action, path: &str, line: &Line) -> Action {
    action.on_line(path, line)
}

/// What a file's own button does.
#[uniffi::export]
#[must_use]
pub fn action_on_file(action: Action, path: &str) -> Action {
    action.on_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_cut_after_what_was_said() {
        let mark = Remark {
            path: "a".into(),
            line: 1,
            old: true,
            ..Remark::default()
        };
        let patch = Patch {
            text: "diff --git a/a b/a\n@@ -1 +1 @@\n-old\n+new\n".into(),
            marks: vec![mark],
            seen: vec!["a".into()],
            ..Patch::default()
        };
        let found = leaves(&patch);
        let cut: Vec<_> = found[0].runs.iter().map(|p| (p.lines.len(), p.marks.len())).collect();
        assert_eq!((found[0].seen, cut), (true, vec![(2, 1), (1, 0)]));
    }
}
