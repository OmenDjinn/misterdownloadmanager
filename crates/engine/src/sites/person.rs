//! File hosts whose pages want a person in a browser: a file's page gives the file only after a
//! check made for people (Cloudflare's, on the page or before it), so asking one gets a web page
//! that MDM saved in the file's place. MDM doesn't take such checks: it says to open the page in
//! the browser, whose download the add-on then hands over with the file's own address.
//!
//! - AkiraBox: `akirabox.to/<code>/file`. Its button's address
//!   (`akirabox.to/download/<token>/<name>`) leads to the file for some minutes, then back to the
//!   file's page.
//! - Buzzheavier: `buzzheavier.com/<code>` (and its short domains').
//! - Viking File: `vikingfile.com/f/<code>`, which leads to the domain it uses today
//!   (`vik1ngf1le.<…>`).
//!
//! Learned from the sites' public pages (2026-12-26). Pure functions over addresses, asked by
//! `download` through `sites`.

use url::Url;

use super::Refusal;

/// A file's code, letters and digits.
fn is_code(s: &str, len: std::ops::RangeInclusive<usize>) -> bool {
    len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// An http(s) address's host, lowercase and without `www.`, and the parts of its path.
fn parts(url: &Url) -> Option<(String, Vec<&str>)> {
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    let path = url.path_segments()?.filter(|p| !p.is_empty()).collect();
    Some((host, path))
}

/// Viking File's hosts: its own, and the domain it leads to, whose ending changes.
fn is_viking(host: &str) -> bool {
    host == "vikingfile.com"
        || host
            .strip_prefix("vik1ngf1le.")
            .is_some_and(|end| !end.is_empty() && !end.contains('.'))
}

/// A file's page on one of these sites (`Refusal::NeedsBrowser`).
pub(crate) fn not_a_file(url: &Url) -> Option<Refusal> {
    let (host, path) = parts(url)?;
    let site = match (host.as_str(), path.as_slice()) {
        ("akirabox.com" | "akirabox.to", [code, "file"]) if is_code(code, 8..=16) => "AkiraBox",
        ("buzzheavier.com" | "bzzhr.co" | "bzzhr.to", [code]) if is_code(code, 12..=12) => {
            "Buzzheavier"
        }
        (host, ["f", code]) if is_viking(host) && is_code(code, 8..=16) => "Viking File",
        _ => return None,
    };
    Some(Refusal::NeedsBrowser {
        site: site.to_owned(),
    })
}

/// AkiraBox's button's address, which works for some minutes (`Error::LinkExpired`).
pub(crate) fn expiring(url: &Url) -> bool {
    parts(url).is_some_and(|(host, path)| {
        matches!(host.as_str(), "akirabox.com" | "akirabox.to")
            && matches!(path.as_slice(), ["download", _, ..])
    })
}

/// A web page from these addresses is the site's, never the file.
pub(crate) fn expects_file(at: &Url) -> bool {
    not_a_file(at).is_some() || expiring(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(link: &str) -> Option<String> {
        match not_a_file(&Url::parse(link).unwrap()) {
            Some(Refusal::NeedsBrowser { site }) => Some(site),
            None => None,
            other => panic!("{link}: {other:?}"),
        }
    }

    #[test]
    fn a_files_page_is_for_the_browser() {
        for (link, name) in [
            ("https://akirabox.to/Lab4cRcOdE12/file", "AkiraBox"),
            (
                "https://www.akirabox.com/Lab4cRcOdE12/file/?x=1",
                "AkiraBox",
            ),
            ("https://buzzheavier.com/lab4crcode12", "Buzzheavier"),
            ("https://bzzhr.to/lab4crcode12", "Buzzheavier"),
            ("https://vikingfile.com/f/LabCode123", "Viking File"),
            ("https://VIK1NGF1LE.online/f/LabCode123#x", "Viking File"),
        ] {
            assert_eq!(site(link).as_deref(), Some(name), "{link}");
        }
    }

    /// The addresses the sites' buttons give, their other pages and names like theirs go on as usual.
    #[test]
    fn other_addresses_are_left_alone() {
        for link in [
            "https://akirabox.to/download/LabToken/file.zip",
            "https://files.akirabox.to/uploads/x/file.zip",
            "https://akirabox.to.example.com/Lab4cRcOdE12/file",
            "https://buzzheavier.com/",
            "https://buzzheavier.com/speedtest",
            "https://buzzheavier.com/lab4crcode12/download?t=x",
            "https://notbuzzheavier.com/lab4crcode12",
            "https://vikingfile.com/api",
            "https://vik1ngf1le.example.com/f/LabCode123",
            "ftp://vikingfile.com/f/LabCode123",
        ] {
            assert_eq!(site(link), None, "{link}");
        }
    }

    #[test]
    fn akiraboxs_buttons_address_expires() {
        let is = |link: &str| expiring(&Url::parse(link).unwrap());
        assert!(is("https://akirabox.to/download/LabToken/file.zip"));
        assert!(is("https://akirabox.com/download/LabToken"));
        assert!(!is("https://akirabox.to/download"));
        assert!(!is("https://akirabox.to/Lab4cRcOdE12/file"));
        assert!(!is("https://example.com/download/LabToken/file.zip"));
    }
}
