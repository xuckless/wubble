//! The one URL reader: where a URL's authority ends, its host, whether it is a web page, and a list
//! of sites matched as hosts. Boosts, page themes, SponsorBlock, site sound and tidy all read URLs
//! here; there is no second host parser in the store.
//!
//! Not here: the registrable site (`example.co.uk` for `a.example.co.uk`) and resolving a relative
//! URL. Chromium owns both (`net::registry_controlled_domains`, `GURL::Resolve`): the host hands
//! them in as `impl Fn` parameters (`site: impl Fn(&str) -> Option<String>`).
//!
//! The strict reading is 0.6.6's boost reader (the host's URLs come canonical from Chromium; a
//! page never gets to disagree with the matcher about where the host ends). `host_key`, `host_in`,
//! `is_web` and `url_key` come from the tab modules' `sitehost` (0.6.6 used the `url` crate,
//! MIT/Apache-2.0). Internationalised names compare as punycode (RFC 3492 encoder below, after the
//! `idna` crate's `punycode.rs`, MIT/Apache-2.0).

use std::net::IpAddr;

/// `scheme` (lowercase), `authority` (userinfo cut) and the rest (path, query; fragment cut) of
/// an absolute URL with an authority. `None` for `about:`, `data:` and anything with control
/// characters or spaces (the host's URLs come canonical from Chromium; a page never gets to
/// disagree with the matcher about where the host ends). In the authority `\` ends the host as
/// `/` does, as in a browser's reading of http(s).
pub(crate) fn split_url(url: &str) -> Option<(String, &str, &str)> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, rest) = rest.split_at(end);
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let rest = rest.split('#').next().unwrap_or("");
    Some((scheme.to_ascii_lowercase(), authority, rest))
}

/// `host` without its `:port` (an IPv6 literal keeps its brackets).
pub(crate) fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if !host.ends_with(']') && port.bytes().all(|b| b.is_ascii_digit()) => {
            name
        }
        _ => host,
    }
}

/// The host of a page, lowercase, with its port (`localhost:8080` is its own site) and without
/// credentials: the key of per-site tables. `None` for URLs without a host (`about:`, `data:`,
/// `file:`).
pub fn host_of(page: &str) -> Option<String> {
    let (_, authority, _) = split_url(page)?;
    (!authority.is_empty()).then(|| authority.to_lowercase())
}

/// A host as DNS writes it: lowercase, non-ASCII labels as punycode. Refuses wildcards, ports,
/// empty labels and anything but letters, digits, `-` and `_`.
pub(crate) fn ascii_host(host: &str) -> Option<String> {
    let host = host.to_lowercase();
    let labels = host
        .split('.')
        .map(|label| {
            let valid = !label.is_empty()
                && label
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
            match (valid, label.is_ascii()) {
                (false, _) => None,
                (true, true) => Some(label.to_owned()),
                (true, false) => punycode(label).map(|p| format!("xn--{p}")),
            }
        })
        .collect::<Option<Vec<_>>>()?;
    Some(labels.join("."))
}

/// RFC 3492 section 6.3's encoder. `None` on overflow.
fn punycode(label: &str) -> Option<String> {
    const BASE: u32 = 36;
    const T_MIN: u32 = 1;
    const T_MAX: u32 = 26;
    // 0 to 25 are `a` to `z`, 26 to 35 are `0` to `9`.
    let digit = |d: u32| {
        char::from(if d < 26 {
            b'a' + d as u8
        } else {
            b'0' + d as u8 - 26
        })
    };
    let input: Vec<u32> = label.chars().map(u32::from).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    let mut handled = basic;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias) = (128u32, 0u32, 72u32);
    while (handled as usize) < input.len() {
        let m = *input.iter().filter(|&&c| c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(handled + 1)?)?;
        n = m;
        for &c in &input {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = k.saturating_sub(bias).clamp(T_MIN, T_MAX);
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit(q));
                // Bias adaptation (section 6.1).
                let mut d = if handled == basic {
                    delta / 700
                } else {
                    delta / 2
                };
                d += d / (handled + 1);
                let mut k = 0;
                while d > (BASE - T_MIN) * T_MAX / 2 {
                    d /= BASE - T_MIN;
                    k += BASE;
                }
                bias = k + (BASE - T_MIN + 1) * d / (d + 38);
                delta = 0;
                handled += 1;
            }
        }
        delta = delta.checked_add(1)?;
        n += 1;
    }
    Some(out)
}

/// Whether `url` is an http or https page with something after the scheme.
pub fn is_web(url: &str) -> bool {
    ["http://", "https://"].iter().any(|p| {
        url.len() > p.len() && url.as_bytes()[..p.len()].eq_ignore_ascii_case(p.as_bytes())
    })
}

/// The lowercased host of a URL, or of a bare host, without port, credentials or a trailing dot.
/// `None` for URLs without a host (`about:`, `data:`, internal pages).
pub fn host_key(url_or_host: &str) -> Option<String> {
    let host = match url_or_host.contains("://") {
        true => without_port(split_url(url_or_host)?.1).to_ascii_lowercase(),
        // a bare host goes through the same cut: a listed site with a port must key like its URL
        false => without_port(url_or_host.trim()).to_ascii_lowercase(),
    };
    let host = host.strip_suffix('.').unwrap_or(&host);
    (!host.is_empty() && host != "[]").then(|| host.to_owned())
}

fn is_ip(host: &str) -> bool {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .is_ok()
}

/// Whether `url_or_host` is one of `hosts` or below one of them (IP addresses match only
/// exactly). The one matcher for a list of sites.
pub fn host_in<S: AsRef<str>>(hosts: &[S], url_or_host: &str) -> bool {
    let Some(host) = host_key(url_or_host) else {
        return false;
    };
    hosts.iter().any(|h| {
        host_key(h.as_ref()).is_some_and(|h| {
            h == host
                || (!is_ip(&host)
                    && !is_ip(&h)
                    && host.strip_suffix(&h).is_some_and(|p| p.ends_with('.')))
        })
    })
}

/// Match key: scheme and a leading `www.` removed, host lowercased, an empty path read as `/`
/// (the same address), the path's own case kept (`/Page` is not `/page`). The one key `tidy`
/// and `Page::titled` compare addresses by.
pub fn url_key(url: &str) -> String {
    let trimmed = url.trim();
    match split_url(trimmed) {
        Some((_, authority, rest)) => {
            let host = authority.to_lowercase();
            let host = host.strip_prefix("www.").unwrap_or(&host);
            let rest = if rest.is_empty() { "/" } else { rest };
            format!("{host}{rest}")
        }
        None => {
            let lower = trimmed.to_lowercase();
            let rest = lower.split_once("://").map_or(lower.as_str(), |(_, r)| r);
            rest.strip_prefix("www.").unwrap_or(rest).to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_the_key() {
        let cases = [
            ("https://Example.com/a?b", Some("example.com")),
            ("http://localhost:8080/", Some("localhost:8080")),
            ("https://user:pw@site.test/x", Some("site.test")),
            ("https://日本.jp/", Some("日本.jp")),
            ("https://a.test?x", Some("a.test")),
            ("about:blank", None),
            ("data:text/html,x", None),
            ("file:///tmp/a.html", None),
            ("", None),
        ];
        for (page, want) in cases {
            assert_eq!(host_of(page).as_deref(), want, "{page}");
        }
    }

    #[test]
    fn punycode_follows_rfc_3492() {
        for (host, want) in [
            ("bücher.de", "xn--bcher-kva.de"),
            ("münchen.de", "xn--mnchen-3ya.de"),
            ("日本.jp", "xn--wgv71a.jp"),
            ("例え.テスト", "xn--r8jz45g.xn--zckzah"),
            ("ÀB.test", "xn--b-rfa.test"),
            ("a-b_c.test", "a-b_c.test"),
        ] {
            assert_eq!(ascii_host(host).as_deref(), Some(want), "{host}");
        }
    }

    #[test]
    fn hosts() {
        for (url, want) in [
            ("https://Example.COM:8080/x?y#z", Some("example.com")),
            ("https://user:pw@a.test/", Some("a.test")),
            ("http://[::1]:80/", Some("[::1]")),
            ("https://a.test./", Some("a.test")),
            ("Example.com", Some("example.com")),
            ("example.com:8080", Some("example.com")),
            ("[::1]:80", Some("[::1]")),
            ("chrome://settings", Some("settings")),
            ("https://a.test\\@evil.test/", Some("a.test")),
            ("", None),
        ] {
            assert_eq!(host_key(url).as_deref(), want, "{url}");
        }
    }

    #[test]
    fn a_host_covers_its_subdomains_but_not_lookalikes() {
        let sites = ["example.com"];
        assert!(host_in(&sites, "https://docs.example.com/a"));
        assert!(host_in(&sites, "example.com"));
        assert!(!host_in(&sites, "https://notexample.com/"));
        assert!(!host_in(&sites, "https://example.org/"));
        assert!(!host_in(&["3.4"], "http://1.2.3.4/"));
        assert!(host_in(&["1.2.3.4"], "http://1.2.3.4/"));
        // an IP pattern covers no subdomain-shaped lookalike, and a listed port keys like its URL
        assert!(!host_in(&["1.2.3.4"], "https://a.1.2.3.4/"));
        assert!(host_in(&["example.com:8080"], "https://example.com:8080/"));
        assert!(host_in(&["example.com"], "https://example.com:8080/"));
        assert!(!host_in::<&str>(&[], "https://example.com/"));
    }

    #[test]
    fn web_pages_are_http_and_https() {
        for (url, want) in [
            ("https://a.test", true),
            ("HTTP://a.test", true),
            ("http://", false),
            ("chrome://settings", false),
            ("about:blank", false),
        ] {
            assert_eq!(is_web(url), want, "{url}");
        }
    }

    #[test]
    fn url_keys_drop_scheme_and_www() {
        assert_eq!(url_key(" HTTPS://www.Example.com/a "), "example.com/a");
        assert_eq!(url_key("example.com"), "example.com");
        // an empty path is the same address as `/`; host case is insignificant, path case is not
        assert_eq!(url_key("https://d.test"), url_key("https://d.test/"));
        assert_eq!(
            url_key("https://EXAMPLE.com"),
            url_key("https://example.com/")
        );
        assert_ne!(
            url_key("https://d.test/Page"),
            url_key("https://d.test/page")
        );
        assert_eq!(url_key("https://d.test/a#x"), url_key("https://d.test/a#y"));
    }

    #[test]
    fn urls_split_strictly() {
        for (url, want) in [
            ("https://a.test/x?y#z", Some(("https", "a.test", "/x?y"))),
            (
                "HTTPS://u:p@a.test:8080?q",
                Some(("https", "a.test:8080", "?q")),
            ),
            (
                "https://a.test\\evil.test/",
                Some(("https", "a.test", "\\evil.test/")),
            ),
            ("https://a.test/ x", None),
            ("https://a.test/\n", None),
            ("about:blank", None),
        ] {
            let got = split_url(url).map(|(s, a, r)| (s, a.to_owned(), r.to_owned()));
            let want = want.map(|(s, a, r)| (s.to_owned(), a.to_owned(), r.to_owned()));
            assert_eq!(got, want, "{url}");
        }
    }
}
