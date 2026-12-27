//! The server: one thread of its own that listens on 127.0.0.1 until it is stopped
//! (MG-REQ-1430).

use mergus_contracts::Text;
use std::collections::BTreeMap;
use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request};
use axum::http::Method;
use axum::middleware::{Next, from_fn_with_state};
use axum::routing::{get, post};
use axum::{Router, body::Body, extract::State, http::Response};
use mergus_runtime::{ActionRequest, Interface, ListenError, Listening, LiveEvent, Offer, Served};
use tokio::net::TcpListener;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::watch;
use tokio::time::timeout;

use crate::events::Events;
use crate::gate::{self, EVENTS, RUN, SESSION};
use crate::pages::{self, Pages};
use crate::sessions::Sessions;
use crate::{api, embedded};

/// The most bytes of a body: no request of this API has a long one.
const LONGEST_BODY: usize = 64 * 1024;

/// How long the last answers have to leave, once the requests that write are answered.
const LEAVE: Duration = Duration::from_secs(1);

/// The requests kept for a log that nobody takes.
const LOGGED: usize = 10_000;

/// The interface of Mergus over HTTP, for the browser of the person who starts `mergus ui`.
pub struct Server {
    pages: Arc<Pages>,
}

impl Server {
    /// The server of the UI that this program holds (MG-REQ-1436).
    #[must_use]
    pub fn embedded() -> Self {
        Self::with(embedded::files().map(|file| (file.path.to_owned(), file.bytes)))
    }

    /// The server of the UI made of `files`, each by its path from the root of the UI.
    #[must_use]
    pub fn with(files: impl IntoIterator<Item = (String, &'static [u8])>) -> Self {
        Self {
            pages: Arc::new(Pages::new(files.into_iter().collect::<BTreeMap<_, _>>())),
        }
    }
}

impl Interface for Server {
    fn manifest(&self) -> Option<&[u8]> {
        self.pages.manifest()
    }

    fn listen(&self, port: Option<u16>, stream: &str) -> Result<Box<dyn Listening>, ListenError> {
        let failed = |error: io::Error| match error.kind() {
            io::ErrorKind::AddrInUse => ListenError::InUse,
            _ => ListenError::Failed(Text::verbatim(error.to_string())),
        };
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(failed)?;
        // MG-REQ-1430.1: no other computer reaches it.
        let address = (Ipv4Addr::LOCALHOST, port.unwrap_or(0));
        let listener = runtime
            .block_on(TcpListener::bind(address))
            .map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let (asks, asked) = mpsc::channel();
        let shared = Arc::new(Shared::new(port, stream, Arc::clone(&self.pages), asks));
        let serving = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("mergus-http".to_owned())
            .spawn(move || serve(&runtime, listener, &serving))
            .map_err(failed)?;
        Ok(Box::new(Running {
            port,
            shared,
            asked: Mutex::new(asked),
            thread: Mutex::new(Some(thread)),
        }))
    }
}

/// What every request of a server shares.
pub(crate) struct Shared {
    /// The `Host` of a request to this server.
    host: String,
    /// The origin of its own page.
    origin: String,
    pages: Arc<Pages>,
    sessions: Sessions,
    events: Events,
    asks: mpsc::Sender<ActionRequest>,
    log: Mutex<Vec<Served>>,
    /// Whether the server stops, and how long the requests that write have.
    stopping: watch::Sender<bool>,
    wait: Mutex<Duration>,
    /// The requests that write and are not answered yet.
    writing: AtomicUsize,
    /// Wakes who waits for [`Shared::writing`] to be none.
    written: watch::Sender<()>,
}

impl Shared {
    fn new(port: u16, stream: &str, pages: Arc<Pages>, asks: mpsc::Sender<ActionRequest>) -> Self {
        // A browser leaves the usual port of HTTP out of both.
        let host = match port {
            80 => Ipv4Addr::LOCALHOST.to_string(),
            port => format!("{}:{port}", Ipv4Addr::LOCALHOST),
        };
        Self {
            origin: format!("http://{host}"),
            host,
            pages,
            sessions: Sessions::new(port),
            events: Events::new(stream),
            asks,
            log: Mutex::default(),
            stopping: watch::Sender::new(false),
            wait: Mutex::default(),
            writing: AtomicUsize::new(0),
            written: watch::Sender::new(()),
        }
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    pub(crate) fn origin(&self) -> &str {
        &self.origin
    }

    pub(crate) fn pages(&self) -> &Pages {
        &self.pages
    }

    pub(crate) fn sessions(&self) -> &Sessions {
        &self.sessions
    }

    pub(crate) fn events(&self) -> &Events {
        &self.events
    }

    /// Whether the server stops, as it changes.
    pub(crate) fn stopping(&self) -> watch::Receiver<bool> {
        self.stopping.subscribe()
    }

    /// Hands `request` to the command. When the command ended it is dropped, and with it who
    /// waits for its answer.
    pub(crate) fn ask(&self, request: ActionRequest) {
        drop(self.asks.send(request));
    }

    /// Keeps `served` for the log.
    pub(crate) fn served(&self, served: Served) {
        let mut log = lock(&self.log);
        if log.len() < LOGGED {
            log.push(served);
        }
    }
}

/// A server that listens.
struct Running {
    port: u16,
    shared: Arc<Shared>,
    asked: Mutex<mpsc::Receiver<ActionRequest>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Listening for Running {
    fn address(&self) -> String {
        format!("http://{}:{}/", Ipv4Addr::LOCALHOST, self.port)
    }

    fn offer(&self, offer: Offer) {
        self.shared.sessions.offer(Some(offer));
    }

    fn withdraw(&self) {
        self.shared.sessions.offer(None);
    }

    fn taken(&self) -> bool {
        self.shared.sessions.taken()
    }

    fn tell(&self, event: LiveEvent) {
        self.shared.events.tell(&event);
    }

    fn asked(&self, wait: Duration) -> Option<ActionRequest> {
        lock(&self.asked).recv_timeout(wait).ok()
    }

    fn served(&self) -> Vec<Served> {
        std::mem::take(&mut lock(&self.shared.log))
    }

    fn stop(&self, wait: Duration) {
        let Some(thread) = lock(&self.thread).take() else {
            return;
        };
        *lock(&self.shared.wait) = wait;
        self.shared.stopping.send_replace(true);
        // A thread that panicked serves nobody either.
        drop(thread.join());
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop(Duration::ZERO);
    }
}

/// Serves `listener` until the server stops, then until the requests that write are answered or
/// have no more time.
fn serve(runtime: &Runtime, listener: TcpListener, shared: &Arc<Shared>) {
    let app = Router::new()
        .route(SESSION, post(api::session))
        .route(EVENTS, get(api::live))
        .route(RUN, post(api::run))
        .route("/pieces/{module}/{piece}/{*path}", get(pages::piece))
        .fallback_service(get(pages::ui).with_state(Arc::clone(shared)))
        .layer(from_fn_with_state(Arc::clone(shared), count))
        .layer(DefaultBodyLimit::max(LONGEST_BODY))
        .layer(from_fn_with_state(Arc::clone(shared), gate::pass))
        .with_state(Arc::clone(shared));
    let mut stopping = shared.stopping();
    let stopped = async move {
        // An error means that nobody can stop it any more.
        drop(stopping.wait_for(|stopping| *stopping).await);
    };
    runtime.block_on(async {
        let served = axum::serve(listener, app).with_graceful_shutdown(stopped);
        tokio::select! {
            _ = served => {}
            () = over(shared) => {}
        }
    });
}

/// Ends when the server stops and the requests that write were answered, or had their time.
async fn over(shared: &Shared) {
    drop(shared.stopping().wait_for(|stopping| *stopping).await);
    let wait = *lock(&shared.wait);
    let answered = async {
        let mut written = shared.written.subscribe();
        while shared.writing.load(Ordering::SeqCst) > 0 {
            if written.changed().await.is_err() {
                break;
            }
        }
    };
    if timeout(wait, answered).await.is_ok() {
        tokio::time::sleep(LEAVE).await;
    }
}

/// Counts `request` while it is answered, when it writes.
async fn count(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response<Body> {
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        return next.run(request).await;
    }
    /// Counts until it is dropped: a page may go away before its answer.
    struct Writing(Arc<Shared>);
    impl Drop for Writing {
        fn drop(&mut self) {
            self.0.writing.fetch_sub(1, Ordering::SeqCst);
            self.0.written.send_replace(());
        }
    }
    shared.writing.fetch_add(1, Ordering::SeqCst);
    let _writing = Writing(shared);
    next.run(request).await
}

/// What `mutex` holds, whatever happened to a thread that held it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Arc, LOGGED, Pages, Served, Shared, lock, mpsc};

    /// What the requests to a server on `port` share.
    fn shared(port: u16) -> Shared {
        Shared::new(
            port,
            "s",
            Arc::new(Pages::new([].into())),
            mpsc::channel().0,
        )
    }

    #[test]
    fn mg_req_1431_3_a_browser_leaves_out_the_usual_port() {
        for (port, host) in [(80, "127.0.0.1"), (4173, "127.0.0.1:4173")] {
            let shared = shared(port);
            assert_eq!(shared.host(), host);
            assert_eq!(shared.origin(), format!("http://{host}"));
        }
    }

    #[test]
    fn mg_req_1458_1_a_log_that_nobody_takes_has_an_end() {
        let shared = shared(4173);
        for status in [404].into_iter().cycle().take(LOGGED + 1) {
            shared.served(Served {
                method: "GET",
                route: "unknown",
                status,
                took: Duration::ZERO,
                trace: None,
            });
        }
        assert_eq!(lock(&shared.log).len(), LOGGED);
    }
}
