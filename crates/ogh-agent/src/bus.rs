//! Event bus: every broadcast goes through one tokio broadcast channel;
//! subscribers filter by path.

use std::pin::Pin;
use std::task::{Context, Poll};

use ogh_protocol::{Broadcast, PathTemplate};
use tokio::sync::broadcast;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};

/// Capacity of the bus; a subscriber lagging by more loses messages (and
/// a warning is logged).
const CAPACITY: usize = 256;

/// The agent's broadcast channel.
#[derive(Debug, Clone)]
pub(crate) struct Bus {
    tx: broadcast::Sender<Broadcast>,
}

impl Bus {
    pub(crate) fn new() -> Self {
        Self {
            tx: broadcast::channel(CAPACITY).0,
        }
    }

    /// Publishes a broadcast (no-op without receivers).
    pub(crate) fn publish(&self, b: Broadcast) {
        tracing::trace!(path = %b.path, "broadcast");
        let _ = self.tx.send(b);
    }

    /// A sender for threads outside the runtime (script console).
    pub(crate) fn sender(&self) -> broadcast::Sender<Broadcast> {
        self.tx.clone()
    }

    pub(crate) fn receiver(&self) -> broadcast::Receiver<Broadcast> {
        self.tx.subscribe()
    }
}

/// Which paths a [`Subscription`] receives.
#[derive(Debug, Clone)]
pub(crate) enum PathFilter {
    Exact(String),
    Template(PathTemplate),
}

impl PathFilter {
    pub(crate) fn new(path: &str) -> Self {
        match PathTemplate::parse(path) {
            Ok(t) if t.has_params() => Self::Template(t),
            _ => Self::Exact(path.to_owned()),
        }
    }

    pub(crate) fn matches(&self, path: &str) -> bool {
        match self {
            Self::Exact(p) => p == path,
            Self::Template(t) => t.matches(path).is_some(),
        }
    }
}

/// Broadcasts of one path (or path template such as
/// `/lighting/%(id)s/state`), as an async stream.
///
/// Works on any executor (tokio's channels are runtime agnostic).
pub struct Subscription {
    filter: PathFilter,
    inner: BroadcastStream<Broadcast>,
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscription")
            .field("filter", &self.filter)
            .finish()
    }
}

impl Subscription {
    pub(crate) fn new(bus: &Bus, path: &str) -> Self {
        Self {
            filter: PathFilter::new(path),
            inner: BroadcastStream::new(bus.receiver()),
        }
    }

    /// Next broadcast, `None` once the agent stopped.
    pub async fn recv(&mut self) -> Option<Broadcast> {
        self.next().await
    }
}

impl Stream for Subscription {
    type Item = Broadcast;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Broadcast>> {
        loop {
            match Pin::new(&mut self.inner).poll_next(cx) {
                Poll::Ready(Some(Ok(b))) => {
                    if self.filter.matches(&b.path) {
                        return Poll::Ready(Some(b));
                    }
                }
                Poll::Ready(Some(Err(BroadcastStreamRecvError::Lagged(n)))) => {
                    tracing::warn!("subscription lagged, {n} broadcasts lost");
                }
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
