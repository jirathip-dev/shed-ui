use shed_ui_core::{Action, Block, Glyph, Outcome, Row};

use super::{Args, Doors, details, done, empty, line, long, section, unknown};
use crate::Error;
use crate::hub::Hub;
use crate::vault::refers;

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("vault", |hub, verb, args| hub.vault_act(verb, args))],
};

impl Hub {
    pub(super) fn vault_blocks(&self) -> Vec<Block> {
        let account = self.vault_account();
        let shown = account.clone().unwrap_or_default();
        let set = Action::new("Change", "vault.account").input(
            line("account", "Account, when you have several")
                .hint("my.1password.com")
                .value(shown),
        );
        let ask = Action::new("Try one", "vault.try").input(line("at", "Reference").hint("op://vault/item/field"));
        let about = account.unwrap_or_else(|| "The account op uses by itself".into());
        let mut blocks: Vec<Block> = vec![
            section(
                "1Password",
                "Keep keys there instead. They are read when needed and never saved here",
            ),
            Row::new(Glyph::Key, "1Password")
                .about(about)
                .act(set)
                .act(ask)
                .act(Action::new("Read again", "vault.again"))
                .into(),
        ];
        let used = self.references();
        blocks.extend(used.iter().map(|(path, users)| {
            let users: Vec<&str> = users.iter().map(String::as_str).collect();
            let check = Action::new("Check", "vault.try").arg("at", path);
            Row::new(Glyph::None, users.join(", ")).about(path).act(check).into()
        }));
        if used.is_empty() {
            blocks.push(empty("Nothing reads from 1Password yet"));
        }
        blocks.extend(details(vec![long(
            "How to use a key from 1Password",
            "Write op://vault/item/field where a key is asked for: for a site, speech, writing, a project's values and \
             what an agent asks for",
        )]));
        blocks
    }

    pub(super) fn vault_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "account" => self.set_vault_account(args.some("account").as_deref())?,
            "again" => self.forget_vault(),
            "try" => {
                let at = args.need("at")?;
                if !refers(at) {
                    return crate::fail("A reference looks like op://vault/item/field");
                }
                self.forget_vault();
                self.opened(at)?;
                return Ok(done("1Password has it"));
            }
            _ => return unknown(),
        }
        Ok(done("Saved"))
    }
}
