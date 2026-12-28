use crate::rig::{Rig, rig, rows};
use crate::sites::{site, tags};
use shed_ui_core::Project;
use std::path::PathBuf;
use std::process::Command as Shell;

const GH: &str = r#"
one() { printf '{"number": %s, "title": "Part %s", "state": "OPEN", "headRefName": "%s", "baseRefName": "%s", "headRefOid": "%s", "mergeable": "MERGEABLE", "url": "https://github.com/o/r/pull/%s"}' "$1" "$1" "$2" "$(cat "$FAR/base-$1")" "$(git --git-dir="$FAR" rev-parse "refs/heads/$2")" "$1"; }
case "$*" in
  "pr list"*) echo "[$(for n in 9 8 7; do [ -e "$FAR/base-$n" ] && { one $n part-$n; echo ,; }; done) {\"number\": 1, \"title\": \"Other\", \"headRefName\": \"main\", \"baseRefName\": \"main\", \"isCrossRepository\": true, \"state\": \"OPEN\"}]";;
  "pr view"*) one "$3" "part-$3";;
  *"pulls/"*"base="*) echo "$*" | sed 's/.*base=//' > "$FAR/base-$(echo "$4" | sed 's/.*pulls\///')";;
  "pr merge"*) T=$(mktemp -d); git clone -q "$FAR" "$T"; cd "$T"; git checkout -q "$(cat "$FAR/base-$3")"
     git config user.name a; git config user.email a@b
     git merge -q --squash "origin/part-$3" > /dev/null && git commit -q -m "Part $3" && git push -q origin HEAD
     rm "$FAR/base-$3"; rm -rf "$T";;
esac"#;

fn sh(rig: &Rig, line: &str) -> String {
    let far = rig.dir.path().join("github.com/o/r.git");
    let mut shell = Shell::new("sh");
    let out = shell
        .args(["-ec", line])
        .env("FAR", far)
        .current_dir(rig.dir.path())
        .output();
    let out = out.unwrap();
    assert!(out.status.success(), "{line}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn stacked(rig: &Rig) -> Project {
    let project = rig.project(true);
    let far: PathBuf = rig.dir.path().join("github.com/o/r.git");
    let start = format!(
        "git init -q --bare -b main \"$FAR\"; cd '{}'; git branch -M main
         git remote add origin \"$FAR\"
         git push -q origin main; base=main
         for n in 7 8 9; do git checkout -q -b part-$n; echo $n >> list.txt; git add .; git commit -q -m \"Part $n\"
             git push -q origin part-$n; echo $base > \"$FAR/base-$n\"; base=part-$n; done
         git checkout -q main; echo else > else.txt; git add .; git commit -q -m Else; git push -q origin main",
        project.path
    );
    sh(rig, &start);
    rig.gh(&format!("FAR='{}'\n{GH}", far.display()));
    project
}

fn far(rig: &Rig, line: &str) -> String {
    sh(rig, &format!("git --git-dir=\"$FAR\" {line}"))
}

fn do_it(rig: &Rig, project: &Project, number: u64, act: &str) -> Result<(), String> {
    let page = rig.page(&format!("pull/{}/{number}", project.id));
    let action = page.actions.iter().find(|a| a.act == act).ok_or("not offered")?;
    let args: Vec<(&str, &str)> = action
        .args
        .iter()
        .map(|a| (a.key.as_str(), a.value.as_str()))
        .chain([("how", "squash"), ("delete", "true")])
        .collect();
    rig.act(act, &args).map(drop).map_err(|e| e.to_string())
}

#[test]
fn a_stack_shows_its_layers_and_moves_up_together() {
    let rig = rig();
    let project = stacked(&rig);
    let list = rig.page("pulls");
    let seen = tags(&list);
    assert!(
        ["1 of 3", "2 of 3", "3 of 3"]
            .iter()
            .all(|t| seen.iter().any(|s| s == t))
    );
    let page = rig.page(&format!("pull/{}/8", project.id));
    let titles: Vec<String> = rows(&page).iter().skip(1).take(3).map(|r| r.title.clone()).collect();
    assert_eq!(titles, ["Part 7", "Part 8", "Part 9"]);
    do_it(&rig, &project, 8, "stack.rebase").unwrap();
    assert_eq!(far(&rig, "log --format=%s part-9"), "Part 9\nPart 8\nPart 7\nElse\none");
    assert_eq!(far(&rig, "merge-base part-8 part-9"), far(&rig, "rev-parse part-8"));
    let alone = format!("pull/{}/1", project.id);
    assert!(rig.page(&alone).actions.iter().all(|a| !a.act.starts_with("stack.")));
}

#[test]
fn a_stack_merges_from_the_lowest_and_the_rest_goes_on_from_there() {
    let rig = rig();
    let project = stacked(&rig);
    assert_eq!(do_it(&rig, &project, 7, "stack.merge").unwrap_err(), "not offered");
    do_it(&rig, &project, 8, "stack.merge").unwrap();
    assert_eq!(far(&rig, "log --format=%s main"), "Part 8\nPart 7\nElse\none");
    assert_eq!(far(&rig, "log --format=%s main..part-9"), "Part 9");
    assert_eq!(far(&rig, "show part-9:list.txt"), "7\n8\n9");
    assert_eq!(sh(&rig, "cat \"$FAR/base-9\""), "main");
    let left = sh(&rig, &format!("cd '{}'; git worktree list | wc -l", project.path));
    assert_eq!(left, "1");
}

#[test]
fn a_stack_that_changed_or_does_not_fit_is_left_as_it_is() {
    let rig = rig();
    let project = stacked(&rig);
    let page = rig.page(&format!("pull/{}/8", project.id));
    let action = page.actions.iter().find(|a| a.act == "stack.rebase").unwrap();
    let args: Vec<(&str, &str)> = action.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
    let push = format!(
        "cd '{}'; echo other > list.txt; git add .; git commit -q -m Clash; git push -q origin main",
        project.path
    );
    sh(&rig, &push);
    let why = rig.act("stack.rebase", &args).unwrap_err().to_string();
    assert!(why.contains("#7") && why.contains("list.txt"), "{why}");
    let more = format!(
        "cd '{}'; git checkout -q part-9; echo more > more.txt; git add .; git commit -q -m More; git push -q origin part-9",
        project.path
    );
    sh(&rig, &more);
    let why = rig.act("stack.rebase", &args).unwrap_err().to_string();
    assert!(why.contains("changed"), "{why}");
}

#[test]
fn a_site_that_cannot_move_a_base_merges_from_the_top_down() {
    let rig = rig();
    let pulls = r#"[{"number": 8, "title": "Up", "state": "open", "head_branch": "up", "base_branch": "low", "head_sha": "bb"},
        {"number": 7, "title": "Low", "state": "open", "head_branch": "low", "base_branch": "staging", "head_sha": "aa"}]"#;
    let up =
        r#"{"number": 8, "title": "Up", "state": "open", "head_branch": "up", "base_branch": "low", "head_sha": "bb"}"#;
    let answers = [
        ("GET /api/v1/repos/team%2Fapp/prs?", pulls),
        ("GET /api/v1/repos/team%2Fapp/prs/8 ", up),
        ("POST /api/v1/repos/team%2Fapp/prs/", "{}"),
        ("GET /api/v1/repos/team%2Fapp/", "[]"),
    ];
    let (web, asked) = site(&rig, answers.to_vec().leak());
    let project = crate::sites::at_site(&rig, "anvil", &web);
    do_it(&rig, &project, 8, "stack.merge").unwrap();
    let said = asked.lock().unwrap().clone();
    let merged: Vec<&str> = said
        .iter()
        .filter(|l| l.contains("/merge "))
        .filter_map(|l| l.split('/').nth(6))
        .collect();
    assert_eq!(merged, ["8", "7"], "{said:?}");
}

#[test]
fn several_pull_requests_close_at_once() {
    let rig = rig();
    let project = stacked(&rig);
    let page = rig.page("pulls");
    let form = page.actions.iter().find(|a| a.act == "several.close").unwrap();
    assert_eq!(form.inputs.len(), 4);
    assert!(rig.act("several.close", &[]).is_err());
    let (seven, nine) = (format!("{}/7", project.id), format!("{}/9", project.id));
    rig.act("several.close", &[(&seven, "true"), (&nine, "true")]).unwrap();
    let asked = rig.asked();
    assert!(
        asked.contains("pr close 7") && asked.contains("pr close 9") && !asked.contains("pr close 8"),
        "{asked}"
    );
}
