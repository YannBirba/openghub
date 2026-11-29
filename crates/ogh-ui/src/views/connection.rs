//! Agent link state and the "agent disconnected" banner (UF-02 / UF-16):
//! a veil over the content (reading allowed, editing paused), exponential
//! reconnection back-off (1, 2, 4, 8 then 16 s), a countdown and "retry now".
//! Driven by a simulated link until `ogh-agent` is wired
//! (`OGH_DEMO_DISCONNECTED=1` starts disconnected).

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::i18n::{t, t_args};
use crate::theme::{color, radius, space, text_size};
use crate::widgets::{ButtonKind, button, icon};

/// Reconnection back-off in seconds, by attempt (last value repeats).
pub const BACKOFF_S: [u64; 5] = [1, 2, 4, 8, 16];

pub fn backoff(attempt: u32) -> u64 {
    BACKOFF_S[(attempt as usize).min(BACKOFF_S.len() - 1)]
}

/// How long the agent must stay absent before the UI starts a new one
/// (F-TRY-04).
pub const RELAUNCH_AFTER: Duration = Duration::from_secs(60);

pub fn may_relaunch(down_for: Duration) -> bool {
    down_for >= RELAUNCH_AFTER
}

#[derive(Clone, Debug, Default)]
pub struct AgentLink {
    pub connected: bool,
    pub attempt: u32,
    /// Seconds until the next automatic attempt.
    pub countdown: u64,
    pub reconnecting: bool,
    /// At least one successful connection happened (for the toast).
    pub ever_connected: bool,
    /// `OGH_DEMO_DISCONNECTED`: automatic attempts fail on purpose.
    pub simulate_outage: bool,
    /// Bumped on every state change so stale timers stop.
    pub generation: u64,
    /// When the agent was lost (`None` while connected).
    pub down_since: Option<std::time::Instant>,
}

impl OpenGHubApp {
    pub fn agent_disconnected(&mut self, cx: &mut Context<Self>) {
        self.startup.settle();
        self.link.connected = false;
        self.link.attempt = 0;
        self.link.reconnecting = false;
        self.link.countdown = backoff(0);
        self.link.down_since.get_or_insert_with(std::time::Instant::now);
        self.link.generation += 1;
        self.schedule_reconnect(cx);
        cx.notify();
    }

    /// Ticks once per second while disconnected (no timer otherwise).
    fn schedule_reconnect(&mut self, cx: &mut Context<Self>) {
        let generation = self.link.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep = this.update(cx, |this, cx| {
                    if this.link.connected || this.link.generation != generation {
                        return false;
                    }
                    if this.link.reconnecting {
                        return true;
                    }
                    this.link.countdown = this.link.countdown.saturating_sub(1);
                    if this.link.countdown == 0 {
                        this.try_reconnect(false, cx);
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// One reconnection attempt: reconnects to (or restarts) the agent
    /// process, or starts one in-process as a last resort. With
    /// `OGH_DEMO_DISCONNECTED`, automatic attempts fail on purpose so the
    /// back-off stays visible; "retry now" connects for real.
    pub fn try_reconnect(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.link.connected || self.link.reconnecting {
            return;
        }
        self.link.reconnecting = true;
        let generation = self.link.generation;
        let simulate_failure = self.link.simulate_outage && !manual;
        let was_ws = self.link.ever_connected && !self.link.simulate_outage;
        let relaunch = self.link.down_since.is_some_and(|since| may_relaunch(since.elapsed()));
        cx.spawn(async move |this, cx| {
            let started = std::time::Instant::now();
            let res = if simulate_failure {
                Err("simulated outage".to_string())
            } else if was_ws && !relaunch {
                cx.background_spawn(async { crate::agent_link::AgentClient::attach_ws() }).await
            } else if was_ws {
                cx.background_spawn(async { crate::agent_link::AgentClient::reconnect_ws() }).await
            } else {
                cx.background_spawn(async { crate::agent_link::AgentClient::connect() }).await
            };
            // Keep the spinner visible long enough to be read.
            let min = Duration::from_millis(600);
            if let Some(rest) = min.checked_sub(started.elapsed()) {
                cx.background_executor().timer(rest).await;
            }
            let _ = this.update(cx, |this, cx| {
                if this.link.generation != generation {
                    return;
                }
                this.link.reconnecting = false;
                match res {
                    Ok(client) => {
                        this.link.simulate_outage = false;
                        this.link.ever_connected = true;
                        this.on_agent_connected(client, cx);
                    }
                    Err(e) => {
                        tracing::debug!("reconnect failed: {e}");
                        this.link.attempt += 1;
                        this.link.countdown = backoff(this.link.attempt);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn render_connection_banner(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.link.connected {
            return None;
        }
        let spinning = self.link.reconnecting;
        let spinner = icon(IconName::LoaderCircle, px(16.), color::warning());
        let spinner = if spinning && crate::app::ambient_motion(window, cx) {
            spinner
                .with_animation(
                    "reconnect-spin",
                    Animation::new(Duration::from_millis(900)).repeat(),
                    |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
                )
                .into_any_element()
        } else {
            spinner.into_any_element()
        };
        Some(
            div()
                .id("agent-banner")
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::XL)
                .py(space::SM)
                .bg(color::warning().opacity(0.10))
                .border_b_1()
                .border_color(color::warning().opacity(0.4))
                .child(icon(IconName::Unplug, px(18.), color::warning()))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(text_size::SMALL)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color::warning())
                                .child(t("OGH_AGENT_DISCONNECTED")),
                        )
                        .child(
                            div()
                                .text_size(text_size::CAPTION)
                                .text_color(color::text_secondary())
                                .child(t("OGH_AGENT_READ_ONLY")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::SM)
                        .text_size(text_size::SMALL)
                        .font_features(crate::fonts::tabular())
                        .text_color(color::text_secondary())
                        .child(spinner)
                        .child(if spinning {
                            t("OGH_AGENT_RECONNECTING")
                        } else {
                            t_args("OGH_AGENT_RETRY_IN", &[("N", &self.link.countdown.to_string())])
                        }),
                )
                .child(
                    div().rounded(radius::MD).child(button(
                        "agent-retry",
                        t("OGH_AGENT_RETRY_NOW"),
                        ButtonKind::Ghost,
                        cx.listener(|this, _, _, cx| this.try_reconnect(true, cx)),
                    )),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{backoff, may_relaunch};

    #[test]
    fn backoff_caps_at_sixteen_seconds() {
        let seq: Vec<u64> = (0..7).map(backoff).collect();
        assert_eq!(seq, vec![1, 2, 4, 8, 16, 16, 16]);
    }

    /// F-TRY-04: a missing agent is restarted only after a minute away.
    #[test]
    fn agent_is_relaunched_only_after_a_minute() {
        use std::time::Duration;
        assert!(!may_relaunch(Duration::from_secs(59)));
        assert!(may_relaunch(Duration::from_secs(60)));
    }
}
