//! Bounded HTTP(S) transfers and document-relative resource discovery. No GTK objects here.
use crate::{Document, NodeId, css::Stylesheet, parse};
use curl::easy::Easy;
use encoding_rs::{Encoding, UTF_8};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::Read,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use url::Url;

const MIB: usize = 1024 * 1024;
pub const DOCUMENT_LIMIT: usize = 8 * MIB;
const CSS_LIMIT: usize = 2 * MIB;
const IMAGE_LIMIT: usize = 24 * MIB;
const CACHE_LIMIT: usize = 48 * MIB;
const MAX_REDIRECTS: usize = 8;

#[derive(Debug, Clone)]
pub struct Response {
    pub url: Url,
    pub bytes: Arc<[u8]>,
    pub content_type: String,
}

impl Response {
    pub fn text(&self) -> String {
        let encoding = self
            .content_type
            .split(';')
            .skip(1)
            .find_map(|param| {
                let (key, value) = param.trim().split_once('=')?;
                if !key.trim().eq_ignore_ascii_case("charset") {
                    return None;
                }
                Encoding::for_label(value.trim().trim_matches(['\'', '"']).as_bytes())
            })
            .unwrap_or(UTF_8);
        encoding.decode(&self.bytes).0.into_owned()
    }
}

fn validate(url: &Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 16384
    {
        return Err("Нужен URL HTTP(S) без логина и пароля (до 16384 байт)".into());
    }
    Ok(())
}

#[derive(Default)]
struct Headers {
    location: Option<String>,
    control: String,
}

impl Headers {
    fn ttl(&self) -> Duration {
        let mut secs = 60;
        for directive in self.control.split(',').map(str::trim) {
            match directive.split('=').next() {
                Some("no-store" | "no-cache") => return Duration::ZERO,
                Some("max-age") => {
                    secs = directive
                        .strip_prefix("max-age=")
                        .and_then(|s| s.trim_matches('"').parse::<u64>().ok())
                        .unwrap_or(0)
                        .min(600)
                }
                _ => (),
            }
        }
        Duration::from_secs(secs)
    }
}

struct Entry {
    expires: Instant,
    response: Response,
}

/// One cache per browsing session. Redirects are revalidated on each traversal.
pub struct Loader {
    cache: VecDeque<Entry>,
    timeout: Duration,
}
impl Default for Loader {
    fn default() -> Self {
        Self::new(Duration::from_secs(12))
    }
}

impl Loader {
    pub fn new(timeout: Duration) -> Self {
        Self {
            cache: VecDeque::new(),
            timeout: timeout.clamp(Duration::from_millis(1), Duration::from_secs(120)),
        }
    }
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    pub fn get(&mut self, url: Url, limit: usize) -> Result<Response, String> {
        self.fetch(url, limit, &|| false)
    }

    fn fetch(
        &mut self,
        mut url: Url,
        limit: usize,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Response, String> {
        let start = Instant::now();
        for hop in 0..=MAX_REDIRECTS {
            validate(&url)?;
            if cancel() {
                return Err("Загрузка отменена".into());
            }
            let fragment = url.fragment().map(str::to_owned);
            url.set_fragment(None);
            self.cache.retain(|e| e.expires > Instant::now());
            if let Some(e) = self.cache.iter().find(|e| e.response.url == url) {
                let mut response = e.response.clone();
                if response.bytes.len() > limit {
                    return Err(too_large(limit));
                }
                response.url.set_fragment(fragment.as_deref());
                return Ok(response);
            }
            let remaining = self.timeout.saturating_sub(start.elapsed());
            if remaining < Duration::from_millis(1) {
                return Err("Таймаут HTTP".into());
            }
            let mut easy = Easy::new();
            let mut bytes = Vec::new();
            let mut overflow = false;
            let mut headers = Headers::default();
            let mut transfer = || -> Result<(), curl::Error> {
                easy.url(url.as_str())?;
                easy.useragent(concat!("OpenBSS/", env!("CARGO_PKG_VERSION")))?;
                easy.ssl_verify_peer(true)?;
                easy.ssl_verify_host(true)?;
                easy.follow_location(false)?;
                easy.connect_timeout(remaining.min(Duration::from_secs(5)))?;
                easy.timeout(remaining)?;
                easy.accept_encoding("")?;
                easy.progress(true)?;
                let mut t = easy.transfer();
                t.progress_function(|_, _, _, _| !cancel())?;
                t.header_function(|line| {
                    let line = String::from_utf8_lossy(line);
                    if line.starts_with("HTTP/") {
                        headers = Headers::default();
                    }
                    if let Some((key, val)) = line.split_once(':') {
                        if key.eq_ignore_ascii_case("location") {
                            headers.location = Some(val.trim().to_owned());
                        }
                        if key.eq_ignore_ascii_case("cache-control") {
                            headers.control.push(',');
                            headers.control.push_str(&val.trim().to_ascii_lowercase());
                        }
                    }
                    true
                })?;
                t.write_function(|chunk| {
                    if chunk.len() > limit.saturating_sub(bytes.len()) {
                        overflow = true;
                        return Ok(0);
                    }
                    bytes.extend_from_slice(chunk);
                    Ok(chunk.len())
                })?;
                t.perform()
            };
            let result = transfer();
            if overflow {
                return Err(too_large(limit));
            }
            result.map_err(|e| {
                if e.is_operation_timedout() {
                    format!("Таймаут: {url}")
                } else {
                    format!("{url}: {e}")
                }
            })?;
            let code = easy.response_code().map_err(|e| e.to_string())?;
            if matches!(code, 301 | 302 | 303 | 307 | 308) {
                if hop == MAX_REDIRECTS {
                    break;
                }
                let target = headers.location.ok_or("Редирект без Location")?;
                url = url.join(&target).map_err(|e| format!("Location: {e}"))?;
                if url.fragment().is_none() {
                    url.set_fragment(fragment.as_deref());
                }
                continue;
            }
            if !(200..300).contains(&code) {
                return Err(format!("HTTP {code}: {url}"));
            }
            let mut response = Response {
                url,
                bytes: bytes.into(),
                content_type: easy
                    .content_type()
                    .ok()
                    .flatten()
                    .unwrap_or_default()
                    .into(),
            };
            let ttl = headers.ttl();
            if !ttl.is_zero() && response.bytes.len() <= CACHE_LIMIT {
                while self.cache.len() >= 128
                    || self
                        .cache
                        .iter()
                        .map(|e| e.response.bytes.len())
                        .sum::<usize>()
                        + response.bytes.len()
                        > CACHE_LIMIT
                {
                    self.cache.pop_front();
                }
                self.cache.push_back(Entry {
                    expires: Instant::now() + ttl,
                    response: response.clone(),
                });
            }
            response.url.set_fragment(fragment.as_deref());
            return Ok(response);
        }
        Err(format!("Превышен лимит редиректов ({MAX_REDIRECTS})"))
    }
}

fn too_large(limit: usize) -> String {
    format!("Ответ превышает лимит {limit} байт")
}

#[derive(Clone, Debug)]
pub struct Source {
    pub url: Url,
    html: Option<Arc<str>>,
}

impl Source {
    /// Resolve a navigation without granting remote documents filesystem access.
    pub fn follow(current: &Url, url: Url) -> Result<Self, String> {
        if url.scheme() != "file" {
            return Self::address(url.as_str());
        }
        let parent = current
            .to_file_path()
            .ok()
            .and_then(|p| p.parent().map(Path::to_owned))
            .ok_or("Локальный переход недоступен")?;
        let path = url
            .to_file_path()
            .map_err(|_| "Некорректный путь")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !path.starts_with(parent) {
            return Err("Переход за пределы каталога документа".into());
        }
        Ok(Self { url, html: None })
    }
    pub fn address(address: &str) -> Result<Self, String> {
        let url = Url::parse(address).map_err(|e| format!("URL: {e}"))?;
        validate(&url)?;
        Ok(Self { url, html: None })
    }
    pub fn file(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self {
            url: Url::from_file_path(path).map_err(|_| "Некорректный путь")?,
            html: None,
        })
    }
    pub fn inline(html: impl Into<Arc<str>>) -> Self {
        Self {
            url: Url::parse("about:stdin").unwrap(),
            html: Some(html.into()),
        }
    }
    pub fn demo() -> Self {
        Self {
            url: Url::parse("about:demo").unwrap(),
            html: Some(include_str!("../demo.html").into()),
        }
    }
    pub fn read(
        &mut self,
        loader: &mut Loader,
        cancel: &dyn Fn() -> bool,
    ) -> Result<String, String> {
        if let Some(html) = &self.html {
            return Ok(html.to_string());
        }
        if let Ok(path) = self.url.to_file_path() {
            return read_file(&path, DOCUMENT_LIMIT)
                .map(|b| String::from_utf8_lossy(&b).into_owned());
        }
        let response = loader.fetch(self.url.clone(), DOCUMENT_LIMIT, cancel)?;
        self.url = response.url.clone();
        Ok(response.text())
    }
}

fn read_file(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    if !path.is_file() {
        return Err(format!("Не файл: {}", path.display()));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(too_large(limit));
    }
    Ok(bytes)
}

/// Data that can cross the worker/main thread boundary before image decoding.
pub struct Loaded {
    pub source: Source,
    pub base: Url,
    pub doc: Document,
    pub warnings: Vec<String>,
    pub(crate) sheets: HashMap<NodeId, Stylesheet>,
    pub(crate) images: HashMap<String, Arc<[u8]>>,
}

impl Loader {
    pub fn load(
        &mut self,
        mut source: Source,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Loaded, String> {
        let doc = parse(&source.read(self, cancel)?);
        self.resources(doc, source, true, cancel)
    }

    pub(crate) fn local(doc: Document, base: Option<&Path>) -> Loaded {
        let source = base
            .and_then(|dir| std::path::absolute(dir).ok())
            .and_then(|dir| Url::from_file_path(dir.join("index.html")).ok())
            .map(|url| Source { url, html: None })
            .unwrap_or_else(Source::demo);
        Self::default()
            .resources(doc, source, false, &|| false)
            .expect("local loading cannot be cancelled")
    }

    fn resources(
        &mut self,
        doc: Document,
        source: Source,
        network: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Loaded, String> {
        let base = doc
            .by_tag("base")
            .find_map(|id| doc.node(id).attr("href"))
            .and_then(|v| source.url.join(v).ok())
            .unwrap_or_else(|| source.url.clone());
        let directory = source
            .url
            .to_file_path()
            .ok()
            .and_then(|p| p.parent()?.canonicalize().ok());
        let mut images = HashMap::new();
        let mut sheets = HashMap::new();
        let mut warnings = vec![];
        let mut budget = 64 * MIB;
        let mut queue = VecDeque::new();
        let deadline = Instant::now() + Duration::from_secs(45);
        for (id, _) in doc.walk(doc.root()) {
            if cancel() {
                return Err("Загрузка отменена".into());
            }
            let node = doc.node(id);
            if let Some(style) = node.attr("style") {
                for src in crate::css::inline_backgrounds(style) {
                    queue.push_back((None, src));
                }
            }
            let (src, limit) = match node.tag() {
                Some("style")
                    if node
                        .attr("type")
                        .is_none_or(|v| v.is_empty() || v.eq_ignore_ascii_case("text/css")) =>
                {
                    let mut sheet = Stylesheet::parse(&doc.text_content(id));
                    queue.extend(sheet.backgrounds(&base).into_iter().map(|src| (None, src)));
                    sheets.insert(id, sheet);
                    continue;
                }
                Some("link")
                    if node.attr("rel").is_some_and(|v| {
                        v.split_ascii_whitespace()
                            .any(|s| s.eq_ignore_ascii_case("stylesheet"))
                    }) && node.attr("disabled").is_none() =>
                {
                    (node.attr("href"), CSS_LIMIT)
                }
                Some("img") => (node.attr("src"), IMAGE_LIMIT),
                _ => continue,
            };
            let Some(src) = src.filter(|s| !s.is_empty()) else {
                continue;
            };
            queue.push_back(((limit == CSS_LIMIT).then_some(id), src.to_owned()));
        }
        let mut count = 0;
        while let Some((sheet_id, src)) = queue.pop_front() {
            if cancel() {
                return Err("Загрузка отменена".into());
            }
            let src = src.as_str();
            let limit = if sheet_id.is_some() {
                CSS_LIMIT
            } else {
                IMAGE_LIMIT
            };
            if images.contains_key(src) && sheet_id.is_none() {
                continue;
            }
            if count >= 96 || budget == 0 || Instant::now() >= deadline {
                warnings.push("Достигнут лимит ресурсов страницы".into());
                break;
            }
            count += 1;
            let get = |loader: &mut Self| -> Result<Response, String> {
                let limit = limit.min(budget);
                if source.url.as_str() == "about:demo" && matches!(src, "lake.jpg" | "peak.png") {
                    let data: &[u8] = if src == "lake.jpg" {
                        include_bytes!("../lake.jpg")
                    } else {
                        include_bytes!("../peak.png")
                    };
                    if data.len() > limit {
                        return Err(too_large(limit));
                    }
                    return Ok(Response {
                        url: source.url.clone(),
                        bytes: data.into(),
                        content_type: String::new(),
                    });
                }
                let url = base.join(src).map_err(|e| e.to_string())?;
                if url.scheme() == "file" {
                    let dir = directory.as_ref().ok_or("Локальные ресурсы недоступны")?;
                    let path = url
                        .to_file_path()
                        .map_err(|_| "Некорректный путь")?
                        .canonicalize()
                        .map_err(|e| e.to_string())?;
                    if !path.starts_with(dir) {
                        return Err("Ресурс вне каталога страницы".into());
                    }
                    return Ok(Response {
                        url,
                        bytes: read_file(&path, limit)?.into(),
                        content_type: String::new(),
                    });
                }
                if !network {
                    return Err("Отключена сеть".into());
                }
                loader.fetch(url, limit, &|| cancel() || Instant::now() >= deadline)
            };
            match get(self) {
                Ok(response) => {
                    budget -= response.bytes.len();
                    if let Some(id) = sheet_id {
                        let mut sheet = Stylesheet::parse(&response.text());
                        queue.extend(
                            sheet
                                .backgrounds(&response.url)
                                .into_iter()
                                .map(|src| (None, src)),
                        );
                        sheets.insert(id, sheet);
                    } else {
                        images.insert(src.to_owned(), response.bytes);
                    }
                }
                Err(e) => warnings.push(format!(
                    "{}: {e}",
                    src.chars().take(160).collect::<String>()
                )),
            }
        }
        Ok(Loaded {
            doc,
            source,
            base,
            sheets,
            images,
            warnings,
        })
    }
}
