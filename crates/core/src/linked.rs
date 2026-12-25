use serde::{Deserialize, Serialize};

/// What kind of thing a thread is linked to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tie {
    Pull,
    Issue,
    #[default]
    Site,
}

/// A pull request, an issue or a page that belongs to a thread's work, besides its own pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Linked {
    pub link: String,
    /// The page here that shows it.
    pub place: Option<String>,
    pub kind: Tie,
    pub title: String,
    /// `open`, `merged` or `closed`, as it was last looked up.
    pub state: Option<String>,
}

impl Linked {
    /// Whether it still waits for something.
    #[must_use]
    pub fn open(&self) -> bool {
        self.state.as_deref() == Some("open")
    }

    /// Its number or key and its title.
    #[must_use]
    pub fn called(&self) -> String {
        let last = self.place.as_deref().and_then(|p| p.rsplit('/').next());
        match last {
            Some(n) if n.bytes().all(|b| b.is_ascii_digit()) => format!("#{n} {}", self.title),
            Some(key) => format!("{key} {}", self.title),
            None => self.title.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_thing_is_called_by_its_number_or_key() {
        let of = |place: Option<&str>| {
            let place = place.map(str::to_owned);
            let title = "Slow".into();
            let linked = Linked {
                place,
                title,
                ..Linked::default()
            };
            linked.called()
        };
        assert_eq!(of(Some("pull/p/7")), "#7 Slow");
        assert_eq!(of(Some("issue/p/ENG-4")), "ENG-4 Slow");
        assert_eq!(of(None), "Slow");
    }
}
