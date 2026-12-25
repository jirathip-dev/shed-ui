use crate::rig::{Rig, rig, rows};
use crate::sites::on_github;
use shed_ui_core::Page;

const PULLS: &str = r#"[
  {"number": 1, "title": "Fix login", "author": {"login": "sam"}, "isDraft": false, "headRefName": "fix-login",
   "createdAt": "2030-01-01T00:00:00Z", "updatedAt": "2030-01-09T00:00:00Z", "labels": [{"name": "Bug"}]},
  {"number": 2, "title": "Fix colours", "author": {"login": "kim"}, "isDraft": true, "headRefName": "paint",
   "createdAt": "2030-01-02T00:00:00Z", "updatedAt": "2030-01-08T00:00:00Z", "labels": []},
  {"number": 3, "title": "Add search", "author": {"login": "sam"}, "isDraft": false, "headRefName": "search",
   "createdAt": "2030-01-03T00:00:00Z", "updatedAt": "2030-01-07T00:00:00Z", "labels": []}]"#;

fn filled() -> Rig {
    let rig = rig();
    on_github(&rig);
    rig.gh(&format!("echo '{PULLS}'"));
    rig
}

fn numbers(page: &Page) -> Vec<String> {
    let place = |place: &str| place.rsplit('/').next().unwrap().to_owned();
    rows(page)
        .iter()
        .filter_map(|r| r.place.as_deref().map(place))
        .collect()
}

fn show(rig: &Rig, with: &[(&str, &str)]) -> String {
    let base = [("list", "pulls"), ("kind", "open")];
    rig.act("view.show", &[&base[..], with].concat())
        .unwrap()
        .place
        .unwrap()
}

#[test]
fn a_list_is_narrowed_and_put_in_order() {
    let rig = filled();
    let seen = |with: &[(&str, &str)]| numbers(&rig.page(&show(&rig, with)));
    assert_eq!(seen(&[]), ["1", "2", "3"]);
    assert_eq!(seen(&[("words", "FIX sam")]), ["1"]);
    assert_eq!(seen(&[("words", "#3")]), ["3"]);
    assert_eq!(seen(&[("author", "@Sam"), ("order", "new")]), ["3", "1"]);
    assert_eq!(seen(&[("label", "bug")]), ["1"]);
    assert_eq!(seen(&[("ready", "true"), ("order", "old")]), ["1", "3"]);
    assert_eq!(seen(&[("project", "another")]), [""; 0]);
    let page = rig.page(&show(&rig, &[("words", "50%/x?{\"")]));
    assert_eq!(
        (numbers(&page).len(), page.about.as_str()),
        (0, "0 of the 3 last changed")
    );
}

#[test]
fn a_filter_stays_when_the_kind_changes_and_can_be_kept_under_a_name() {
    let rig = filled();
    let place = show(&rig, &[("author", "sam")]);
    let page = rig.page(&place);
    let merged = page.tabs.iter().find(|t| t.name == "Merged").unwrap();
    assert_eq!(numbers(&rig.page(&merged.place)), ["1", "3"]);
    let save = |name: &str, place: &str| rig.act("view.save", &[("name", name), ("place", place)]);
    save("Sam's", &place).unwrap();
    assert!(save("Nowhere", "x").is_err());
    let page = rig.page("pulls");
    let kept = page.tabs.last().unwrap();
    assert_eq!((kept.name.as_str(), kept.on, &kept.place), ("Sam's", false, &place));
    let page = rig.page(&place);
    let on: Vec<&str> = page.tabs.iter().filter(|t| t.on).map(|t| t.name.as_str()).collect();
    assert_eq!(on, ["Sam's"]);
    assert_eq!(page.tabs[0].place, "pulls/open");
    assert!(page.actions.iter().any(|a| a.act == "view.drop"));
    assert!(rig.page("issues").tabs.iter().all(|t| t.name != "Sam's"));
    save("SAM'S", &show(&rig, &[("words", "fix")])).unwrap();
    let named = |page: &Page| page.tabs.iter().filter(|t| t.place.contains('?')).count();
    let page = rig.page("pulls");
    assert_eq!(named(&page), 1);
    let at = page.tabs.last().unwrap().place.clone();
    rig.act("view.drop", &[("list", "pulls"), ("place", &at)]).unwrap();
    assert_eq!(named(&rig.page("pulls")), 0);
}
