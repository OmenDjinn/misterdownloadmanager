//! Gofile (#346). A share's link (`gofile.io/d/<code>`: one file, or a folder of files) is a web
//! page that lists its files with JavaScript, so asking it gets that page. A file host's address
//! (`store1.gofile.io/download/web/<id>/<name>`) is a file for whoever sends the cookie of a
//! Gofile account, a guest's too; without it, it leads back to the file's page (`/d/<id>`).
//!
//! MDM asks what the page's own script asks: the API for a guest account (the browser's, when it
//! came with the link), then for the share's contents, with the account's token and the website
//! token. That one is made by the site's own script (`gofile.io/js/wt.obf.js`) of the account's
//! token, the User-Agent, the language and the time; how changes from day to day, so the script
//! is fetched each time and run as the page runs it, in the engine's small JavaScript engine: the
//! language only (no files, no network, no modules), limited memory and a limited time. A share
//! with a password, or one the account may not open, is left to the browser.
//!
//! Learned from the site's public pages, its script's requests and the API's answers
//! (2026-12-26). Functions over addresses and text, asked by `download::gofile_file` and `hub`.

use std::time::{Duration, Instant};

use rquickjs::context::EvalOptions;
use rquickjs::prelude::Coerced;
use rquickjs::promise::MaybePromise;
use rquickjs::{CatchResultExt, Context, Function, Object, Runtime};
use serde_json::Value;
use url::Url;

use super::Refusal;

/// The site's name, as the interface says it.
pub(crate) const SITE: &str = "Gofile";
const HOST: &str = "gofile.io";
/// The language the script and the API are told, the same to both.
pub(crate) const LANGUAGE: &str = "en-US";
/// The cookie a file host wants, holding the account's token.
pub(crate) const COOKIE: &str = "accountToken";

/// What the site's script may take (`pac`'s limits, for the same reasons).
const MEMORY_LIMIT: usize = 32 << 20;
const STACK_LIMIT: usize = 512 << 10;
const TIME_LIMIT: Duration = Duration::from_secs(2);

fn host_of(url: &Url) -> Option<String> {
    matches!(url.scheme(), "http" | "https")
        .then(|| url.host_str().map(str::to_ascii_lowercase))
        .flatten()
}

/// The id of a file or a folder, as opposed to a share's code: 32 hexadecimal digits in groups.
pub(crate) fn is_file(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// The share, or the file ([`is_file`]), whose page `url` is.
pub(crate) fn share(url: &Url) -> Option<&str> {
    let host = host_of(url)?;
    if host != HOST && host != "www.gofile.io" {
        return None;
    }
    let mut parts = url.path_segments()?.filter(|p| !p.is_empty());
    let (d, id) = (parts.next()?, parts.next()?);
    let is_code = (4..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric());
    (d == "d" && (is_code || is_file(id))).then_some(id)
}

/// A file host's (`<name>.gofile.io`).
pub(crate) fn is_store(url: &Url) -> bool {
    host_of(url).is_some_and(|h| {
        h.strip_suffix(".gofile.io")
            .is_some_and(|name| !matches!(name, "" | "www" | "api"))
    })
}

/// The page of the share or the file `id`, on `link`'s scheme and port.
pub(crate) fn page(link: &Url, id: &str) -> Option<Url> {
    on(link, HOST, &format!("/d/{id}"))
}

/// The page that gives `url`, a file host's address, again: its file's own.
pub(crate) fn origin(url: &Url) -> Option<Url> {
    if !is_store(url) {
        return None;
    }
    let mut parts = url.path_segments()?;
    let id = (parts.next()? == "download")
        .then(|| parts.find(|p| is_file(p)))
        .flatten()?;
    page(url, id)
}

/// A web page from a share's page is the site's, never the file.
pub(crate) fn expects_file(at: &Url) -> bool {
    share(at).is_some()
}

fn on(link: &Url, host: &str, path: &str) -> Option<Url> {
    let mut u = super::secure(link);
    u.set_host(Some(host)).ok()?;
    u.set_username("").ok()?;
    u.set_password(None).ok()?;
    u.set_path(path);
    u.set_query(None);
    u.set_fragment(None);
    Some(u)
}

/// Where a guest's account is made (posted to, with nothing).
pub(crate) fn accounts(link: &Url) -> Option<Url> {
    on(link, "api.gofile.io", "/accounts")
}

/// The script that makes the website token.
pub(crate) fn script(link: &Url) -> Option<Url> {
    on(link, HOST, "/js/wt.obf.js")
}

/// Where the contents of the share, folder or file `id` are told: page `page` (from 1), `per_page`
/// files and folders on each.
pub(crate) fn contents(link: &Url, id: &str, page: usize, per_page: usize) -> Option<Url> {
    let mut u = on(link, "api.gofile.io", &format!("/contents/{id}"))?;
    u.set_query(Some(&format!(
        "page={page}&pageSize={per_page}&sortField=name&sortDirection=1"
    )));
    Some(u)
}

/// An account's token as the site makes them: nothing that could be more than a cookie's value.
fn is_token(token: &str) -> bool {
    (16..=128).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The token of the account signed in to in the browser, among the cookies it sent.
pub(crate) fn account_of(cookies: &str) -> Option<String> {
    cookies
        .split(';')
        .filter_map(|c| c.trim().split_once('='))
        .find(|(name, token)| *name == COOKIE && is_token(token))
        .map(|(_, token)| token.to_owned())
}

/// The account's cookie among `cookies` given for `from`, which `to` gets too: the site sets it
/// for all its hosts, its file hosts and its pages alike, and no other of them goes along.
pub(crate) fn shared_cookie(from: &Url, to: &Url, cookies: &str) -> Option<String> {
    let ours = |u: &Url| is_store(u) || share(u).is_some();
    (ours(from) && ours(to) && from.scheme() == to.scheme())
        .then(|| account_of(cookies))
        .flatten()
        .map(|token| cookie(&token))
}

/// The cookie that opens the file hosts to the account of `token`.
pub(crate) fn cookie(token: &str) -> String {
    format!("{COOKIE}={token}")
}

/// The new account's token in the API's answer.
pub(crate) fn read_account(answer: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(answer).ok()?;
    let token = v.get("data")?.get("token")?.as_str()?;
    is_token(token).then(|| token.to_owned())
}

/// The website token `script` makes for the account of `account`, asking as `agent`.
pub(crate) fn website_token(script: &str, account: &str, agent: &str) -> Result<String, String> {
    let rt = Runtime::new().map_err(|e| e.to_string())?;
    rt.set_memory_limit(MEMORY_LIMIT);
    rt.set_max_stack_size(STACK_LIMIT);
    let end = Instant::now() + TIME_LIMIT;
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > end)));
    let ctx = Context::full(&rt).map_err(|e| e.to_string())?;
    let token = ctx.with(|ctx| {
        (|| {
            let global = ctx.globals();
            let navigator = Object::new(ctx.clone())?;
            navigator.set("userAgent", agent)?;
            navigator.set("language", LANGUAGE)?;
            navigator.set("languages", vec![LANGUAGE])?;
            global.set("navigator", navigator)?;
            global.set("window", global.clone())?;
            global.set("self", global.clone())?;
            // A page's script, not a module: its functions may count on it.
            let mut page = EvalOptions::default();
            page.strict = false;
            ctx.eval_with_options::<(), _>(script, page)?;
            let make: Function = global.get("generateWT")?;
            let made: MaybePromise = make.call((account,))?;
            made.finish::<Coerced<String>>()
        })()
        .catch(&ctx)
        .map(|token| token.0)
        .map_err(|e| e.to_string())
    })?;
    // What it made goes in a header.
    if is_token(&token) {
        Ok(token)
    } else {
        Err("the script made no token".to_owned())
    }
}

/// A file of a share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct File {
    pub id: String,
    pub name: String,
    pub size: Option<u64>,
    /// Its MD5, as the site tells it (hexadecimal).
    pub md5: Option<String>,
    /// Its address on a file host, for the account that asked.
    pub address: Url,
}

/// What a share, a folder or a file's id holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Contents {
    File(File),
    Folder {
        name: Option<String>,
        files: Vec<File>,
        /// Its folders: the code or id each is asked by, and its name.
        folders: Vec<(String, String)>,
        /// It has another page of them.
        more: bool,
    },
}

/// The API's answer about a share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Contents(Contents),
    /// The account isn't one the site knows (any more).
    WrongAccount,
    Refused(Refusal),
}

/// Reads the answer to [`contents`], asked at `asked`.
pub(crate) fn read_contents(asked: &Url, answer: &[u8]) -> Answer {
    let site = || SITE.to_owned();
    let browser = Answer::Refused(Refusal::NeedsBrowser { site: site() });
    let Ok(v) = serde_json::from_slice::<Value>(answer) else {
        return browser;
    };
    match v.get("status").and_then(Value::as_str) {
        Some("ok") => {}
        Some("error-notFound") => return Answer::Refused(Refusal::Expired { site: site() }),
        Some("error-wrongToken" | "error-token") => return Answer::WrongAccount,
        // A share for the site's paying accounts, or a website token it no longer takes.
        _ => return browser,
    }
    let Some(data) = v.get("data").filter(|d| allowed(d)) else {
        return browser;
    };
    if data.get("type").and_then(Value::as_str) == Some("file") {
        return file(asked, data).map_or(browser, |f| Answer::Contents(Contents::File(f)));
    }
    let Some(children) = data.get("children").and_then(Value::as_object) else {
        return browser;
    };
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for child in children.values().map(|c| Some(c).filter(|c| allowed(c))) {
        // One this account may not open: listed without it, the share would look whole.
        let Some(child) = child else {
            return browser;
        };
        if child.get("type").and_then(Value::as_str) == Some("folder") {
            let id = ["code", "id"].iter().find_map(|k| text(child, k));
            match id.filter(|id| is_id(id)).zip(text(child, "name")) {
                Some(folder) => folders.push(folder),
                None => return browser,
            }
        } else {
            match file(asked, child) {
                Some(f) => files.push(f),
                None => return browser,
            }
        }
    }
    // The answer is an object, in no order: by name, as the page lists them.
    files.sort_by(|a, b| a.name.cmp(&b.name));
    folders.sort_by(|a, b| a.1.cmp(&b.1));
    let more = v
        .get("metadata")
        .and_then(|m| m.get("hasNextPage")?.as_bool())
        .unwrap_or(false);
    Answer::Contents(Contents::Folder {
        name: text(data, "name"),
        files,
        folders,
        more,
    })
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

/// The account may open it (a password's share says no).
fn allowed(v: &Value) -> bool {
    v.get("canAccess").and_then(Value::as_bool) != Some(false)
}

/// A code or an id, which goes in an address.
fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The file `v` tells, on one of the site's file hosts: the account's cookie goes there, and
/// nowhere else.
fn file(asked: &Url, v: &Value) -> Option<File> {
    let address = Url::parse(v.get("link")?.as_str()?).ok()?;
    if !is_store(&address) || address.scheme() != asked.scheme() {
        return None;
    }
    Some(File {
        id: text(v, "id").filter(|id| is_file(id))?,
        name: text(v, "name")?,
        size: v.get("size").and_then(Value::as_u64),
        md5: text(v, "md5"),
        address,
    })
}

/// The one file a share's link is for. A folder of several is Link grabber's to list (or the
/// browser's to show); an empty one lost its files, which expire.
pub(crate) fn only_file(contents: Contents) -> Result<File, Refusal> {
    let site = SITE.to_owned();
    match contents {
        Contents::File(f) => Ok(f),
        Contents::Folder {
            mut files,
            folders,
            more,
            ..
        } => match files.pop() {
            Some(f) if files.is_empty() && folders.is_empty() && !more => Ok(f),
            None if folders.is_empty() => Err(Refusal::Expired { site }),
            _ => Err(Refusal::NeedsBrowser { site }),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0";
    const TOKEN: &str = "LabAccountToken0LabAccountToken0";

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn a_shares_link_is_known() {
        for (link, id) in [
            ("https://gofile.io/d/AbC123", "AbC123"),
            ("https://www.gofile.io/d/AbC123/", "AbC123"),
            ("http://GOFILE.io/d/AbC123?x=1", "AbC123"),
            (
                "https://gofile.io/d/0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0",
                ID,
            ),
        ] {
            assert_eq!(share(&url(link)), Some(id), "{link}");
        }
        assert!(is_file(ID) && !is_file("AbC123"));
    }

    /// A file host's address, the site's other pages, and look-alike names go on as usual.
    #[test]
    fn its_files_and_other_addresses_are_left_alone() {
        for link in [
            "https://store1.gofile.io/download/web/abc/archive.rar",
            "https://gofile.io/",
            "https://gofile.io/d/",
            "https://gofile.io/d/..%2Fx",
            "https://gofile.io/myFiles",
            "https://gofile.io.example.com/d/AbC123",
            "https://notgofile.io/d/AbC123",
        ] {
            assert_eq!(share(&url(link)), None, "{link}");
        }
    }

    #[test]
    fn a_file_hosts_address_comes_from_its_files_page() {
        let page = Some(url(&format!("https://gofile.io/d/{ID}")));
        for kind in ["web", "direct", "web/direct"] {
            let link =
                format!("https://store-eu-par-1.gofile.io/download/{kind}/{ID}/a%20b.zip?x=1");
            assert_eq!(origin(&url(&link)), page, "{link}");
        }
        for link in [
            format!("https://gofile.io/download/web/{ID}/a.zip"),
            format!("https://api.gofile.io/download/web/{ID}/a.zip"),
            format!("https://store1.gofile.io.example.com/download/web/{ID}/a.zip"),
            "https://store1.gofile.io/download/web/a.zip".to_owned(),
        ] {
            assert_eq!(origin(&url(&link)), None, "{link}");
        }
    }

    #[test]
    fn the_api_is_asked_over_https_and_without_the_links_own_parts() {
        let link = url("http://user:pass@gofile.io/d/AbC123?x=1#y");
        assert_eq!(
            accounts(&link).unwrap().as_str(),
            "https://api.gofile.io/accounts"
        );
        assert_eq!(
            script(&link).unwrap().as_str(),
            "https://gofile.io/js/wt.obf.js"
        );
        assert_eq!(
            contents(&link, "AbC123", 2, 10).unwrap().as_str(),
            "https://api.gofile.io/contents/AbC123?page=2&pageSize=10&sortField=name&sortDirection=1"
        );
    }

    #[test]
    fn the_browsers_account_is_read_from_its_cookies() {
        let cookies = format!("theme=dark; {}", cookie(TOKEN));
        assert_eq!(account_of(&cookies).as_deref(), Some(TOKEN));
        assert_eq!(account_of("theme=dark; accountToken="), None);
        assert_eq!(account_of("accountToken=a b\"c;"), None);
        assert_eq!(account_of(""), None);
    }

    /// The account goes between the site's pages and file hosts, alone, and nowhere else.
    #[test]
    fn the_account_goes_to_the_sites_own_hosts_only() {
        let page = url(&format!("https://gofile.io/d/{ID}"));
        let store = url(&format!("https://store1.gofile.io/download/web/{ID}/a.zip"));
        let cookies = format!("theme=dark; {}", cookie(TOKEN));
        let to = |from: &Url, to: &str| shared_cookie(from, &url(to), &cookies);
        assert_eq!(to(&store, page.as_str()), Some(cookie(TOKEN)));
        assert_eq!(to(&page, store.as_str()), Some(cookie(TOKEN)));
        assert_eq!(shared_cookie(&store, &page, "theme=dark"), None);
        for other in [
            "http://gofile.io/d/AbC123",
            "https://example.com/d/AbC123",
            "https://gofile.io.example.com/d/AbC123",
            "https://store1.gofile.io.example.com/a.zip",
        ] {
            assert_eq!(to(&store, other), None, "{other}");
            assert_eq!(shared_cookie(&url(other), &page, &cookies), None, "{other}");
        }
    }

    #[test]
    fn a_new_accounts_token_is_read() {
        let answer = format!(r#"{{"status":"ok","data":{{"id":"x","token":"{TOKEN}"}}}}"#);
        assert_eq!(read_account(answer.as_bytes()).as_deref(), Some(TOKEN));
        for answer in [
            r#"{"status":"ok","data":{"token":"a\r\nb"}}"#,
            "<html>",
            "{}",
        ] {
            assert_eq!(read_account(answer.as_bytes()), None, "{answer}");
        }
    }

    /// The script gets the page's `navigator` and the account, makes its token at once or as a
    /// promise, and may be written for a page (no strict mode).
    #[test]
    fn the_sites_script_makes_the_website_token() {
        let parts = "[t, navigator.userAgent, navigator.language, navigator.languages.length]";
        let make = format!("{parts}.join('').replace(/[^A-Za-z0-9]/g, '')");
        for script in [
            format!("window.generateWT = function (t) {{ return {make} }}"),
            format!("function generateWT(t) {{ return {make} }}"),
            format!("self.generateWT = async (t) => {{ await null; return {make} }}"),
            format!("undeclared = 1; (function () {{ this.generateWT = (t) => {make} }})()"),
        ] {
            assert_eq!(
                website_token(&script, TOKEN, "Lab/1").as_deref(),
                Ok("LabAccountToken0LabAccountToken0Lab1enUS1"),
                "{script}"
            );
        }
    }

    /// A script that changed, fails, never ends or takes all memory gives an error, and one that
    /// makes something else than a token gives nothing to send.
    #[test]
    fn a_script_that_makes_no_token_is_an_error() {
        for script in [
            "",
            "<!DOCTYPE html>",
            "window.generateWT = 1",
            "window.generateWT = () => undefined",
            "window.generateWT = () => 'a\\r\\nCookie: x=0123456789abcdef'",
            "window.generateWT = () => { throw new Error('x') }",
            "window.generateWT = () => new Promise(() => {})",
            "window.generateWT = () => { for (;;) {} }",
            "window.generateWT = () => { let a = []; for (;;) a.push(new Array(1e5).fill(a)) }",
            "window.generateWT = () => { const f = () => f() + 1; return f() }",
        ] {
            let begun = Instant::now();
            assert!(website_token(script, TOKEN, "Lab/1").is_err(), "{script}");
            assert!(begun.elapsed() < Duration::from_secs(20), "{script}");
        }
        for name in ["require", "fetch", "XMLHttpRequest", "process", "std", "os"] {
            let script = format!("window.generateWT = () => typeof {name} + '0123456789abcdef'");
            assert_eq!(
                website_token(&script, TOKEN, "Lab/1").as_deref(),
                Ok("undefined0123456789abcdef"),
                "{name}"
            );
        }
    }

    fn told(id: &str, name: &str, link: &str) -> String {
        format!(
            r#"{{"canAccess":true,"id":"{id}","type":"file","name":"{name}","size":7,"md5":"m","link":"{link}"}}"#
        )
    }

    fn read(data: &str) -> Answer {
        let asked = url("https://api.gofile.io/contents/AbC123");
        read_contents(
            &asked,
            format!(r#"{{"status":"ok","data":{data}}}"#).as_bytes(),
        )
    }

    #[test]
    fn a_file_and_a_folder_are_read() {
        let link = format!("https://store1.gofile.io/download/web/{ID}/a.zip");
        let Answer::Contents(Contents::File(f)) = read(&told(ID, "a.zip", &link)) else {
            panic!("a file");
        };
        assert_eq!(
            (f.name.as_str(), f.size, f.address.as_str()),
            ("a.zip", Some(7), &*link)
        );
        let folder = format!(
            r#"{{"type":"folder","name":"Lab","children":{{
                "2":{},"1":{},
                "3":{{"type":"folder","id":"{ID}","code":"Sub123","name":"Extras"}}
            }}}}"#,
            told(ID, "b.zip", &link),
            told(ID, "a.zip", &link),
        );
        let Answer::Contents(Contents::Folder {
            name,
            files,
            folders,
            more,
        }) = read(&folder)
        else {
            panic!("a folder");
        };
        assert_eq!(name.as_deref(), Some("Lab"));
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["a.zip", "b.zip"]);
        assert_eq!(folders, [("Sub123".to_owned(), "Extras".to_owned())]);
        assert!(!more);
    }

    /// A folder with something this account may not open, or that isn't told as files and folders
    /// are, is left to the browser rather than listed without it.
    #[test]
    fn a_folder_never_looks_whole_without_a_part() {
        let link = format!("https://store1.gofile.io/download/web/{ID}/a.zip");
        let file = told(ID, "a.zip", &link);
        for part in [
            r#"{"type":"folder","code":"Sub123","name":"Locked","canAccess":false}"#.to_owned(),
            r#"{"type":"folder","id":"../x","name":"Odd"}"#.to_owned(),
            format!(r#"{{"type":"file","id":"{ID}","name":"no address.zip"}}"#),
            "null".to_owned(),
        ] {
            let folder =
                format!(r#"{{"type":"folder","name":"x","children":{{"1":{file},"2":{part}}}}}"#);
            assert_eq!(
                read(&folder),
                Answer::Refused(Refusal::NeedsBrowser {
                    site: SITE.to_owned()
                }),
                "{part}"
            );
        }
    }

    /// The account's cookie never goes to an address that isn't one of the site's file hosts.
    #[test]
    fn a_file_somewhere_else_is_no_file() {
        for link in [
            "https://example.com/download/web/x/a.zip",
            "https://store1.gofile.io.example.com/a.zip",
            "http://store1.gofile.io/a.zip",
            "https://gofile.io/a.zip",
            "file:///etc/passwd",
        ] {
            assert_eq!(
                read(&told(ID, "a.zip", link)),
                Answer::Refused(Refusal::NeedsBrowser {
                    site: SITE.to_owned()
                }),
                "{link}"
            );
        }
    }

    #[test]
    fn a_refusal_says_what_helps() {
        let asked = url("https://api.gofile.io/contents/AbC123");
        let read = |answer: &str| read_contents(&asked, answer.as_bytes());
        let browser = Answer::Refused(Refusal::NeedsBrowser {
            site: SITE.to_owned(),
        });
        assert_eq!(
            read(r#"{"status":"error-notFound","data":{}}"#),
            Answer::Refused(Refusal::Expired {
                site: SITE.to_owned()
            })
        );
        assert_eq!(
            read(r#"{"status":"error-wrongToken","data":{}}"#),
            Answer::WrongAccount
        );
        for answer in [
            r#"{"status":"error-notPremium","data":{}}"#,
            r#"{"status":"ok","data":{"canAccess":false,"type":"folder","password":true}}"#,
            r#"{"status":"ok","data":{"type":"folder"}}"#,
            r#"{"status":"ok"}"#,
            "[]",
            "<html>",
        ] {
            assert_eq!(read(answer), browser, "{answer}");
        }
    }

    #[test]
    fn a_link_is_for_a_folders_only_file() {
        let link = format!("https://store1.gofile.io/download/web/{ID}/a.zip");
        let file = told(ID, "a.zip", &link);
        let of = |children: &str| {
            let folder = format!(r#"{{"type":"folder","name":"x","children":{{{children}}}}}"#);
            match read(&folder) {
                Answer::Contents(c) => only_file(c).map(|f| f.name),
                other => panic!("{other:?}"),
            }
        };
        let sub = r#""s":{"type":"folder","code":"Sub123","name":"Extras"}"#;
        assert_eq!(of(&format!(r#""a":{file}"#)).as_deref(), Ok("a.zip"));
        assert!(matches!(of(""), Err(Refusal::Expired { .. })));
        for several in [
            format!(r#""a":{file},"b":{file}"#),
            format!(r#""a":{file},{sub}"#),
            sub.to_owned(),
        ] {
            assert!(
                matches!(of(&several), Err(Refusal::NeedsBrowser { .. })),
                "{several}"
            );
        }
    }
}
