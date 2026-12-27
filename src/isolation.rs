//! Linux content process. The host brokers bounded HTTP requests; the renderer
//! has no GTK connection, host home directory, output path or network namespace access.
mod view;
use crate::{Artifact, Request};
use openbss::net::{DOCUMENT_LIMIT, Loader, Response, Source};
use std::{
    io::{self, Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use url::Url;
pub(crate) use view::{Remote, Reply};

type Result<T> = std::result::Result<T, String>;
const MIB: usize = 1024 * 1024;
const MESSAGE: usize = 65536;

fn ipc(e: io::Error) -> String {
    format!("Ошибка связи с изолированным рендерером: {e}")
}

// Fixed-width integers followed by length-prefixed blobs. Every length is
// checked on the receiving side before allocating, including renderer output.
trait Receive: Read {
    fn number(&mut self) -> Result<u32> {
        let mut b = [0; 4];
        self.read_exact(&mut b).map_err(ipc)?;
        Ok(u32::from_le_bytes(b))
    }
    fn bytes_limited(&mut self, max: usize) -> Result<Vec<u8>> {
        let n = self.number()? as usize;
        if n > max {
            return Err(format!("Лимит сообщения IPC: {max}"));
        }
        let mut data = vec![0; n];
        self.read_exact(&mut data).map_err(ipc)?;
        Ok(data)
    }
    fn text(&mut self, max: usize) -> Result<String> {
        String::from_utf8(self.bytes_limited(max)?).map_err(|e| e.to_string())
    }
    fn message(&mut self) -> Result<String> {
        Ok(self.text(MESSAGE)?.replace('\0', "�"))
    }
}
impl<T: Read> Receive for T {}
trait SendData: Write {
    fn put_number(&mut self, n: u32) -> Result<()> {
        self.write_all(&n.to_le_bytes()).map_err(ipc)
    }
    fn put(&mut self, s: impl AsRef<[u8]>) -> Result<()> {
        let b = s.as_ref();
        self.put_number(b.len().try_into().map_err(|_| "Размер IPC")?)?;
        self.write_all(b).map_err(ipc)
    }
    fn sync(&mut self) -> Result<()> {
        self.flush().map_err(ipc)
    }
}
impl<T: Write> SendData for T {}

struct Client {
    child: Child,
    socket: UnixStream,
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Client {
    fn spawn() -> Result<Self> {
        let (socket, peer) = UnixStream::pair().map_err(ipc)?;
        let timeout = Some(Duration::from_secs(12));
        socket.set_read_timeout(timeout).map_err(ipc)?;
        socket.set_write_timeout(timeout).map_err(ipc)?;
        #[cfg(not(test))]
        let exe = std::env::current_exe().map_err(ipc)?;
        #[cfg(test)]
        let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/openbss");
        let child = Command::new("/usr/bin/prlimit")
            .args([
                "--as=1610612736",
                "--cpu=60",
                "--core=0",
                "--nofile=128",
                "--",
                "/usr/bin/bwrap",
                "--unshare-all",
                "--die-with-parent",
                "--new-session",
                "--cap-drop",
                "ALL",
                "--clearenv",
                "--setenv",
                "LANG",
                "C.UTF-8",
                "--setenv",
                "HOME",
                "/tmp",
                "--setenv",
                "PATH",
                "/usr/bin",
                "--ro-bind",
                "/usr",
                "/usr",
                "--ro-bind-try",
                "/lib",
                "/lib",
                "--ro-bind-try",
                "/lib64",
                "/lib64",
                "--ro-bind-try",
                "/etc/fonts",
                "/etc/fonts",
                "--ro-bind-try",
                "/var/cache/fontconfig",
                "/var/cache/fontconfig",
                "--proc",
                "/proc",
                "--dev",
                "/dev",
                "--tmpfs",
                "/tmp",
                "--chdir",
                "/tmp",
                "--ro-bind",
            ])
            .arg(exe)
            .args(["/renderer", "--", "/renderer", "--renderer"])
            .env_clear()
            .stdin(Stdio::from(OwnedFd::from(peer.try_clone().map_err(ipc)?)))
            .stdout(Stdio::from(OwnedFd::from(peer)))
            .spawn()
            .map_err(|e| format!("Нужны prlimit и bubblewrap: {e}"))?;
        Ok(Self { child, socket })
    }

    fn open(
        loader: &mut Loader,
        source: &Source,
        request: &Request<'_>,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self> {
        let mut client = Self::spawn()?;
        let s = &mut client.socket;
        s.put(source.url.as_str())?;
        s.put(request.mode)?;
        s.put_number(request.width as u32)?;
        s.put_number(request.height as u32)?;
        s.put_number(request.svg as u32)?;
        s.put_number(request.extra.len() as u32)?;
        for sheet in request.extra {
            s.put(sheet)?;
        }
        let mut remaining = 64 * MIB;
        let mut count = 0;
        let mut deadline = Instant::now() + Duration::from_secs(12);
        loop {
            if cancel() {
                return Err("Загрузка отменена".into());
            }
            match s.message()?.as_str() {
                "ready" => return Ok(client),
                "error" => return Err(s.message()?),
                "get" if count <= 96 => {
                    let url = Source::address(&s.text(16384)?)?.url;
                    let requested = s.number()? as usize;
                    let limit = if count == 0 {
                        if url != source.url {
                            return Err("Несовпадение адреса документа".into());
                        }
                        DOCUMENT_LIMIT
                    } else {
                        remaining.min(24 * MIB)
                    };
                    if requested > limit {
                        return Err("Лимит загрузки IPC".into());
                    }
                    match loader.fetch(url, requested, &|| cancel() || Instant::now() > deadline) {
                        Ok(response) => {
                            if count == 0 {
                                deadline = Instant::now() + Duration::from_secs(45);
                            } else {
                                remaining -= response.bytes.len();
                            }
                            s.put("")?;
                            s.put(response.url.as_str())?;
                            s.put(response.content_type)?;
                            s.put(&response.bytes)?;
                        }
                        Err(e) => s.put(e)?,
                    }
                    count += 1;
                }
                _ => return Err("Некорректная команда рендерера".into()),
            }
        }
    }
}

pub fn export(source: Source, request: &Request<'_>) -> Result<Artifact> {
    let mut client = Client::open(&mut Loader::default(), &source, request, &|| false)?;
    let s = &mut client.socket;
    let text = s.text(64 * MIB)?;
    let svg = s.text(if request.svg { 64 * MIB } else { 0 })?;
    let png = s.bytes_limited(if request.mode == "--png" {
        200 * MIB
    } else {
        0
    })?;
    if request.mode == "--png" && !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Неверный PNG".into());
    }
    Ok(Artifact { text, svg, png })
}

fn request_url(url: &Url, limit: usize) -> Result<Response> {
    let mut tx = io::stdout().lock();
    tx.put("get")?;
    tx.put(url.as_str())?;
    tx.put_number(limit as u32)?;
    tx.sync()?;
    let mut rx = io::stdin().lock();
    let error = rx.message()?;
    if !error.is_empty() {
        return Err(error);
    }
    Ok(Response {
        url: Source::address(&rx.message()?)?.url,
        content_type: rx.message()?,
        bytes: rx.bytes_limited(limit)?.into(),
    })
}

pub fn worker() -> Result<()> {
    if let Err(e) = serve() {
        let mut tx = io::stdout().lock();
        tx.put("error")?;
        tx.put(e)?;
        tx.sync()?;
    }
    Ok(())
}

fn serve() -> Result<()> {
    let mut rx = io::stdin().lock();
    let source = Source::address(&rx.message()?)?;
    let mode = rx.message()?;
    let width = rx.number()? as f64;
    let height = rx.number()? as f64;
    let svg = rx.number()? != 0;
    let count = rx.number()?;
    if count > 16 {
        return Err("Лимит --css".into());
    }
    let extra = (0..count)
        .map(|_| rx.text(2 * MIB))
        .collect::<Result<Vec<_>>>()?;
    drop(rx);
    let mut loader = Loader::with_transport(request_url);
    if mode == "--window" {
        return view::serve(loader.load(source, &|| false)?, &extra);
    }
    let result = crate::render(
        source,
        &mut loader,
        &Request {
            mode: &mode,
            width,
            height,
            svg,
            extra: &extra,
        },
    )?;
    let mut tx = io::stdout().lock();
    tx.put("ready")?;
    tx.put(result.text)?;
    tx.put(result.svg)?;
    tx.put(result.png)?;
    tx.sync()
}
