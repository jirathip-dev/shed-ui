/// Whether the address of a repository names a host, and is not just a folder of this computer.
#[must_use]
pub fn is_elsewhere(address: &str) -> bool {
    let address = address.trim();
    match address.split_once("://") {
        Some((scheme, _)) => !scheme.eq_ignore_ascii_case("file"),
        None => address.split_once(':').is_some_and(|(host, _)| !host.contains('/')),
    }
}

/// The host and path of a repository, the same for every way to write its address.
#[must_use]
pub fn place(address: &str) -> String {
    repository_place(address, false)
}

/// The repository name for matching linked projects, with the port when it is not the usual one.
#[must_use]
pub fn place_with_port(address: &str) -> String {
    repository_place(address, true)
}

fn repository_place(address: &str, keep_port: bool) -> String {
    let address = address.trim();
    let (host, path) = if let Some((scheme, rest)) = address.split_once("://") {
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = host.rsplit('@').next().unwrap_or(host);
        let usual = match scheme.to_lowercase().as_str() {
            "ssh" => ":22",
            "https" => ":443",
            "http" => ":80",
            _ => "",
        };
        let host = if keep_port {
            host.strip_suffix(usual).unwrap_or(host)
        } else {
            host.split(':').next().unwrap_or(host)
        };
        (host, path)
    } else {
        let bare = address.split_once('@').map_or(address, |(_, rest)| rest);
        let cut = bare.find([':', '/']).unwrap_or(bare.len());
        let (host, path) = bare.split_at(cut);
        (host, path.get(1..).unwrap_or_default())
    };
    let path = path.trim_matches('/');
    let suffix = path.len().saturating_sub(4);
    let path = match path.split_at_checked(suffix) {
        Some((start, end)) if end.eq_ignore_ascii_case(".git") => start,
        _ => path,
    };
    let joined = format!("{}/{path}", host.to_lowercase());
    joined.trim_end_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_counts_for_the_place_only_when_it_is_not_the_usual_one() {
        for address in ["git@git.example.com:a/app.git", "https://git.example.com:443/a/app.GIT"] {
            assert_eq!(place_with_port(address), "git.example.com/a/app");
        }
        assert_eq!(
            place_with_port("ssh://git@git.example.com:22/a/app"),
            "git.example.com/a/app"
        );
        assert_eq!(
            place_with_port("ssh://git@git.example.com:23/a/app"),
            "git.example.com:23/a/app"
        );
    }
}
