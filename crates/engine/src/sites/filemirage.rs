//! FileMirage. A file's page (`filemirage.com/file/<code>`) is a web page whose Download button
//! holds an address made for this visit (`filemirage.com/file/direct/<id>`), which leads to the
//! file on one of its file hosts (`store1.filemirage.com/f/<id>`). MDM saved the page in the
//! file's place; it now asks the page and goes where its button leads. The page is the origin of
//! a file host's address, asked again when that one ends.
//!
//! Learned from the site's public pages (2026-12-26). Pure functions over addresses and page text,
//! asked by `download` through `sites`.

use url::Url;

use super::{PageSays, Refusal};

/// The site's name, as the interface says it.
const SITE: &str = "FileMirage";
/// Where the button's address is, before its id.
const DIRECT: &str = "/file/direct/";

fn host_of(url: &Url) -> Option<String> {
    matches!(url.scheme(), "http" | "https")
        .then(|| url.host_str().map(str::to_ascii_lowercase))
        .flatten()
}

fn is_site(url: &Url) -> bool {
    host_of(url).is_some_and(|h| matches!(h.as_str(), "filemirage.com" | "www.filemirage.com"))
}

/// A file's page.
fn is_page(url: &Url) -> bool {
    let is_code =
        |c: &str| (4..=32).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric());
    let path: Vec<&str> = url.path_segments().into_iter().flatten().collect();
    is_site(url)
        && matches!(path.as_slice(), ["file", code] | ["file", code, ""] if is_code(code) && *code != "direct")
}

/// The page that gives `url`, a file host's address, again: the first of `pages` that is a file's.
pub(crate) fn origin(url: &Url, pages: &[Url]) -> Option<Url> {
    let host = host_of(url)?;
    let store = host.strip_suffix(".filemirage.com")?;
    if store == "www" || !url.path().starts_with("/f/") {
        return None;
    }
    pages.iter().find(|p| is_page(p)).cloned()
}

/// A web page from these addresses is the site's, never the file.
pub(crate) fn expects_file(at: &Url) -> bool {
    is_page(at) || (is_site(at) && at.path().starts_with(DIRECT))
}

/// Where the button of the file's page `page`, answered at `at`, leads. A page without one (a
/// file that wants a sign-in) is the browser's.
pub(crate) fn read_page(at: &Url, page: &str) -> PageSays {
    if !is_page(at) {
        return PageSays::Nothing;
    }
    let is_id = |id: &str| id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    page.match_indices(DIRECT)
        .filter_map(|(i, _)| page.get(i + DIRECT.len()..i + DIRECT.len() + 36))
        .find(|id| is_id(id))
        .and_then(|id| at.join(&format!("{DIRECT}{id}")).ok())
        .map_or_else(
            || {
                PageSays::Refused(Refusal::NeedsBrowser {
                    site: SITE.to_owned(),
                })
            },
            PageSays::Next,
        )
}

/// A file's page that isn't there: the file expired or was deleted.
pub(crate) fn refused(at: &Url, status: u16) -> Option<Refusal> {
    (matches!(status, 404 | 410) && is_page(at)).then(|| Refusal::Expired {
        site: SITE.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://filemirage.com/file/labcode1";
    const FILE: &str = "https://store1.filemirage.com/f/0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0";

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn a_pages_button_leads_to_the_file() {
        let button = "https://filemirage.com/file/direct/0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0";
        let page = format!("e.preventDefault(), window .location.href = \"{button}\" }}");
        assert_eq!(read_page(&url(PAGE), &page), PageSays::Next(url(button)));
        // Its id only: an address the page holds leads nowhere but to the site itself.
        let page = "href=\"https://example.com/file/direct/0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0\"";
        assert_eq!(read_page(&url(PAGE), page), PageSays::Next(url(button)));
        for page in [
            "",
            "/file/direct/",
            "/file/direct/\u{e9}\u{e9}",
            "/file/direct/../../login?next=/aaaaaaaaaaaaaaaaa",
        ] {
            assert!(
                matches!(read_page(&url(PAGE), page), PageSays::Refused(_)),
                "{page}"
            );
        }
        assert_eq!(
            read_page(&url("https://filemirage.com/pricing"), page),
            PageSays::Nothing
        );
    }

    #[test]
    fn a_missing_page_is_a_file_that_is_gone() {
        assert!(matches!(
            refused(&url(PAGE), 404),
            Some(Refusal::Expired { .. })
        ));
        assert_eq!(refused(&url(PAGE), 500), None);
        assert_eq!(refused(&url(FILE), 404), None);
    }

    #[test]
    fn a_file_hosts_address_comes_from_its_page() {
        let pages = [url("https://filemirage.com/"), url(PAGE)];
        assert_eq!(origin(&url(FILE), &pages), Some(url(PAGE)));
        assert_eq!(origin(&url(FILE), &pages[..1]), None);
        assert_eq!(origin(&url("https://example.com/f/x"), &pages), None);
        assert_eq!(origin(&url(PAGE), &pages), None);
    }
}
