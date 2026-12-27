//! Interactive rendering: one request in flight, coalesced resize/scroll/motion.
use super::{Client, Loader, Receive, Request, Result, SendData, Source};
use openbss::{events::Action, net::Loaded, paint::Page};
use std::{collections::VecDeque, io, sync::mpsc};

pub struct Remote {
    pub source: Source,
    pub title: String,
    pub warning: String,
    tx: mpsc::Sender<String>,
    rx: mpsc::Receiver<Result<Reply>>,
    pending: VecDeque<String>,
    busy: bool,
}

pub enum Reply {
    Cursor(bool),
    Frame {
        width: i32,
        height: i32,
        pixels: Vec<u8>,
        upper: f64,
        scroll: f64,
        link: String,
        error: String,
    },
}

fn dimensions(w: u32, h: u32) -> Result<usize> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 || u64::from(w) * u64::from(h) > 16_000_000 {
        return Err("Лимит окна: 16 Мп".into());
    }
    Ok(w as usize * h as usize * 4)
}

impl Client {
    fn request(&mut self, command: String) -> Result<Reply> {
        let s = &mut self.socket;
        s.put(command)?;
        match s.message()?.as_str() {
            "cursor" => Ok(Reply::Cursor(s.number()? != 0)),
            "error" => Err(s.message()?),
            "frame" => {
                let (w, h) = (s.number()?, s.number()?);
                let size = dimensions(w, h)?;
                let upper = s.number()? as f64;
                let scroll = s.number()? as f64;
                let link = s.message()?;
                let error = s.message()?;
                let pixels = s.bytes_limited(size)?;
                if pixels.len() != size {
                    return Err("Неполный кадр".into());
                }
                Ok(Reply::Frame {
                    width: w as i32,
                    height: h as i32,
                    pixels,
                    upper,
                    scroll,
                    link,
                    error,
                })
            }
            _ => Err("Неизвестный тип кадра".into()),
        }
    }
}

impl Remote {
    pub fn open(
        loader: &mut Loader,
        source: &Source,
        extra: &[String],
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self> {
        let request = Request {
            mode: "--window",
            width: 0.,
            height: 0.,
            svg: false,
            extra,
        };
        let mut client = Client::open(loader, source, &request, cancel)?;
        let source = Source::address(&client.socket.message()?)?;
        let title = client.socket.message()?;
        let warning = client.socket.message()?;
        let (tx, requests) = mpsc::channel();
        let (results, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            for command in requests {
                let reply = client.request(command);
                let failed = reply.is_err();
                if results.send(reply).is_err() || failed {
                    break;
                }
            }
        });
        Ok(Self {
            source,
            title,
            warning,
            tx,
            rx,
            pending: VecDeque::new(),
            busy: false,
        })
    }
    pub fn send(&mut self, command: String) {
        if !self.busy {
            self.busy = self.tx.send(command).is_ok();
            return;
        }
        if let Some(last) = self.pending.back_mut()
            && ["view ", "hover "]
                .iter()
                .any(|p| last.starts_with(p) && command.starts_with(p))
        {
            *last = command;
        } else if self.pending.len() < 64 {
            self.pending.push_back(command);
        }
    }
    pub fn receive(&mut self) -> Option<Result<Reply>> {
        let reply = self.rx.try_recv().ok()?;
        self.busy = false;
        if let Some(next) = self.pending.pop_front() {
            self.send(next);
        }
        Some(reply)
    }
    pub fn key(&mut self, action: Action) {
        let command = match action {
            Action::Tab { backwards: true } => "backtab",
            Action::Tab { backwards: false } => "tab",
            Action::Previous => "up",
            Action::Next => "down",
            Action::Backspace => "erase",
            Action::Enter => "enter",
            Action::Blur => "blur",
            Action::Character(c) => return self.send(format!("char {}", c as u32)),
            Action::Click(_) => return,
        };
        self.send(command.into());
    }
}

pub(super) fn serve(data: Loaded, extra: &[String]) -> Result<()> {
    let warning = data.warnings.first().cloned().unwrap_or_default();
    let mut page = Page::from_loaded(data, &crate::sheets(extra));
    let title = page
        .doc
        .by_tag("title")
        .next()
        .map(|i| page.doc.text_content(i))
        .unwrap_or_else(|| page.url.to_string());
    let mut tx = io::stdout().lock();
    let mut rx = io::stdin().lock();
    tx.put("ready")?;
    tx.put(page.url.as_str())?;
    tx.put(title.chars().take(512).collect::<String>())?;
    tx.put(warning.chars().take(1024).collect::<String>())?;
    tx.sync()?;
    let mut tree = None;
    let (mut w, mut h, mut scroll) = (0u32, 0u32, 0f64);
    while let Ok(command) = rx.message() {
        let parts: Vec<_> = command.split_ascii_whitespace().collect();
        let number = |i: usize| {
            parts
                .get(i)
                .and_then(|s| s.parse::<u32>().ok())
                .ok_or_else(|| "Неверная команда кадра".to_owned())
        };
        if parts.first() == Some(&"view") {
            let (width, height) = (number(1)?, number(2)?);
            dimensions(width, height)?;
            scroll = number(3)? as f64;
            let first = tree.is_none();
            if (w, h) != (width, height) {
                (w, h) = (width, height);
                tree = Some(page.reflow(w as f64, h as f64));
            }
            if first
                && let Some(rect) = page
                    .url
                    .fragment()
                    .and_then(|id| page.doc.get_element_by_id(id))
                    .and_then(|id| tree.as_ref()?.element_rect(id))
            {
                scroll = rect.y;
            }
        }
        let Some(tree) = tree.as_mut() else { continue };
        let action = match parts.first().copied().unwrap_or("") {
            "click" | "hover" => {
                let hit = page.hit_test(tree, number(1)? as f64, number(2)? as f64, scroll);
                if parts[0] == "hover" {
                    tx.put("cursor")?;
                    tx.put_number(hit.and_then(|id| page.action_target(id)).is_some() as u32)?;
                    tx.sync()?;
                    continue;
                }
                Some(hit.map_or(Action::Blur, Action::Click))
            }
            "char" => char::from_u32(number(1)?).map(Action::Character),
            "tab" | "backtab" => Some(Action::Tab {
                backwards: parts[0] == "backtab",
            }),
            "up" => Some(Action::Previous),
            "down" => Some(Action::Next),
            "erase" => Some(Action::Backspace),
            "blur" => Some(Action::Blur),
            "enter" => Some(Action::Enter),
            _ => None,
        };
        let mut link = String::new();
        let mut error = String::new();
        if let Some(action) = action {
            let update = page.interact(action);
            if update.changed {
                *tree = page.reflow(w as f64, h as f64);
                if matches!(action, Action::Tab { .. })
                    && let Some(r) = page.focused().and_then(|i| tree.element_rect(i))
                {
                    scroll = scroll.max(r.bottom() - h as f64).min(r.y);
                }
            } else if update.events.is_empty() {
                scroll += match action {
                    Action::Next => 48.,
                    Action::Previous => -48.,
                    Action::Character(' ') => h as f64 * 0.9,
                    _ => 0.,
                };
            }
            link = update.navigate.map(|u| u.to_string()).unwrap_or_default();
            error = update.error.unwrap_or_default();
        }
        let upper = tree.scroll_height().ceil();
        scroll = scroll.clamp(0., (upper - h as f64).max(0.)).round();
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w as i32, h as i32)
            .map_err(|e| e.to_string())?;
        let cr = cairo::Context::new(&surface).map_err(|e| e.to_string())?;
        page.draw_scrolled(tree, &cr, scroll)
            .map_err(|e| e.to_string())?;
        drop(cr);
        tx.put("frame")?;
        tx.put_number(w)?;
        tx.put_number(h)?;
        tx.put_number(upper as u32)?;
        tx.put_number(scroll as u32)?;
        tx.put(link)?;
        tx.put(error)?;
        tx.put(&*surface.data().map_err(|e| e.to_string())?)?;
        tx.sync()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use openbss::net::Response;
    use std::time::Duration;

    #[test]
    #[ignore = "requires make release, prlimit and Bubblewrap user namespaces"]
    fn sandbox_view_events_and_broker() {
        fn serve_fixture(url: &url::Url, _: usize) -> Result<Response> {
            let bytes:&[u8]=match url.path(){
                "/"=>br#"<title>IPC</title><link rel="stylesheet" href="css/a.css"><body><button>OK</button><a href="next">next</a><img src="peak.png" alt="failed"><script>document.querySelector('button').onclick=function(){document.body.style.backgroundColor='red'};</script>"#,
                "/css/a.css"=>b"body{margin:0;background:blue} button,a{display:block;width:60px;height:40px}img{display:block;width:20px}",
                "/peak.png"=>include_bytes!("../../peak.png"),
                _=>return Err("unexpected request".into()),
            };
            Ok(Response {
                url: url.clone(),
                bytes: bytes.into(),
                content_type: String::new(),
            })
        }
        let mut remote = Remote::open(
            &mut Loader::with_transport(serve_fixture),
            &Source::address("https://fixture.invalid/").unwrap(),
            &[],
            &|| false,
        )
        .unwrap();
        assert_eq!(remote.title, "IPC");
        assert!(remote.warning.is_empty(), "{}", remote.warning);
        let mut frame = |command: &str| {
            remote.send(command.into());
            let reply = remote
                .rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            remote.busy = false;
            let Reply::Frame {
                pixels,
                link,
                upper,
                error,
                ..
            } = reply
            else {
                panic!("missing frame")
            };
            assert!(error.is_empty(), "{error}");
            let pixel = u32::from_ne_bytes(pixels[396..400].try_into().unwrap());
            (pixel, link, upper)
        };
        assert_eq!(frame("view 100 90 0"), (0xff0000ff, String::new(), 100.));
        assert_eq!(frame("click 8 8").0, 0xffff0000);
        assert_eq!(frame("click 4 48").1, "https://fixture.invalid/next");
        assert_eq!(frame("view 120 140 0").2, 140.);
    }
}
