const RUNNERS: [&str; 4] = ["npm", "pnpm", "yarn", "bun"];
const WORDS: [&str; 7] = ["test", "tests", "check", "checks", "lint", "clippy", "typecheck"];
const WRAPS: [&str; 8] = ["env", "time", "timeout", "nice", "nohup", "exec", "command", "sudo"];
const TWO: [(&str, &str); 4] = [("uv", "run"), ("poetry", "run"), ("python", "-m"), ("python3", "-m")];
const SHELLS: [&str; 4] = ["bash", "sh", "zsh", "fish"];
const DEEP: usize = 3;

fn cut(command: &str) -> Vec<Vec<String>> {
    let mut all: Vec<Vec<String>> = vec![Vec::new()];
    let (mut word, mut open) = (String::new(), false);
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();
    let mut end = |word: &mut String, open: &mut bool, next: bool| {
        if !word.is_empty() || *open {
            let word = std::mem::take(word);
            if let Some(last) = all.last_mut() {
                last.push(word);
            }
        }
        *open = false;
        if next {
            all.push(Vec::new());
        }
    };
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (Some('\''), _) => word.push(c),
            (_, '\\') => word.extend(chars.next().filter(|c| *c != '\n')),
            (None, '\'' | '"') => (quote, open) = (Some(c), true),
            (None, '<') if chars.next_if_eq(&'<').is_some() && chars.peek() != Some(&'<') => break,
            (None, ';' | '&' | '|' | '\n' | '(' | ')') => end(&mut word, &mut open, true),
            (None, _) if c.is_whitespace() => end(&mut word, &mut open, false),
            _ => word.push(c),
        }
    }
    end(&mut word, &mut open, false);
    all
}

fn sets(word: &str) -> bool {
    let name = word.split_once('=').map_or("", |(name, _)| name);
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn bare(words: &[String]) -> &[String] {
    let (mut left, mut wrapped) = (words, false);
    while let Some((first, rest)) = left.split_first() {
        let next = rest.first().map_or("", String::as_str);
        let option = wrapped && first.starts_with(|c: char| c == '-' || c.is_ascii_digit());
        let wraps = WRAPS.contains(&first.as_str());
        wrapped |= wraps;
        if TWO.contains(&(first, next)) {
            left = rest.get(1..).unwrap_or_default();
        } else if wraps || option || sets(first) {
            left = rest;
        } else {
            return left;
        }
    }
    left
}

fn is_check(word: &str) -> bool {
    word.split([':', '-', '_', '.']).any(|part| WORDS.contains(&part))
}

fn target<'a>(words: &'a [String], valued: &[&str]) -> Option<&'a str> {
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if valued.contains(&word.as_str()) {
            words.next();
        } else if !word.starts_with(['-', '+']) && !sets(word) {
            return Some(word);
        }
    }
    None
}

fn script(words: &[String]) -> Option<&str> {
    let valued = [
        "--filter",
        "-F",
        "--prefix",
        "-C",
        "--cwd",
        "--dir",
        "-w",
        "--workspace",
    ];
    let first = target(words, &valued)?;
    let after = |word: &str| words.iter().position(|w| w == word).map_or(0, |at| at + 1);
    match first {
        "run" | "run-script" => target(words.get(after(first)..)?, &valued),
        "workspace" => script(words.get(after(first) + 1..)?),
        _ => Some(first),
    }
}

fn known(words: &[String]) -> bool {
    let Some((program, rest)) = words.split_first() else {
        return false;
    };
    let name = program.rsplit('/').next().unwrap_or(program);
    match name {
        "pytest" => true,
        "cargo" => target(rest, &[]).is_some_and(|w| WORDS.contains(&w) || w == "nextest"),
        "go" => matches!(target(rest, &["-C"]), Some("test" | "vet")),
        "swift" => target(rest, &[]) == Some("test"),
        "xcodebuild" => rest.iter().any(|w| w == "test" || w == "test-without-building"),
        "make" | "just" => target(rest, &["-C", "-f", "-j", "--justfile", "-d"]).is_some_and(is_check),
        "gatekeeper" => target(rest, &[]) == Some("check"),
        "run" if program.ends_with(".gatekeeper/run") => target(rest, &[]) == Some("check"),
        _ if RUNNERS.contains(&name) => script(rest).is_some_and(|w| w == "t" || is_check(w)),
        _ => false,
    }
}

fn same(words: &[String], own: &str) -> bool {
    let plain = |word: &str| word.trim_start_matches("./").to_owned();
    let own: Vec<String> = own.split_whitespace().map(plain).collect();
    let said: Vec<String> = words.iter().take(own.len()).map(|w| plain(w)).collect();
    !own.is_empty() && said == own
}

fn holds(command: &str, own: &[String], deep: usize) -> bool {
    cut(command).iter().any(|words| {
        let words = bare(words);
        let shell = words.split_first().filter(|(first, _)| {
            let name = first.rsplit('/').next();
            deep > 0 && name.is_some_and(|n| SHELLS.contains(&n))
        });
        if let Some((_, rest)) = shell
            && let Some(at) = rest.iter().position(|w| w.starts_with('-') && w.ends_with('c'))
        {
            let inner = rest.get(at + 1..).unwrap_or_default().join(" ");
            return holds(&inner, own, deep - 1);
        }
        known(words) || own.iter().any(|o| same(words, o))
    })
}

/// Whether a shell command runs tests or checks: one that is known, or one of `own`, by its first words.
#[must_use]
pub fn within(command: &str, own: &[String]) -> bool {
    holds(command, own, DEEP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_commands_are_found_wherever_they_stand() {
        for command in [
            "cargo test",
            "cargo +nightly nextest run -p core",
            "cargo clippy --all-targets -- -D warnings",
            "npm test",
            "npm run test:unit -- --watch=false",
            "pnpm --filter web run lint",
            "pnpm -r check",
            "yarn workspace web test",
            "bun test a.ts",
            "/usr/bin/pytest -q",
            "python3 -m pytest",
            "uv run pytest",
            "go test ./...",
            "xcodebuild -scheme App -quiet test",
            "swift test --package-path apple/Jar",
            "make -C dir -j 8 check",
            "just lint",
            "./.gatekeeper/run check --base origin/staging",
            "cd crates/core && cargo test 2>&1 | tail -5",
            "RUST_LOG=debug CARGO_BUILD_JOBS=3 cargo test",
            "env -i A=1 timeout -k 5 10m make test",
            "bash -lc 'cd a && npm test'",
            "bash -lc cd a && npm test",
            "/bin/zsh -lc \"bash -c 'cargo check'\"",
            "git add . ; (cargo test)",
            "cd a\ncargo test",
        ] {
            assert!(within(command, &[]), "{command}");
        }
    }

    #[test]
    fn what_only_mentions_a_test_is_none() {
        for command in [
            "",
            "ls",
            "cargo build",
            "cargo run --bin test",
            "npm install test",
            "npm run build",
            "go build ./test",
            "make",
            "make install",
            "git commit -m 'run cargo test; npm test'",
            "echo \"cargo test\"",
            "cat test/check.rs",
            "cat > notes <<'X'\ncargo test\nX",
            "rg 'cargo test' docs",
            "./run check",
            "bash test.sh",
        ] {
            assert!(!within(command, &[]), "{command}");
        }
    }

    #[test]
    fn a_project_adds_its_own_by_their_first_words() {
        let own = ["./tools/verify.sh".to_owned(), "drill all".to_owned(), "  ".to_owned()];
        assert!(within("cd a && tools/verify.sh --fast", &own));
        assert!(within("X=1 drill all now", &own));
        assert!(!within("drill one", &own) && !within("cat tools/verify.sh", &own));
        assert!(!within("ls", &own));
    }
}
