use std::sync::LazyLock;

static SAID: LazyLock<Vec<&str>> = LazyLock::new(|| include_str!("said.txt").lines().collect());
const GAP: &str = "…";
const NESTED: usize = 4;

/// A line of the log or the error of a thread, said with nothing but the sentences of `said.txt`. No word of the line itself goes further, so nothing private does.
pub fn plain(line: &str) -> String {
    say(line, NESTED)
}

fn say(line: &str, deep: usize) -> String {
    let line = line.trim().trim_end_matches('.');
    let known = SAID.iter().filter_map(|said| Some((said, rest(said, line)?)));
    let Some((said, left)) = known.max_by_key(|(said, _)| (!said.starts_with(GAP), said.len())) else {
        return GAP.to_owned();
    };
    match said.strip_suffix(GAP).filter(|head| head.ends_with(": ") && deep > 0) {
        Some(head) => format!("{head}{}", say(left, deep - 1)),
        None => (*said).to_owned(),
    }
}

fn rest<'a>(said: &str, line: &'a str) -> Option<&'a str> {
    let Some((first, more)) = said.split_once(GAP) else {
        return (said == line).then_some("");
    };
    let mut left = line.strip_prefix(first)?;
    let (between, last) = more.rsplit_once(GAP).map_or((None, more), |(b, l)| (Some(b), l));
    for part in between.into_iter().flat_map(|b| b.split(GAP)) {
        left = left.split_once(part)?.1;
    }
    left.strip_suffix(last)
}

/// The number of a version, when it is nothing but one. An address has more parts.
pub fn version(text: &str) -> Option<&str> {
    let part = |p: &str| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    let fits = text.split('.').count() <= 3 && text.split('.').all(part);
    fits.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sentences_of_the_list_are_said() {
        for (line, left) in [
            ("thread: That thread is gone", "thread: That thread is gone"),
            (
                "A thread failed: The agent took too long.",
                "A thread failed: The agent took too long",
            ),
            (
                "A thread failed: The agent stopped: paint the fence",
                "A thread failed: The agent stopped: …",
            ),
            (
                "git: The branch plan of Studio is in use elsewhere",
                "git: The branch … of … is in use elsewhere",
            ),
            (
                "No copy of the files in acme was kept: write /home/anna/x: No space left on device (os error 28)",
                "No copy of the files in … was kept: …No space left on device…",
            ),
            ("page: Please delete the old files", "page: …"),
            (
                "Low on memory: 3% is free. Agents may be slow or be ended",
                "Low on memory: …% is free. Agents may be slow or be ended",
            ),
            (
                "Almost out of disk space: 4.0 GB left where threads and worktrees are kept",
                "Almost out of disk space: … left where threads and worktrees are kept",
            ),
            ("No longer: Git does not work here", "No longer: Git does not work here"),
            ("Please delete the old files", "…"),
            ("API key: open", "…"),
            ("thread: token: access", "thread: …"),
            ("page: password is example", "page: …"),
            (
                "terminal: /home/person/my open files/plan.txt is missing",
                "terminal: …",
            ),
            ("page: sk-ant-abcdefghij0123456789 was refused", "page: …"),
            ("Anna: That thread is gone", "…"),
            ("", "…"),
        ] {
            assert_eq!(plain(line), left, "{line}");
        }
        assert_eq!(plain(&"thread: ".repeat(9)).matches("thread").count(), NESTED + 1);
    }

    #[test]
    fn every_sentence_of_the_list_says_itself_and_is_there_once() {
        let mut all = SAID.clone();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), SAID.len());
        for said in SAID.iter() {
            assert!(rest(said, said).is_some(), "{said}");
            assert_eq!(said.trim().trim_end_matches('.'), *said);
        }
    }

    #[test]
    fn a_version_is_only_numbers_and_no_address() {
        for yes in ["0.12.3", "27", "1.0"] {
            assert_eq!(version(yes), Some(yes));
        }
        for no in ["", "anna", "1.0-anna", ".1", "1.2.3.4", "192.0.2.1", "123456"] {
            assert_eq!(version(no), None);
        }
    }
}
