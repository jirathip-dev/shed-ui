use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div, px};
use shed_ui_kit::{Icon, item, menu, menu_label};

use super::Composer;

const FEW: usize = 8;

fn chosen(more: &[String], repos: Option<&Vec<String>>) -> Vec<String> {
    match repos {
        Some(repos) => repos.clone(),
        None if more.len() <= FEW => more.to_vec(),
        None => Vec::new(),
    }
}

fn turned(mut repos: Vec<String>, name: &str) -> Vec<String> {
    if repos.iter().any(|r| r == name) {
        repos.retain(|r| r != name);
    } else {
        repos.push(name.to_owned());
    }
    repos
}

impl Composer {
    pub(super) fn repo_picker(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let here = self.here.read(cx);
        let tree = here.choice.worktree || !self.also.is_empty();
        if here.open.is_some() || !tree || self.more.is_empty() {
            return None;
        }
        let (count, all) = (chosen(&self.more, self.repos.as_ref()).len(), self.more.len());
        let label = if count == all {
            "Every repository".to_owned()
        } else {
            format!("{count} of {all} repositories")
        };
        Some(self.picker(
            "pick-repos",
            Some(Icon::Folder),
            label,
            "repos",
            |cx| self.repo_menu(cx),
            cx,
        ))
    }

    fn repo_menu(&self, cx: &Context<Self>) -> Div {
        let now = chosen(&self.more, self.repos.as_ref());
        let rows = self.more.iter().map(|name| {
            let own = name.clone();
            item(format!("take-{name}"), None, name.clone(), now.contains(name), cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.repos = Some(turned(chosen(&this.more, this.repos.as_ref()), &own));
                    cx.notify();
                },
            ))
        });
        let rows = div()
            .id("repos")
            .flex()
            .flex_col()
            .max_h(px(240.))
            .overflow_y_scroll()
            .children(rows);
        menu(260., cx).child(menu_label("The worktree has", cx)).child(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_repositories_are_all_taken_and_many_only_when_asked() {
        let few: Vec<String> = ["api", "web"].map(str::to_owned).into();
        assert_eq!(chosen(&few, None), few);
        assert_eq!(turned(few.clone(), "api"), ["web"]);
        assert_eq!(turned(vec!["web".into()], "api"), ["web", "api"]);
        let many: Vec<String> = (0..9).map(|n| n.to_string()).collect();
        assert_eq!(chosen(&many, None), Vec::<String>::new());
        assert_eq!(chosen(&few, Some(&Vec::new())), Vec::<String>::new());
    }
}
