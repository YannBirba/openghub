//! Open G HUB's agent embedded in the conformance process.

use anyhow::Context;
use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_protocol::Request;
use serde_json::Value;

use crate::target::{Target, WireRequest, WsTarget};

/// An in-process [`AgentHandle`].
///
/// By default the agent also listens on an ephemeral WebSocket port and the
/// corpus goes through it, so that the whole wire path (envelope parsing,
/// invalid texts…) is exercised. [`InProcessTarget::direct`] instead calls
/// [`AgentHandle::request_blocking`]: texts that do not parse as a
/// [`Request`] then get no answer.
pub struct InProcessTarget {
    handle: AgentHandle,
    ws: Option<WsTarget>,
}

impl InProcessTarget {
    /// Starts a simulated agent (in-memory store, simulated G502 HERO) with
    /// a WebSocket server on an ephemeral port.
    pub fn simulated() -> anyhow::Result<Self> {
        let handle = Agent::start_in_background(AgentConfig::simulated().with_port(0))
            .context("starting the in-process agent")?;
        let addr = handle
            .ws_addr()
            .context("the agent has no WebSocket server")?;
        let ws = WsTarget::connect(&format!("ws://{addr}"))?;
        Ok(Self {
            handle,
            ws: Some(ws),
        })
    }

    /// Wraps an existing handle, bypassing the WebSocket layer.
    pub fn direct(handle: AgentHandle) -> Self {
        Self { handle, ws: None }
    }

    /// The agent.
    pub fn handle(&self) -> &AgentHandle {
        &self.handle
    }
}

impl Drop for InProcessTarget {
    fn drop(&mut self) {
        self.ws = None;
        block_on(self.handle.shutdown());
    }
}

/// Polls a future to completion on the current thread (the agent's own
/// runtime does the work; this only waits for it).
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    use std::sync::Arc;
    use std::task::{Context as TaskContext, Poll, Wake, Waker};

    struct Thread(std::thread::Thread);
    impl Wake for Thread {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Thread(std::thread::current())));
    let mut cx = TaskContext::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

impl Target for InProcessTarget {
    fn name(&self) -> String {
        match &self.ws {
            Some(ws) => format!("in-process ogh-agent --sim ({})", ws.name()),
            None => "in-process ogh-agent --sim (direct)".into(),
        }
    }

    fn exchange(&mut self, requests: &[WireRequest]) -> anyhow::Result<Vec<Option<Value>>> {
        if let Some(ws) = &mut self.ws {
            return ws.exchange(requests);
        }
        requests
            .iter()
            .map(|r| {
                anyhow::ensure!(
                    crate::corpus::READ_ONLY_VERBS.contains(&r.verb.as_str()),
                    "refusing verb {}",
                    r.verb
                );
                Ok(match serde_json::from_str::<Request>(&r.text) {
                    Ok(req) => Some(serde_json::to_value(self.handle.request_blocking(req))?),
                    Err(_) => None,
                })
            })
            .collect()
    }
}
