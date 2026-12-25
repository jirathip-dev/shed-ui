const HOST: &str = "dev.azure.com";

/// The usual web address of a repository on Azure DevOps, from any of the ways to write one.
#[must_use]
pub fn usual(address: &str) -> Option<String> {
    let place = crate::place(address);
    let (host, path) = place.split_once('/')?;
    let words: Vec<&str> = path.split('/').filter(|w| *w != "DefaultCollection").collect();
    let home = host.strip_suffix(".visualstudio.com");
    let parts = match (host, home, words.as_slice()) {
        ("ssh.dev.azure.com" | "vs-ssh.visualstudio.com", _, ["v3", org, project, repo])
        | (HOST, _, [org, project, "_git", repo]) => [*org, *project, *repo],
        (HOST, _, [org, "_git", repo]) => [*org, *repo, *repo],
        (_, Some(org), [project, "_git", repo]) => [org, *project, *repo],
        (_, Some(org), ["_git", repo]) => [org, *repo, *repo],
        _ => return None,
    };
    let [org, project, repo] = parts.map(|part| part.replace("%20", " "));
    Some(format!("https://{HOST}/{org}/{project}/_git/{repo}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_write_an_address_names_the_same_repository() {
        for address in [
            "https://dev.azure.com/team/Web%20App/_git/site",
            "https://team@dev.azure.com/team/Web%20App/_git/site",
            "git@ssh.dev.azure.com:v3/team/Web%20App/site",
            "https://team.visualstudio.com/DefaultCollection/Web%20App/_git/site",
            "team@vs-ssh.visualstudio.com:v3/team/Web%20App/site",
        ] {
            let found = usual(address);
            assert_eq!(
                found.as_deref(),
                Some("https://dev.azure.com/team/Web App/_git/site"),
                "{address}"
            );
        }
        assert_eq!(
            usual("https://dev.azure.com/team/_git/site").as_deref(),
            Some("https://dev.azure.com/team/site/_git/site")
        );
        assert_eq!(usual("https://gitlab.com/a/_git/b"), None);
    }
}
