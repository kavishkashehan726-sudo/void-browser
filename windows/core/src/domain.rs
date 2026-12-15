/// The registrable domain ("site") of a host, using the public suffix list.
/// Falls back to the host itself for IPs, single labels and unknown suffixes.
pub fn site(host: &str) -> String {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return host;
    }
    match psl::domain_str(&host) {
        Some(d) => d.to_string(),
        None => host,
    }
}

/// True when `host` is `parent` or a subdomain of it.
pub fn within(host: &str, parent: &str) -> bool {
    // Compared as bytes so a non-ASCII host can never be split inside a
    // multi-byte character.
    let (host, parent) = (host.trim_end_matches('.').as_bytes(), parent.as_bytes());
    let Some(start) = host.len().checked_sub(parent.len()) else {
        return false;
    };
    host[start..].eq_ignore_ascii_case(parent) && (start == 0 || host[start - 1] == b'.')
}

pub fn same_site(a: &str, b: &str) -> bool {
    site(a) == site(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites() {
        let cases = [
            ("www.example.com", "example.com"),
            ("example.com", "example.com"),
            ("a.b.example.co.uk", "example.co.uk"),
            ("foo.github.io", "foo.github.io"),
            ("WWW.Example.COM.", "example.com"),
            ("127.0.0.1", "127.0.0.1"),
            ("localhost", "localhost"),
            ("[::1]", "[::1]"),
        ];
        for (host, want) in cases {
            assert_eq!(site(host), want, "{host}");
        }
    }

    #[test]
    fn within_parent() {
        assert!(within("ads.example.com", "example.com"));
        assert!(within("example.com", "example.com"));
        assert!(within("A.Example.com", "example.com"));
        assert!(!within("badexample.com", "example.com"));
        assert!(!within("example.com", "ads.example.com"));
        assert!(within("ads.example.com.", "example.com"));
    }

    #[test]
    fn within_non_ascii() {
        // The cut would fall inside "ü"; slicing the str used to panic here.
        assert!(!within("bü", "x"));
        assert!(!within("bücher.de", "cher.de"));
        assert!(within("shop.bücher.de", "bücher.de"));
        assert!(!within("ü", "longer.example"));
    }

    #[test]
    fn sites_match() {
        assert!(same_site("cdn.example.com", "www.example.com"));
        assert!(!same_site("a.github.io", "b.github.io"));
    }
}
