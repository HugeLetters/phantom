//! Streaming a file to a player while it downloads (#126): a small HTTP server of byte ranges.
//!
//! [`Streaming::url`] gives a file its URL, `http://127.0.0.1:<port>/<128 random bits>/<its name>`, the same
//! one each time. The random part says which file; the name is for the player, and ignored. A URL ends once its
//! torrent leaves the list ([`Streaming::keep`]), and with the service; every one ends once nothing has
//! been connected for [`IDLE`]. The server listens exactly while there's a URL.
//!
//! What a request gets is the engine's to say, asked anew each time ([`engine::Engine::stream`]): a file
//! that isn't to be streamed now is refused, its URL as it was. The bytes are read as the torrent gets
//! them, so a range the torrent hasn't yet waits; a stream the engine ends cuts its answer short.
//!
//! Who may ask:
//! - **other machines:** none. It listens on 127.0.0.1 alone.
//! - **other users of this one** reach that too: the random part is the lock. So a URL is never logged, nor saved.
//! - **web pages:** a page that names this address itself gets no CORS header, so it can't read an answer; one
//!   whose own name is pointed here (DNS rebinding) is refused by its `Host`.

mod range;

use std::collections::HashMap;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use anyhow::Context as _;
use hyper::body::{Bytes, Frame, Incoming, SizeHint};
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use lifecycle::streaming::media_type;
use proto::{StreamUrl, TorrentId};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

use crate::engine::{Failure, Reading, Source};
use range::Asked;

/// How long nothing may be connected before every URL ends: a player that's paused usually stays connected.
const IDLE: Duration = Duration::from_secs(60 * 60);

/// How many connections at once: a player takes a few, and other users of this machine can open any.
const CONNECTIONS: usize = 64;

/// How long a connection may take to ask for something.
const ASKS_WITHIN: Duration = Duration::from_secs(10);

/// The longest a request's head may be: a name in it is at most 255 bytes, three times that encoded.
const LONGEST_HEAD: usize = 16 << 10;

/// Where the files come from: the engine that runs now.
pub trait Files: Send + Sync + 'static {
    /// [`engine::Engine::stream`](crate::engine::Engine::stream).
    fn file(&self, id: TorrentId, file: usize) -> impl Future<Output = Result<Option<Source>, Failure>> + Send;
}

/// The stream server.
pub struct Streaming {
    state: Arc<Mutex<State>>,
    idle: Duration,
}

struct State {
    /// The file each URL is of, by its random part.
    urls: HashMap<String, Target>,
    /// Listening: while there are URLs.
    server: Option<Server>,
    /// When something was last connected, or a URL given.
    used: Instant,
}

/// A torrent's file, as clients number it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    id: TorrentId,
    file: usize,
}

/// The server listening, for as long as it's kept.
struct Server {
    at: SocketAddr,
    /// Accepts connections, and has those there are: they end with it.
    accepts: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.accepts.abort();
    }
}

impl Default for Streaming {
    fn default() -> Self {
        Self::idle_after(IDLE)
    }
}

impl Streaming {
    pub fn idle_after(idle: Duration) -> Self {
        let state = State { urls: HashMap::new(), server: None, used: Instant::now() };
        Self { state: Arc::new(Mutex::new(state)), idle }
    }

    /// A URL to stream file `file` of torrent `id` from; none if Open doesn't stream it now.
    pub async fn url(&self, files: &Arc<impl Files>, id: TorrentId, file: usize) -> Result<Option<StreamUrl>, Failure> {
        let Some(source) = files.file(id, file).await?.filter(|source| source.opens) else { return Ok(None) };
        let name = encoded(source.path.file_name().unwrap_or_default().as_encoded_bytes());
        drop(source);
        let target = Target { id, file };
        let mut state = lock(&self.state);
        state.used = Instant::now();
        let at = match &state.server {
            Some(server) => server.at,
            None => {
                let server = self.listen(files).context("can't listen for a player")?;
                state.server.insert(server).at
            }
        };
        let known = state.urls.iter().find(|(_, of)| **of == target).map(|(token, _)| token.clone());
        let token = match known {
            Some(token) => token,
            None => {
                let token = random().context("no random bits for a URL")?;
                state.urls.insert(token.clone(), target);
                token
            }
        };
        Ok(Some(StreamUrl::new(format!("http://{at}/{token}/{name}"))))
    }

    /// Ends the URLs of the torrents that aren't `listed`.
    pub fn keep(&self, listed: impl Fn(TorrentId) -> bool) {
        let mut state = lock(&self.state);
        state.urls.retain(|_, target| listed(target.id));
        if state.urls.is_empty() {
            state.server = None;
        }
    }

    #[cfg(test)]
    pub fn listening(&self) -> bool {
        lock(&self.state).server.is_some()
    }

    /// Ends every URL.
    pub fn close(&self) {
        self.keep(|_| false);
    }

    fn listen(&self, files: &Arc<impl Files>) -> std::io::Result<Server> {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let at = listener.local_addr()?;
        let listener = TcpListener::from_std(listener)?;
        let accepts = tokio::spawn(accept(listener, at, self.state.clone(), Arc::downgrade(files), self.idle));
        Ok(Server { at, accepts })
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Serves the connections that come to `listener`, at `at`, until nothing has been connected for `idle`.
async fn accept(listener: TcpListener, at: SocketAddr, state: Arc<Mutex<State>>, files: Weak<impl Files>, idle: Duration) {
    let mut connected = JoinSet::new();
    loop {
        let due = lock(&state).used + idle;
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) if connected.len() < CONNECTIONS => {
                    connected.spawn(serve(stream, at, state.clone(), files.clone()));
                }
                Ok(_) => {}
                // Out of files, say.
                Err(e) => {
                    tracing::warn!(error = %e, "the stream server can't accept a connection");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
            Some(_) = connected.join_next() => lock(&state).used = Instant::now(),
            () = tokio::time::sleep_until(due), if connected.is_empty() => {
                let mut state = lock(&state);
                if state.used + idle <= Instant::now() {
                    state.urls.clear();
                    // This task, which is over.
                    state.server = None;
                    return;
                }
            }
        }
    }
}

/// Serves one connection to `at`.
async fn serve(stream: TcpStream, at: SocketAddr, state: Arc<Mutex<State>>, files: Weak<impl Files>) {
    let answers = service_fn(move |request: Request<Incoming>| {
        let (state, files) = (state.clone(), files.clone());
        async move { Ok::<_, std::convert::Infallible>(answer(&request, at, &state, &files).await) }
    });
    // What goes wrong is the player's connection: it's over, and it tries again.
    let _ = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(ASKS_WITHIN)
        .max_buf_size(LONGEST_HEAD)
        .serve_connection(TokioIo::new(stream), answers)
        .await;
}

async fn answer(request: &Request<Incoming>, at: SocketAddr, state: &Mutex<State>, files: &Weak<impl Files>) -> Response<Body> {
    if !is_ours(request, at) {
        return empty(StatusCode::FORBIDDEN);
    }
    let token = request.uri().path().split('/').nth(1).unwrap_or_default();
    let Some(Target { id, file }) = lock(state).urls.get(token).copied() else { return empty(StatusCode::NOT_FOUND) };
    let head = match *request.method() {
        Method::GET => false,
        Method::HEAD => true,
        _ => {
            let mut refused = empty(StatusCode::METHOD_NOT_ALLOWED);
            refused.headers_mut().insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
            return refused;
        }
    };
    let Some(files) = files.upgrade() else { return empty(StatusCode::NOT_FOUND) };
    let found = files.file(id, file).await;
    drop(files);
    match found {
        Ok(Some(source)) => file_of(source, request.headers(), head),
        // Checked, moved, set Off: not now.
        Ok(None) => empty(StatusCode::SERVICE_UNAVAILABLE),
        Err(_) => empty(StatusCode::NOT_FOUND),
    }
}

/// Whether `request` is to this server by its own address, `at`.
fn is_ours<B>(request: &Request<B>, at: SocketAddr) -> bool {
    let at = at.to_string();
    let mut hosts = request.headers().get_all(header::HOST).into_iter();
    let host = hosts.next().is_some_and(|host| host.as_bytes() == at.as_bytes()) && hosts.next().is_none();
    host && request.uri().authority().is_none_or(|authority| authority.as_str() == at)
}

/// What's asked of `source` by a request with `headers`, its `head` alone or with its bytes.
fn file_of(source: Source, headers: &HeaderMap, head: bool) -> Response<Body> {
    let len = source.len;
    // A HEAD has no range; nor has one that's only for a file as it was (`If-Range`), as nothing here says how it was.
    let header = headers.get(header::RANGE).filter(|_| !head && !headers.contains_key(header::IF_RANGE));
    let (status, range) = match range::asked(header.and_then(|range| range.to_str().ok()), len) {
        Asked::Whole => (StatusCode::OK, 0..len),
        Asked::Part(range) => (StatusCode::PARTIAL_CONTENT, range),
        Asked::Nothing => (StatusCode::RANGE_NOT_SATISFIABLE, 0..0),
    };
    let mut answer = empty(status);
    let headers = answer.headers_mut();
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(range.end - range.start));
    let content_range = match status {
        StatusCode::PARTIAL_CONTENT => Some(format!("bytes {}-{}/{len}", range.start, range.end - 1)),
        StatusCode::RANGE_NOT_SATISFIABLE => Some(format!("bytes */{len}")),
        _ => None,
    };
    if let Some(content_range) = content_range.and_then(|range| HeaderValue::try_from(range).ok()) {
        headers.insert(header::CONTENT_RANGE, content_range);
    }
    if status != StatusCode::RANGE_NOT_SATISFIABLE
        && let Some(media_type) = media_type(&source.path)
    {
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(media_type));
    }
    let left = range.end - range.start;
    if !head && left > 0 {
        *answer.body_mut() = Body { reading: Some(source.read(range)), left };
    }
    answer
}

/// An answer with no body.
fn empty(status: StatusCode) -> Response<Body> {
    let mut answer = Response::new(Body { reading: None, left: 0 });
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    // A player keeps no copy of the URL or of what's there, nor guesses what it is; a page shows none of it.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    answer
}

/// A file's bytes as they're read: `left` of them still, or it fails, which closes the connection.
struct Body {
    reading: Option<Reading>,
    left: u64,
}

impl hyper::body::Body for Body {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        let Some(reading) = &mut self.reading else { return Poll::Ready(None) };
        Poll::Ready(match ready!(reading.poll(cx)) {
            Some(chunk) => {
                self.left -= chunk.len() as u64;
                Some(Ok(Frame::data(chunk.into())))
            }
            None if self.left == 0 => None,
            None => Some(Err(std::io::ErrorKind::UnexpectedEof.into())),
        })
    }

    fn is_end_stream(&self) -> bool {
        self.left == 0
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

/// 128 bits from the system's random source, in hex.
fn random() -> std::io::Result<String> {
    let mut bits = [0; 16];
    std::fs::File::open(Path::new("/dev/urandom"))?.read_exact(&mut bits)?;
    Ok(bits.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A file's name as part of a URL's path.
fn encoded(name: &[u8]) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    name.iter().map(|&b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}
