use shed_ui_core::{Action, Block, Glyph, Input, InputKind, Outcome, Row, Tone};

use super::{Args, Doors, done, joined, line, section, sure, unknown};
use crate::hub::Hub;
use crate::{Error, fail};
use shed_ui_forge::{KINDS, Site, safe_for_token, usual_remote};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("site", |hub, verb, args| hub.site_act(verb, args))],
};

/// Add a site with pull requests and issues.
pub fn add() -> Action {
    let kinds = KINDS.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned()));
    Action::new("Add a site", "site.save")
        .input(Input::choice("kind", "Kind", kinds))
        .input(line("web", "Web address").hint("https://git.example.com"))
        .input(line("remote", "Its git addresses start with").hint("Leave empty when it is the same host"))
        .input(
            Input::new("token", "Access token, if it needs one", InputKind::Secret)
                .hint("For Bitbucket also name@example.com:token"),
        )
}

fn checked(args: &Args, known: &[Site]) -> Result<Site, Error> {
    let kind = args.need("kind")?;
    if !KINDS.iter().any(|(id, _)| *id == kind) {
        return fail("The service does not know that kind of site");
    }
    let web = args.need("web")?.trim_end_matches('/');
    if !web.starts_with("https://") && !web.starts_with("http://") {
        return fail("The web address starts with https://");
    }
    let remote = args.some("remote").unwrap_or_else(|| usual_remote(web));
    let old = known.iter().find(|s| s.web == web && s.remote == remote);
    let token = args.some("token").or_else(|| old.and_then(|s| s.token.clone()));
    if token.is_some() && !safe_for_token(web) {
        return fail("A token is only sent over https");
    }
    Ok(Site {
        id: old.map_or_else(crate::auth::new_id, |s| Ok(s.id.clone()))?,
        kind: kind.to_owned(),
        web: web.to_owned(),
        remote,
        token,
    })
}

impl Hub {
    pub(super) fn site_rows(&self) -> Vec<Block> {
        let sites = self.sites();
        let row = |site: &Site| {
            let kind = KINDS
                .iter()
                .find(|(id, _)| *id == site.kind)
                .map_or("", |(_, name)| *name);
            let signed = if site.token.is_some() {
                "with a token"
            } else {
                "without a token"
            };
            let from = if site.remote == site.web {
                String::new()
            } else {
                site.remote.clone()
            };
            let remove = sure("Remove", "site.remove", "Forget this site and its token?").arg("id", &site.id);
            Row::new(Glyph::Pull, &site.web)
                .about(joined([kind.to_owned(), from, signed.to_owned()]))
                .tone(Tone::Good)
                .act(remove)
                .into()
        };
        let mut out = vec![section(
            "Sites",
            "Where pull requests and issues come from, besides GitHub",
        )];
        out.extend(sites.iter().map(row));
        if sites.is_empty() {
            out.push(super::empty(
                "GitLab.com, Codeberg and Bitbucket work for public projects, GitCafe, TanStack Source and Cursor Origin with their own command lines. Add a site for a token or for your own server, such as Bitbucket Data Center.",
            ));
        }
        let on = self.catches_up();
        let turn = if on { "Turn off" } else { "Turn on" };
        out.push(section("Checkouts", "The folders your projects work in"));
        out.push(
            Row::new(Glyph::Branch, "Pull by itself")
                .about(
                    "A clean default branch follows its remote. Changes, own commits and other branches are left alone",
                )
                .side(if on { "On" } else { "Off" })
                .act(Action::new(turn, "site.pull").arg("on", (!on).to_string()))
                .into(),
        );
        let on = self.merges_bare();
        let turn = if on { "Turn off" } else { "Turn on" };
        out.push(section("Merging", ""));
        out.push(
            Row::new(Glyph::Pull, "Leave agents out of merge commits")
                .about("On GitHub. Lines in which an agent names itself go, people stay")
                .side(if on { "On" } else { "Off" })
                .act(Action::new(turn, "site.bare").arg("on", (!on).to_string()))
                .into(),
        );
        out
    }

    pub(super) fn site_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let mut sites = self.sites();
        match verb {
            "save" => {
                let site = checked(args, &sites)?;
                sites.retain(|s| s.id != site.id);
                sites.push(site);
            }
            "remove" => {
                let id = args.need("id")?;
                sites.retain(|s| s.id != id);
            }
            "pull" => {
                self.set_catch_up(args.on("on"))?;
                return Ok(done("Saved"));
            }
            "bare" => {
                self.set_merges_bare(args.on("on"))?;
                return Ok(done("Saved"));
            }
            _ => return unknown(),
        }
        self.world().db.set("sites", &sites)?;
        Ok(done(if verb == "save" { "Saved" } else { "Removed" }))
    }
}
