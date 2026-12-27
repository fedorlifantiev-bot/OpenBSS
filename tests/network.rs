use openbss::{
    net::{Loader, Source},
    paint::Page,
};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
    time::Duration,
};
use url::Url;

fn server() -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    thread::spawn(move || {
        let mut hits = 0;
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let path = line.split_whitespace().nth(1).unwrap_or("");
            for s in (&mut reader).lines().map_while(Result::ok) {
                if s.is_empty() {
                    break;
                }
            }
            let (headers,body): (&str,&[u8]) = match path {
                "/" => ("302 Found\r\nLocation: dir/page", b""),
                "/dir/page" => ("200 OK",b"<base href='../resources/'><style>p{color:red}</style><link rel='stylesheet' href='test.css'><style>p{width:30px}</style><p>ok</p><img src='peak.png' width='10'>"),
                "/resources/test.css" => ("200 OK", b"p{color:blue;width:10px}"),
                "/resources/peak.png" => ("200 OK", include_bytes!("../peak.png")),
                "/cycle" => ("301 Moved\r\nLocation: /cycle",b""),
                "/bad" => ("302 Found\r\nLocation: file:///tmp",b""),
                "/cache" => {hits+=1; ("200 OK",if hits==1 {b"cached"} else {b"again"})},
                "/slow" => {thread::sleep(Duration::from_millis(250)); ("200 OK", b"late")},
                _ => ("404 Not Found",b"missing"),
            };
            let stream = reader.get_mut();
            let _ = write!(
                stream,
                "HTTP/1.1 {headers}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
    });
    base
}

#[test]
fn redirect_base_cascade_and_image() {
    let url = server();
    let loaded = Loader::default()
        .load(Source::address(url.as_str()).unwrap(), &|| false)
        .unwrap();
    assert_eq!(loaded.source.url.path(), "/dir/page");
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let page = Page::from_loaded(loaded, &[]);
    let style = &page.styles[&page.doc.by_tag("p").next().unwrap()];
    assert_eq!(style["color"], "#0000ff");
    assert_eq!(style["width"], "30px");
    assert!(
        page.layout(200., 200.)
            .dump(&page.doc)
            .contains("w=10.00 h=10.00")
    );
}

#[test]
fn errors_are_bounded_and_cache_obeys_limit() {
    let url = server();
    let mut loader = Loader::default();
    for (path, expected) in [
        ("cycle", "редиректов"),
        ("bad", "HTTP(S)"),
        ("missing", "404"),
    ] {
        assert!(
            loader
                .get(url.join(path).unwrap(), 64)
                .unwrap_err()
                .contains(expected)
        );
    }
    let cache = url.join("cache").unwrap();
    for _ in 0..2 {
        assert_eq!(loader.get(cache.clone(), 64).unwrap().text(), "cached");
    }
    assert!(loader.get(cache.clone(), 2).is_err());
    loader.clear();
    assert!(loader.get(cache, 2).unwrap_err().contains("лимит"));
    assert!(
        Loader::new(Duration::from_millis(50))
            .get(url.join("slow").unwrap(), 64)
            .unwrap_err()
            .contains("Таймаут")
    );
}
