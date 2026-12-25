//! Fake file hosts for the engine's tests: Gofile, Filekeeper, FileMirage, AkiraBox, Buzzheavier
//! and Viking File. Their host names are told apart by the `Host` header (the tests resolve them
//! to the lab server, `HOSTS`), and each answers as the site does (seen 2026-12-26):
//!
//! - Gofile: a share's page downloads only with its scripts; the API gives a guest account, and a
//!   share's contents to who sends the account's token with the website token that the site's own
//!   script makes of it (for the same User-Agent and language); a file host gives a file for the
//!   account's cookie and leads back to the file's page without it.
//! - Filekeeper: a file's page leads to `/download`, whose form (or the same fields in a query)
//!   leads to the file's address; a wrong code is told on a web page answered 200.
//! - FileMirage: a file's page holds its button's address, which leads to a file host.
//! - AkiraBox, Buzzheavier, Viking File: a page that wants a person in a browser. AkiraBox's
//!   button's address, once expired, leads back to the file's page.
//!
//! The pages, the script and the answers are written here, not copied from the sites. A code says
//! what it is: a letter and the file's size in KiB ([`gofile`], [`filekeeper`], [`filemirage`]).

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::HttpBody;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::server::{LogEntry, Shared, serve};

pub const GOFILE: &str = "gofile.io";
pub const GOFILE_API: &str = "api.gofile.io";
pub const GOFILE_STORE: &str = "store1.gofile.io";
pub const FILEKEEPER: &str = "filekeeper.net";
pub const FILEKEEPER_STORE: &str = "edge01.fetchio.cc";
pub const FILEMIRAGE: &str = "filemirage.com";
pub const FILEMIRAGE_STORE: &str = "store1.filemirage.com";
pub const AKIRABOX: &str = "akirabox.to";
pub const AKIRABOX_STORE: &str = "files.akira-lab.test";
pub const BUZZHEAVIER: &str = "buzzheavier.com";
pub const VIKING: &str = "vikingfile.com";
pub const VIKING_TODAY: &str = "vik1ngf1le.online";
/// The host names the fake sites answer on: resolve them to the lab server.
pub const HOSTS: [&str; 12] = [
    GOFILE,
    GOFILE_API,
    GOFILE_STORE,
    FILEKEEPER,
    FILEKEEPER_STORE,
    FILEMIRAGE,
    FILEMIRAGE_STORE,
    AKIRABOX,
    AKIRABOX_STORE,
    BUZZHEAVIER,
    VIKING,
    VIKING_TODAY,
];

/// The content seed of every file of these hosts (`content::fill`).
pub const SEED: u64 = 2026;
/// The name a single file is served under.
pub const FILE_NAME: &str = "Lab file.bin";
/// A Gofile account of a user's own, which opens [`GOFILE_PRIVATE`] too.
pub const GOFILE_USER: &str = "labuser0000000000000000000000000";
/// A Gofile account that ends with its first request to a file host, itself cut after 1 MiB.
pub const GOFILE_ONCE: &str = "labonce0000000000000000000000000";
/// A share only [`GOFILE_USER`] may open (a password's, to everyone else), and so its file
/// ([`gofile_private`]).
pub const GOFILE_PRIVATE: &str = "P0000064";

/// The name in a file host's address that ends with its first request, cut after 1 MiB: the
/// file's page gives another.
pub const GOFILE_MOVES: &str = "moves.bin";

/// A Gofile share's code: `S`, one file; `O`, a folder with one file in it, each of `kib` KiB;
/// `F`, a folder with that many files and a subfolder with one more; `E`, an empty folder.
pub fn gofile(kind: char, kib: u32) -> String {
    format!("{kind}{kib:07}")
}

/// A Gofile file's id: its size and which of its folder's files it is.
pub fn gofile_file(kib: u32, n: u32) -> String {
    format!("{kib:08x}-0000-4000-8000-{n:012x}")
}

/// A Filekeeper file's code; `brief`: each of its addresses answers two requests only.
pub fn filekeeper(kib: u32, brief: bool) -> String {
    format!("k{kib:07}{}", if brief { "once" } else { "live" })
}

/// A FileMirage file's code; `brief` as [`filekeeper`]'s.
pub fn filemirage(kib: u32, brief: bool) -> String {
    format!("{}{kib:07}", if brief { 'b' } else { 'm' })
}

/// The id of a file only [`GOFILE_USER`] gets.
pub fn gofile_private(kib: u32) -> String {
    gofile_file(kib, PRIVATE)
}

const PRIVATE: u32 = 0xffff;

/// A private file's id, asked as another account than the one that may have it.
fn kept_from(id: &str, token: &str) -> bool {
    id.ends_with(&format!("{PRIVATE:012x}")) && token != GOFILE_USER
}

/// The website token Gofile's script (`SCRIPT`) makes of an account's token for a browser.
fn website_token(account: &str, agent: &str, language: &str) -> String {
    let text = format!("{account}::{agent}::{language}");
    (0..8u32)
        .map(|n| {
            let h = text.bytes().fold(2_166_136_261 ^ n, |h, b| {
                (h ^ u32::from(b)).wrapping_mul(16_777_619)
            });
            format!("{h:08x}")
        })
        .collect()
}

/// What [`website_token`] does, as Gofile's page loads it.
const SCRIPT: &str = "(function(){var u=navigator.userAgent,l=navigator.language;\
function h(s,n){var a=2166136261^n;for(var i=0;i<s.length;i++){a^=s.charCodeAt(i);\
a=Math.imul(a,16777619)}return('00000000'+(a>>>0).toString(16)).slice(-8)}\
window.generateWT=function(t){var s=t+'::'+u+'::'+l,o='';for(var n=0;n<8;n++)o+=h(s,n);return o}})();";

/// An address that ends on the way: two requests, each cut after 1 MiB.
const BRIEF: &str = "&uses=2&drop_after=1M";

/// Each address given is one of its own, as the sites' are.
static ISSUED: AtomicU64 = AtomicU64::new(1);

fn issue() -> u64 {
    ISSUED.fetch_add(1, Ordering::Relaxed)
}

/// The size a code says after its letter.
fn kib(code: &str) -> Option<u32> {
    code.get(1..8)?.parse().ok()
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
}

/// The account the request's cookie names, one the site knows.
fn cookie_account(headers: &HeaderMap) -> Option<&str> {
    text(headers, "cookie")
        .split(';')
        .find_map(|c| c.trim().strip_prefix("accountToken="))
}

/// An account this server knows: the user's, a guest's it made, the brief one until its end.
fn account(shared: &Shared, token: &str) -> bool {
    token == GOFILE_USER || shared.used(token) != (token == GOFILE_ONCE)
}

/// Every request on these sites' host names (`server::by_host`), `body` the request's.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn handle(
    shared: Arc<Shared>,
    peer: SocketAddr,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: &[u8],
    host: &str,
    port: &str,
) -> Response {
    let path = uri.path().to_owned();
    let query = uri.query().unwrap_or_default().to_owned();
    let logged = uri.query().map(str::to_owned);
    let entry = shared.begin(peer, &method, path.clone(), logged, &headers, body);
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let file = |size: u32, more: &str| (format!("{size}K"), format!("seed={SEED}{more}"));
    match (host, segs.as_slice()) {
        (GOFILE, ["js", "wt.obf.js"]) => answer(
            StatusCode::OK,
            "application/javascript",
            SCRIPT,
            shared,
            entry,
        ),
        (GOFILE, ["d", _]) => page("Gofile", "<div id=\"index_main\"></div>", shared, entry),
        (GOFILE_API, ["accounts"]) if method == Method::POST => {
            let token = format!("labguest{:024}", issue());
            shared.first_use(&token);
            let v = json!({ "status": "ok", "data": { "id": "lab", "token": token } });
            api(StatusCode::OK, &v, shared, entry)
        }
        (GOFILE_API, ["contents", id]) => {
            let token = text(&headers, "authorization")
                .strip_prefix("Bearer ")
                .unwrap_or_default();
            let language = text(&headers, "accept-language");
            let (status, v) = if !account(&shared, token) {
                (
                    StatusCode::UNAUTHORIZED,
                    json!({ "status": "error-wrongToken", "data": {} }),
                )
            } else if text(&headers, "x-website-token")
                != website_token(token, text(&headers, "user-agent"), language)
            {
                (
                    StatusCode::UNAUTHORIZED,
                    json!({ "status": "error-notPremium", "data": {} }),
                )
            } else {
                (StatusCode::OK, contents(id, token, port))
            };
            api(status, &v, shared, entry)
        }
        (GOFILE_STORE, ["download", "web", id, name]) => {
            let size = id.get(..8).and_then(|s| u32::from_str_radix(s, 16).ok());
            let token =
                cookie_account(&headers).filter(|t| account(&shared, t) && !kept_from(id, t));
            // An old address of a file, which moves away after one request too.
            let moves = *name == GOFILE_MOVES;
            match (token, size) {
                (Some(_), Some(_)) if moves && !shared.first_use(&path) => {}
                (Some(token), Some(size)) => {
                    let once = token == GOFILE_ONCE && shared.first_use(token);
                    let cut = if once || moves { "&drop_after=1M" } else { "" };
                    let (size, q) = file(size, cut);
                    return serve(shared, entry, &method, &size, Some(FILE_NAME), &q).await;
                }
                _ => {}
            }
            redirect(&format!("http://{GOFILE}:{port}/d/{id}"), shared, entry)
        }
        (FILEKEEPER, ["download"]) => {
            let form = match method {
                Method::POST => String::from_utf8_lossy(body).into_owned(),
                _ => query,
            };
            let field = |name: &str| {
                url::form_urlencoded::parse(form.as_bytes())
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.into_owned())
            };
            let code = field("id").filter(|_| field("op").as_deref() == Some("download2"));
            let Some(code) = code else {
                return not_found("FileKeeper", shared, entry);
            };
            let inside = match code.as_str() {
                "passwordfile" => {
                    "<div data-has-password=\"true\" data-has-captcha=\"false\"></div>"
                }
                "captchafile0" => {
                    "<div data-has-password=\"false\" data-has-captcha=\"true\"></div>"
                }
                "maintenance0" => {
                    "<div class=\"t\"><svg></svg> Error</div>\n<p class=\"m\">This server is in \
                     maintenance mode. Refresh this page in some minutes.</p>"
                }
                c if c.starts_with('k') && kib(c).is_some() => {
                    let to = format!("http://{FILEKEEPER_STORE}:{port}/f/{}-{c}?ex=1", issue());
                    return redirect(&to, shared, entry);
                }
                _ => "<div class=\"t\"><svg></svg> Error</div>\n<p class=\"m\">No such file</p>",
            };
            page("FileKeeper", inside, shared, entry)
        }
        (FILEKEEPER, [code, ..]) if code.len() == 12 => redirect(
            &format!("http://{FILEKEEPER}:{port}/download"),
            shared,
            entry,
        ),
        (FILEKEEPER_STORE, ["f", ticket]) => match ticket.split_once('-') {
            Some((_, code)) if kib(code).is_some() => {
                let more = if code.ends_with("once") { BRIEF } else { "" };
                let (size, q) = file(kib(code).unwrap_or(0), more);
                serve(shared, entry, &method, &size, Some(FILE_NAME), &q).await
            }
            _ => not_found("", shared, entry),
        },
        (FILEMIRAGE, ["file", "direct", id]) => {
            let to = format!("http://{FILEMIRAGE_STORE}:{port}/f/{id}");
            redirect(&to, shared, entry)
        }
        (FILEMIRAGE, ["file", "nobutton"]) => page("FileMirage", "<p>Sign in</p>", shared, entry),
        (FILEMIRAGE, ["file", code]) if kib(code).is_some() => {
            let brief = u32::from(code.starts_with('b'));
            let inside = format!(
                "<a href=\"#\" class=\"btn-dl\">Download</a><script>document.querySelector('.btn-dl')\
                 .onclick = e => {{ window .location.href = \"http://{FILEMIRAGE}:{port}/file/direct/\
                 {:08x}-000{brief}-4000-8000-{:012x}\" }}</script>",
                kib(code).unwrap_or(0),
                issue()
            );
            page("FileMirage", &inside, shared, entry)
        }
        (FILEMIRAGE_STORE, ["f", id]) => {
            match id.get(..8).and_then(|s| u32::from_str_radix(s, 16).ok()) {
                Some(size) => {
                    let more = match id.get(9..13) {
                        Some("0001") => BRIEF,
                        _ => "",
                    };
                    let (size, q) = file(size, more);
                    serve(shared, entry, &method, &size, Some(FILE_NAME), &q).await
                }
                None => not_found("", shared, entry),
            }
        }
        (AKIRABOX, [_, "file"]) => page("AkiraBox", "<button>Download</button>", shared, entry),
        (AKIRABOX, ["download", ticket, _]) => {
            let to = match ticket.strip_prefix("live") {
                Some(size) => format!("http://{AKIRABOX_STORE}:{port}/{size}"),
                None => format!("http://{AKIRABOX}:{port}/Lab4cRcOdE12/file?link=moved"),
            };
            redirect(&to, shared, entry)
        }
        (AKIRABOX_STORE, [size]) => {
            let (size, q) = file(size.parse().unwrap_or(0), "");
            serve(shared, entry, &method, &size, Some(FILE_NAME), &q).await
        }
        (VIKING, ["f", code]) => redirect(
            &format!("http://{VIKING_TODAY}:{port}/f/{code}"),
            shared,
            entry,
        ),
        (VIKING_TODAY | BUZZHEAVIER, _) => {
            page("Lab file.bin", "<div id=\"captcha\"></div>", shared, entry)
        }
        _ => not_found("", shared, entry),
    }
}

/// What Gofile's API says the share or file `id` holds, to the account `token`.
fn contents(id: &str, token: &str, port: &str) -> serde_json::Value {
    let file = |id: String, name: &str, size: u32| {
        json!({
            "canAccess": true, "id": id, "type": "file", "name": name, "size": u64::from(size) << 10,
            "mimetype": "application/octet-stream",
            "link": format!("http://{GOFILE_STORE}:{port}/download/web/{id}/{}", name.replace(' ', "%20")),
        })
    };
    let folder = |id: &str, children: Vec<serde_json::Value>| {
        let children: serde_json::Map<_, _> = children
            .into_iter()
            .map(|c| (c["id"].as_str().unwrap_or_default().to_owned(), c))
            .collect();
        json!({
            "canAccess": true, "id": "0000", "type": "folder", "name": id, "code": id,
            "childrenCount": children.len(), "children": children,
        })
    };
    let data = match (id.chars().next(), id.len()) {
        _ if (id == GOFILE_PRIVATE && token != GOFILE_USER) || kept_from(id, token) => {
            json!({ "canAccess": false, "id": id, "type": "folder", "password": true, "passwordStatus": "passwordRequired" })
        }
        (_, 36) => match id.get(..8).and_then(|s| u32::from_str_radix(s, 16).ok()) {
            Some(size) => file(id.to_owned(), FILE_NAME, size),
            None => return json!({ "status": "error-notFound", "data": {} }),
        },
        (Some(kind @ ('S' | 'P')), 8) if kib(id).is_some() => {
            let size = kib(id).unwrap_or(0);
            let n = if kind == 'P' { PRIVATE } else { 0 };
            file(gofile_file(size, n), FILE_NAME, size)
        }
        (Some('O'), 8) if kib(id).is_some() => {
            let size = kib(id).unwrap_or(0);
            folder(id, vec![file(gofile_file(size, 0), FILE_NAME, size)])
        }
        (Some('F'), 8) if kib(id).is_some() => {
            let mut inside: Vec<_> = (1..=kib(id).unwrap_or(0))
                .map(|n| file(gofile_file(64 * n, n), &format!("part {n}.bin"), 64 * n))
                .collect();
            inside.push(json!({
                "canAccess": true, "id": "1111", "type": "folder", "name": "Extras", "code": "O0000032",
            }));
            folder(id, inside)
        }
        (Some('E'), 8) => folder(id, Vec::new()),
        _ => return json!({ "status": "error-notFound", "data": {} }),
    };
    json!({
        "status": "ok", "data": data,
        "metadata": { "totalPages": 1, "page": 1, "hasNextPage": false },
    })
}

fn page(title: &str, inside: &str, shared: Arc<Shared>, entry: LogEntry) -> Response {
    let html = format!(
        "<!DOCTYPE html><html><head><title>{title}</title></head><body>{inside}</body></html>"
    );
    answer(
        StatusCode::OK,
        "text/html; charset=UTF-8",
        &html,
        shared,
        entry,
    )
}

fn not_found(site: &str, shared: Arc<Shared>, entry: LogEntry) -> Response {
    let html = format!("<!DOCTYPE html><html><head><title>404 | {site}</title></head></html>");
    answer(StatusCode::NOT_FOUND, "text/html", &html, shared, entry)
}

fn api(
    status: StatusCode,
    v: &serde_json::Value,
    shared: Arc<Shared>,
    entry: LogEntry,
) -> Response {
    answer(status, "application/json", &v.to_string(), shared, entry)
}

fn redirect(to: &str, shared: Arc<Shared>, entry: LogEntry) -> Response {
    shared.record(entry, 302, "redirect");
    (StatusCode::FOUND, [(header::LOCATION, to.to_owned())]).into_response()
}

fn answer(
    status: StatusCode,
    content_type: &'static str,
    body: &str,
    shared: Arc<Shared>,
    mut entry: LogEntry,
) -> Response {
    let resp = (
        status,
        [(header::CONTENT_TYPE, content_type)],
        body.to_owned(),
    )
        .into_response();
    let len = resp.body().size_hint().exact().unwrap_or(0);
    entry.body_len = len;
    entry.bytes_sent = len;
    shared.record(entry, status.as_u16(), "page");
    resp
}
