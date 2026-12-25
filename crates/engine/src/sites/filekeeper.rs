//! Filekeeper. A file's page (`filekeeper.net/<code>[/<name>]`) keeps the code in a cookie and
//! leads to `filekeeper.net/download`, whose Download button sends a form there; its answer leads
//! to the file's address on another host, which lasts about a day. Asked without the form,
//! `/download` is a web page or 404 Not Found, which is all MDM got from a page's link.
//!
//! The same fields in the address's query are answered as the form is, so a page's link is asked
//! there; the link given stays the download's origin, which gives a fresh address when the file's
//! ends. A file that wants a password or a captcha is left to the browser.
//!
//! Learned from the site's public pages and its answers (2026-12-26). Pure functions over
//! addresses and page text, asked by `download` through `sites`.

use url::Url;

use super::{PageSays, Refusal};

/// The site's name, as the interface says it.
const SITE: &str = "Filekeeper";
/// The length of a file's code.
const CODE: usize = 12;

/// The site's own pages' host.
fn is_site(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|h| {
            h.eq_ignore_ascii_case("filekeeper.net") || h.eq_ignore_ascii_case("www.filekeeper.net")
        })
}

/// The code of the file whose page `url` is.
fn code(url: &Url) -> Option<&str> {
    if !is_site(url) {
        return None;
    }
    let mut parts = url.path_segments()?.filter(|p| !p.is_empty());
    let code = parts.next()?;
    (parts.nth(1).is_none()
        && code.len() == CODE
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
    .then_some(code)
}

/// What the Download button of the file's page `url` asks. None for any other address.
pub(crate) fn rewrite(url: &Url) -> Option<Url> {
    let code = code(url)?;
    let mut ask = super::secure(url);
    ask.set_fragment(None);
    ask.set_path("/download");
    ask.query_pairs_mut()
        .clear()
        .append_pair("op", "download2")
        .append_pair("id", code)
        .append_pair("down_direct", "1");
    Some(ask)
}

/// Where the button leads: a web page from it is the site talking, never the file.
pub(crate) fn expects_file(at: &Url) -> bool {
    is_site(at) && (at.path().trim_end_matches('/') == "/download" || code(at).is_some())
}

/// What the page the button leads to instead of the file says: no such file, not now, or, with
/// anything else (a password, a captcha, a limit), what only the browser can show.
pub(crate) fn read_page(at: &Url, page: &str) -> PageSays {
    if !expects_file(at) {
        return PageSays::Nothing;
    }
    let site = SITE.to_owned();
    PageSays::Refused(if page.contains("No such file") {
        Refusal::Expired { site }
    } else if page.contains("maintenance mode") {
        Refusal::NotTaken { site }
    } else {
        Refusal::NeedsBrowser { site }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn a_pages_link_asks_what_its_button_asks() {
        let ask = "https://filekeeper.net/download?op=download2&id=lab4crcode12&down_direct=1";
        for link in [
            "https://filekeeper.net/lab4crcode12",
            "https://filekeeper.net/lab4crcode12/",
            "https://filekeeper.net/lab4crcode12/Lab%20file.7z?x=1#y",
            "http://filekeeper.net/lab4crcode12",
        ] {
            assert_eq!(rewrite(&url(link)).unwrap().as_str(), ask, "{link}");
        }
        for link in [
            "https://filekeeper.net/",
            "https://filekeeper.net/download",
            ask,
            "https://filekeeper.net/Lab4crcode12",
            "https://filekeeper.net/lab4crcode12/a/b",
            "https://filekeeper.net.example.com/lab4crcode12",
            "https://edge01.fetchio.cc/lab4crcode12",
        ] {
            assert_eq!(rewrite(&url(link)), None, "{link}");
        }
    }

    #[test]
    fn its_page_in_the_files_place_says_why() {
        let at = url("https://filekeeper.net/download?op=download2&id=lab4crcode12&down_direct=1");
        let site = || SITE.to_owned();
        for (page, why) in [
            (
                "<svg></svg> Error</div><p>No such file</p>",
                Refusal::Expired { site: site() },
            ),
            (
                "<p>This server is in maintenance mode.</p>",
                Refusal::NotTaken { site: site() },
            ),
            (
                "<div data-has-password=\"true\">",
                Refusal::NeedsBrowser { site: site() },
            ),
        ] {
            assert_eq!(read_page(&at, page), PageSays::Refused(why), "{page}");
        }
        let other = url("https://filekeeper.net/faq");
        assert_eq!(read_page(&other, "No such file"), PageSays::Nothing);
    }
}
