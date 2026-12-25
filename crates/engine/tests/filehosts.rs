//! File hosts' links against the lab's fake ones (`mdm_labserver::filehosts`): their host names
//! resolve to the lab server, which answers as the sites do, over plain http on the lab's port.
//! Every one of these links is a web page: MDM saved that page under the file's name and called
//! the download complete. Gofile's, Filekeeper's and FileMirage's now give the file; AkiraBox's,
//! Buzzheavier's and Viking File's, whose pages want a person in a browser, say so.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mdm_engine::cookies::CookieJar;
use mdm_engine::hub::{self, Apis, HubError, Package, Site, Source};
use mdm_engine::{Destination, Download, Error, Options, Refusal, Request};
use mdm_labserver::{Config, LabServer, LogEntry, content, filehosts as lab};
use reqwest::header::{COOKIE, HeaderMap, HeaderValue};
use url::Url;

async fn server() -> LabServer {
    LabServer::start(Config::default()).await.unwrap()
}

/// The sites' hosts at the lab server.
fn opts() -> Options {
    Options {
        hosts: lab::HOSTS
            .iter()
            .map(|h| (h.to_string(), vec!["127.0.0.1".parse().unwrap()]))
            .collect(),
        retry_delay: Duration::from_millis(50),
        ..Options::default()
    }
}

fn at(s: &LabServer, host: &str, path: &str) -> Url {
    format!("http://{host}:{}{path}", s.addr().port())
        .parse()
        .unwrap()
}

fn cookie(account: &str) -> HeaderMap {
    let v = HeaderValue::from_str(&format!("theme=dark; accountToken={account}")).unwrap();
    [(COOKIE, v)].into_iter().collect()
}

async fn get(url: &Url, headers: HeaderMap, dir: &Path, opts: Options) -> Result<PathBuf, Error> {
    let request = Request {
        url: url.clone(),
        headers,
        dest: Destination::Dir(dir.to_owned()),
    };
    let out = Download::start(request, opts).wait().await?;
    Ok(out.path)
}

/// The fake sites' file of `kib` KiB, byte for byte, under the name its host gives it.
fn check(path: &Path, kib: usize) {
    let data = std::fs::read(path).unwrap();
    let mut want = vec![0; kib << 10];
    content::fill(lab::SEED, 0, &mut want);
    assert_eq!(data.len(), want.len(), "{}", path.display());
    assert!(data == want, "content mismatch: {}", path.display());
    assert_eq!(path.file_name().unwrap(), lab::FILE_NAME);
}

/// The log once the server has logged every request, the bodies the client dropped too.
async fn log(s: &LabServer) -> Vec<LogEntry> {
    tokio::time::timeout(Duration::from_secs(20), s.settled())
        .await
        .expect("the lab server settles");
    s.log()
}

fn on(e: &LogEntry, host: &str) -> bool {
    e.host
        .as_deref()
        .is_some_and(|h| h.split(':').next() == Some(host))
}

async fn refused(url: &Url, headers: HeaderMap) -> Refusal {
    let dir = tempfile::tempdir().unwrap();
    let r = get(url, headers, dir.path(), opts()).await;
    let left = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(left, 0, "{url}: nothing is saved in the file's place");
    match r {
        Err(Error::Refused(r)) => r,
        other => panic!("{url}: {other:?}"),
    }
}

fn needs_browser(site: &str) -> Refusal {
    Refusal::NeedsBrowser {
        site: site.to_owned(),
    }
}

fn expired(site: &str) -> Refusal {
    Refusal::Expired {
        site: site.to_owned(),
    }
}

/// A share of one file, a folder with one file in it and a file's own page each give the file,
/// over several connections; so does a file host's address without its account's cookie, which
/// leads back to the page. One guest account serves them all.
#[tokio::test]
async fn a_gofile_link_gives_its_file() {
    let s = server().await;
    let id = lab::gofile_file(4096, 0);
    for url in [
        at(&s, lab::GOFILE, &format!("/d/{}", lab::gofile('S', 4096))),
        at(&s, lab::GOFILE, &format!("/d/{}", lab::gofile('O', 4096))),
        at(&s, lab::GOFILE, &format!("/d/{id}")),
        at(&s, lab::GOFILE_STORE, &format!("/download/web/{id}/x.bin")),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = get(&url, HeaderMap::new(), dir.path(), opts())
            .await
            .unwrap_or_else(|e| panic!("{url}: {e}"));
        check(&path, 4096);
    }
    let log = log(&s).await;
    let accounts = log.iter().filter(|e| e.path == "/accounts").count();
    assert_eq!(accounts, 1, "one guest account for them all");
    let parts = log
        .iter()
        .filter(|e| on(e, lab::GOFILE_STORE) && e.status == 206)
        .count();
    assert!(parts >= 8, "several connections each, {parts} ranges");
}

/// The browser's own account opens what a guest's can't, and no guest account is made for it.
#[tokio::test]
async fn a_gofile_link_uses_the_browsers_account() {
    let s = server().await;
    let url = at(&s, lab::GOFILE, &format!("/d/{}", lab::GOFILE_PRIVATE));
    assert_eq!(
        refused(&url, HeaderMap::new()).await,
        needs_browser("Gofile")
    );
    s.clear_log();
    let dir = tempfile::tempdir().unwrap();
    let path = get(&url, cookie(lab::GOFILE_USER), dir.path(), opts())
        .await
        .unwrap();
    check(&path, 64);
    assert!(log(&s).await.iter().all(|e| e.path != "/accounts"));
}

/// A file host's requests with the account `token`, and with no other beside it.
fn asked_as(log: &[LogEntry], token: &str) -> usize {
    let of = |e: &&LogEntry| {
        let cookies = e.cookie.as_deref().unwrap_or_default();
        on(e, lab::GOFILE_STORE)
            && cookies.matches("accountToken=").count() == 1
            && cookies.contains(token)
    };
    log.iter().filter(of).count()
}

/// The browser's account ends on the way, of a file's page and of its file host's address: a
/// guest's gets the rest, though the file's address stays the same.
#[tokio::test]
async fn a_gofile_download_goes_on_when_its_account_ends() {
    let id = lab::gofile_file(4096, 0);
    for (host, path) in [
        (lab::GOFILE, format!("/d/{id}")),
        (lab::GOFILE_STORE, format!("/download/web/{id}/x.bin")),
    ] {
        let s = server().await;
        let dir = tempfile::tempdir().unwrap();
        let url = at(&s, host, &path);
        let path = get(&url, cookie(lab::GOFILE_ONCE), dir.path(), opts())
            .await
            .unwrap_or_else(|e| panic!("{url}: {e}"));
        check(&path, 4096);
        let log = log(&s).await;
        assert_eq!(log.iter().filter(|e| e.path == "/accounts").count(), 1);
        assert!(asked_as(&log, "labguest") > 0, "{url}");
    }
}

/// A file only the browser's account may have goes on with that account when its address ends.
#[tokio::test]
async fn a_gofile_download_keeps_the_browsers_account() {
    let s = server().await;
    let id = lab::gofile_private(4096);
    let path = format!("/download/web/{id}/{}", lab::GOFILE_MOVES);
    let url = at(&s, lab::GOFILE_STORE, &path);
    let dir = tempfile::tempdir().unwrap();
    let path = get(&url, cookie(lab::GOFILE_USER), dir.path(), opts())
        .await
        .unwrap();
    check(&path, 4096);
    let log = log(&s).await;
    assert!(log.iter().all(|e| e.path != "/accounts"));
    let contents = format!("/contents/{id}");
    assert!(log.iter().any(|e| e.path == contents));
}

/// A browser signed out since: its account, given for the whole site, isn't sent beside the
/// guest's that takes its place. The session's guest account may have ended too.
#[tokio::test]
async fn a_gofile_link_replaces_accounts_that_ended() {
    let first = server().await;
    let addr = first.addr();
    let link = format!("/d/{}", lab::gofile('S', 64));
    let dir = tempfile::tempdir().unwrap();
    let url = at(&first, lab::GOFILE, &link);
    get(&url, HeaderMap::new(), dir.path(), opts())
        .await
        .unwrap();
    drop(first);
    // Another server there knows none of the first one's accounts.
    let config = || Config {
        bind: addr,
        ..Config::default()
    };
    // Its port is free once its task is gone.
    let s = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match LabServer::start(config()).await {
                Ok(s) => break s,
                Err(_) => tokio::task::yield_now().await,
            }
        }
    })
    .await
    .expect("the first server's port");
    let jar = CookieJar::new();
    let ended = "labended000000000000000000000000";
    assert!(jar.add_browser("accountToken", ended, "gofile.io", false, "/", false, None));
    let opts = Options {
        cookie_jar: Some(Arc::new(jar)),
        ..opts()
    };
    let dir = tempfile::tempdir().unwrap();
    let path = get(&url, HeaderMap::new(), dir.path(), opts).await.unwrap();
    check(&path, 64);
    let log = log(&s).await;
    let contents = log.iter().filter(|e| e.path.starts_with("/contents/"));
    assert_eq!(
        contents.count(),
        3,
        "the browser's, the session's, a new one"
    );
    assert_eq!(asked_as(&log, ended), 0);
    assert!(asked_as(&log, "labguest") > 0);
}

#[tokio::test]
async fn a_gofile_link_that_gives_no_file_says_why() {
    let s = server().await;
    for (code, why) in [
        ("zzzzzzzz".to_owned(), expired("Gofile")),
        (lab::gofile('E', 0), expired("Gofile")),
        // Several files are Link grabber's to list, or the browser's.
        (lab::gofile('F', 2), needs_browser("Gofile")),
    ] {
        let url = at(&s, lab::GOFILE, &format!("/d/{code}"));
        assert_eq!(refused(&url, HeaderMap::new()).await, why, "{code}");
    }
}

async fn list(s: &LabServer, code: &str) -> Result<Package, HubError> {
    let source = Source::of(&at(s, lab::GOFILE, &format!("/d/{code}"))).expect("a share's link");
    assert_eq!(source.site(), Site::Gofile);
    hub::list_from(&source, &Apis::default(), HeaderMap::new(), &opts()).await
}

/// Link grabber's listing: a folder's files and its subfolder's, each with its size and an
/// address of its own that downloads it.
#[tokio::test]
async fn a_gofile_folder_is_listed() {
    let s = server().await;
    let p = list(&s, &lab::gofile('F', 2)).await.unwrap();
    assert_eq!((p.site, p.capped, p.refused), (Site::Gofile, false, 0));
    let mut files: Vec<(String, Option<u64>)> = p
        .files
        .iter()
        .map(|f| {
            let path = [f.folders.clone(), vec![f.name.clone()]].concat();
            (path.join("/"), f.size)
        })
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            ("Extras/Lab file.bin".to_owned(), Some(32 << 10)),
            ("part 1.bin".to_owned(), Some(64 << 10)),
            ("part 2.bin".to_owned(), Some(128 << 10)),
        ]
    );
    for f in &p.files {
        assert!(Source::of(&f.url).is_none(), "{}: a file", f.url);
        let dir = tempfile::tempdir().unwrap();
        let path = get(&f.url, HeaderMap::new(), dir.path(), opts())
            .await
            .unwrap();
        check(&path, (f.size.unwrap() >> 10) as usize);
    }
    // One file shared by itself, and one that is gone.
    let one = list(&s, &lab::gofile('S', 64)).await.unwrap();
    assert_eq!(one.files.len(), 1);
    assert_eq!(one.files[0].name, lab::FILE_NAME);
    let e = list(&s, "zzzzzzzz").await.unwrap_err();
    assert!(matches!(e, HubError::NotFound(Site::Gofile)), "{e:?}");
}

/// A Filekeeper page's link gives the file, with or without the file's name in it.
#[tokio::test]
async fn a_filekeeper_link_gives_its_file() {
    let s = server().await;
    let code = lab::filekeeper(4096, false);
    for path in [format!("/{code}"), format!("/{code}/Lab%20file.bin")] {
        let dir = tempfile::tempdir().unwrap();
        let url = at(&s, lab::FILEKEEPER, &path);
        let path = get(&url, HeaderMap::new(), dir.path(), opts())
            .await
            .unwrap_or_else(|e| panic!("{url}: {e}"));
        check(&path, 4096);
    }
}

#[tokio::test]
async fn a_filekeeper_link_that_gives_no_file_says_why() {
    let s = server().await;
    let again = Refusal::NotTaken {
        site: "Filekeeper".to_owned(),
    };
    for (code, why) in [
        ("zzzzzzzzzzzz", expired("Filekeeper")),
        ("passwordfile", needs_browser("Filekeeper")),
        ("captchafile0", needs_browser("Filekeeper")),
        ("maintenance0", again),
    ] {
        let url = at(&s, lab::FILEKEEPER, &format!("/{code}/x.zip"));
        assert_eq!(refused(&url, HeaderMap::new()).await, why, "{code}");
    }
}

/// A FileMirage page's button is pressed; a page that is gone or has no button says so.
#[tokio::test]
async fn a_filemirage_link_gives_its_file() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let url = at(
        &s,
        lab::FILEMIRAGE,
        &format!("/file/{}", lab::filemirage(4096, false)),
    );
    let path = get(&url, HeaderMap::new(), dir.path(), opts())
        .await
        .unwrap();
    check(&path, 4096);
    for (code, why) in [
        ("zzzzzzzz", expired("FileMirage")),
        ("nobutton", needs_browser("FileMirage")),
    ] {
        let url = at(&s, lab::FILEMIRAGE, &format!("/file/{code}"));
        assert_eq!(refused(&url, HeaderMap::new()).await, why, "{code}");
    }
}

/// A file's address that stops working on the way (each answers two requests here): the link
/// gives a fresh one, and the download goes on.
#[tokio::test]
async fn an_address_that_ends_is_asked_for_again() {
    let s = server().await;
    let mirage = format!("/file/{}", lab::filemirage(4096, true));
    let keeper = format!("/{}", lab::filekeeper(4096, true));
    // The browser's own download, of the button's address: the tab it came from gives another.
    let sent = "/f/00001000-0001-4000-8000-00000000ffff".to_owned();
    let page = at(&s, lab::FILEMIRAGE, &mirage);
    for (host, path) in [
        (lab::FILEMIRAGE, mirage),
        (lab::FILEKEEPER, keeper),
        (lab::FILEMIRAGE_STORE, sent),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let url = at(&s, host, &path);
        let opts = Options {
            max_connections: 2,
            page: (host == lab::FILEMIRAGE_STORE).then(|| page.clone()),
            ..opts()
        };
        let path = get(&url, HeaderMap::new(), dir.path(), opts)
            .await
            .unwrap_or_else(|e| panic!("{url}: {e}"));
        check(&path, 4096);
    }
    let log = log(&s).await;
    for host in [lab::FILEMIRAGE_STORE, lab::FILEKEEPER_STORE] {
        assert!(
            log.iter().any(|e| on(e, host) && e.status == 403),
            "{host}: an address ended"
        );
        let mut asked: Vec<&str> = log
            .iter()
            .filter(|e| on(e, host))
            .map(|e| &*e.path)
            .collect();
        asked.sort();
        asked.dedup();
        assert!(asked.len() > 1, "{host}: a fresh one was given");
    }
}

/// Pages that want a person in a browser are never saved, nor asked for: MDM says what to do.
#[tokio::test]
async fn a_page_for_a_person_is_left_to_the_browser() {
    let s = server().await;
    for (host, path, site) in [
        (lab::AKIRABOX, "/Lab4cRcOdE12/file", "AkiraBox"),
        (lab::BUZZHEAVIER, "/lab4crcode12", "Buzzheavier"),
        (lab::VIKING, "/f/LabCode123", "Viking File"),
        (lab::VIKING_TODAY, "/f/LabCode123", "Viking File"),
    ] {
        let url = at(&s, host, path);
        assert_eq!(
            refused(&url, HeaderMap::new()).await,
            needs_browser(site),
            "{url}"
        );
    }
    assert!(log(&s).await.is_empty(), "none of the pages is asked for");
}

/// AkiraBox's button's address, handed over by the browser, gives the file; once it expired it
/// leads back to the file's page, which is not the file.
#[tokio::test]
async fn an_akirabox_address_gives_the_file_until_it_expires() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let live = at(&s, lab::AKIRABOX, "/download/live4096/file.bin");
    let path = get(&live, HeaderMap::new(), dir.path(), opts())
        .await
        .unwrap();
    check(&path, 4096);
    let old = at(&s, lab::AKIRABOX, "/download/gone/file.bin");
    assert_eq!(
        refused(&old, HeaderMap::new()).await,
        needs_browser("AkiraBox")
    );
}
