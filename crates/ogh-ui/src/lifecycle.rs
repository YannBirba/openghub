//! Closing versus quitting (F-TRY-03), decided apart from GPUI so it can be
//! tested.
//!
//! * Closing the last window ends the UI process only: the agent keeps
//!   running (tray icon, profiles, macros).
//! * "Quit" (tray menu) stops the agent, which first broadcasts
//!   `/agent/quit` to the UI: the UI then exits as well.

/// What may end the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitTrigger {
    /// A window was closed; `windows_left` are still open.
    WindowClosed { windows_left: usize },
    /// The agent announced it quits (`/agent/quit`, tray "Quit").
    AgentQuit,
}

/// What to do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitPlan {
    /// The UI process exits.
    pub quit_ui: bool,
    /// The agent is (or is being) stopped too.
    pub agent_stops: bool,
}

/// The decision for `trigger`.
pub fn exit_plan(trigger: ExitTrigger) -> ExitPlan {
    match trigger {
        ExitTrigger::WindowClosed { windows_left } => ExitPlan { quit_ui: windows_left == 0, agent_stops: false },
        ExitTrigger::AgentQuit => ExitPlan { quit_ui: true, agent_stops: true },
    }
}

#[cfg(test)]
mod tests {
    use super::{exit_plan, ExitPlan, ExitTrigger};

    /// Closing the last window quits the UI alone; another open window
    /// keeps it running.
    #[test]
    fn closing_the_window_quits_the_ui_only() {
        assert_eq!(
            exit_plan(ExitTrigger::WindowClosed { windows_left: 0 }),
            ExitPlan { quit_ui: true, agent_stops: false }
        );
        assert_eq!(
            exit_plan(ExitTrigger::WindowClosed { windows_left: 1 }),
            ExitPlan { quit_ui: false, agent_stops: false }
        );
    }

    /// "Quit" from the tray: the agent stops and the UI exits with it.
    #[test]
    fn quit_from_the_tray_ends_both() {
        assert_eq!(exit_plan(ExitTrigger::AgentQuit), ExitPlan { quit_ui: true, agent_stops: true });
    }
}
