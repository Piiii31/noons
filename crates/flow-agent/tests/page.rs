//! Fetching a page without a browser: what is read of it, and where nobody is led to.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_agent::page::{fetched, Fetched};
use flow_agent::permit::Verdict;

const TIME: Duration = Duration::from_secs(5);

/// A server that has an answer for each path. Gives its port, and what it is asked for.
fn serves(answers: Vec<(&'static str, String, Vec<u8>)>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    std::thread::spawn(move || {
        for mut stream in door.incoming().flatten() {
            let rows = BufReader::new(stream.try_clone().unwrap()).lines();
            let rows: Vec<String> = rows
                .map_while(Result::ok)
                .take_while(|row| !row.is_empty())
                .collect();
            let path = rows[0].split(' ').nth(1).unwrap().to_string();
            log.lock().unwrap().push(path.clone());
            let (_, head, body) = answers.iter().find(|(at, ..)| *at == path).unwrap();
            let _ = write!(
                stream,
                "HTTP/1.1 {head}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
    });
    (port, asked)
}

fn page(head: &str, body: impl AsRef<[u8]>) -> (String, Vec<u8>) {
    let head = format!("200 OK\r\nContent-Type: {head}");
    (head, body.as_ref().to_vec())
}

fn any(_: &str) -> Verdict {
    Verdict::Allow
}

fn fetch(port: u16, path: &str) -> Result<Fetched, String> {
    fetched(&format!("http://127.0.0.1:{port}{path}"), any, TIME)
}

#[test]
fn a_page_gives_its_name_its_day_and_its_words() {
    let html = r#"<!doctype html><html><head><title> Cars in
        Tunis </title><style>p{}</style>
        <script type="application/ld+json">{"datePublished": "2026-11-02T08:00:00Z", "dateModified":"2026-12-20"}</script>
        </head><body><nav><a href="/">Home</a></nav>
        <!-- <p>not said</p> --><noscript>Turn it on</noscript>
        <main><h1>Kia Picanto</h1><p>The best <b>price</b>
        is 62&nbsp;TND &agrave; day.</p>
        <table><tr><td>Deposit</td><td>900 TND</td></tr><tr><td>Doors</td><td>5</td></tr></table>
        <pre>one
  two</pre></main></body></html>"#;
    let (head, body) = page("text/html; charset=utf-8", html);
    let (plain, words) = page("text/plain", "a < b\n");
    let (file, bytes) = page("application/pdf", b"%PDF-1.7");
    // As old pages are written: it says so only in itself.
    let (old, latin) = page("text/html", b"<p>caf\xe9</p>");
    let (port, _) = serves(vec![
        ("/cars", head, body),
        ("/note", plain, words),
        ("/file", file, bytes),
        ("/old", old, latin),
        (
            "/gone",
            "404 Not Found\r\nContent-Type: text/html".into(),
            b"<p>No such page</p>".to_vec(),
        ),
    ]);

    let cars = fetch(port, "/cars").unwrap();

    assert_eq!(cars.title, "Cars in Tunis");
    assert_eq!((cars.status, cars.date.as_str()), (200, "2026-12-20"));
    assert_eq!(
        cars.text,
        "Kia Picanto\nThe best price is 62 TND à day.\nDeposit 900 TND\nDoors 5\none\n  two"
    );
    assert_eq!(fetch(port, "/note").unwrap().text, "a < b");
    assert_eq!(fetch(port, "/old").unwrap().text, "caf\u{fffd}");
    let gone = fetch(port, "/gone").unwrap();
    assert_eq!((gone.status, gone.text.as_str()), (404, "No such page"));
    let why = fetch(port, "/file").unwrap_err();
    assert!(why.contains("application/pdf"), "{why}");
}

/// What a page is about, where it says which part that is and there is enough in it.
#[test]
fn the_part_that_holds_the_content_is_read_alone() {
    let long = "A sentence that says something about the thing. ".repeat(10);
    let around = |inner: &str| format!("<body><p>Menu</p>{inner}<p>Footer</p></body>");
    let (main, main_body) = page("text/html", around(&format!("<main><p>{long}</p></main>")));
    let two = format!("<article><p>{long}</p></article>").repeat(2);
    let (cards, cards_body) = page("text/html", around(&two));
    let (port, _) = serves(vec![
        ("/main", main, main_body),
        ("/cards", cards, cards_body),
    ]);

    assert_eq!(fetch(port, "/main").unwrap().text, long.trim());

    // One of several is not the page.
    let cards = fetch(port, "/cards").unwrap().text;
    assert_eq!(cards.matches(long.trim()).count(), 2, "{cards}");
}

static INSIDE: AtomicU16 = AtomicU16::new(0);

/// Stands for the check of addresses, for which every server of a test is inside.
fn outside(url: &str) -> Verdict {
    let inside = format!(":{}/", INSIDE.load(Ordering::SeqCst));
    match url.contains(&inside) || url.contains("/secret") {
        true => Verdict::Deny("that is inside".into()),
        false => Verdict::Allow,
    }
}

#[test]
fn a_page_cannot_lead_inside() {
    let (head, body) = page("text/html", "<p>The router's password</p>");
    let (inside, asked) = serves(vec![("/", head.clone(), body.clone())]);
    INSIDE.store(inside, Ordering::SeqCst);
    let to = |place: &str| (format!("302 Found\r\nLocation: {place}"), Vec::new());
    let (away, none) = to(&format!("http://127.0.0.1:{inside}/"));
    let (named, _) = to("/secret");
    let (port, _) = serves(vec![
        ("/away", away, none.clone()),
        ("/named", named, none),
        ("/secret", head, body),
    ]);

    for path in ["/away", "/named"] {
        let url = format!("http://127.0.0.1:{port}{path}");
        let why = fetched(&url, outside, TIME).unwrap_err();
        assert!(why.contains("that is inside"), "{path}: {why}");
    }

    // It is not even asked, since asking can do something too.
    assert!(asked.lock().unwrap().is_empty());
}
