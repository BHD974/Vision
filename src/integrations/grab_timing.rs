//! Phase durations only. The enclosing delegated span supplies the opaque operation ID.
use super::Choice;
use std::time::Instant;

pub(super) struct Trace {
    delegated: bool,
    start: Instant,
}

impl Trace {
    pub(super) fn start(choice: &Choice) -> Self {
        Self {
            delegated: matches!(choice, Choice::Delegated(_)),
            start: Instant::now(),
        }
    }

    pub(super) fn dispatched<'a, T>(&mut self, selected: &'a T) -> Option<&'a T> {
        self.mark("dispatch");
        self.delegated.then_some(selected)
    }

    pub(super) fn mark(&mut self, phase: &'static str) {
        if self.delegated {
            let elapsed_ms = self.start.elapsed().as_millis() as u64;
            tracing::info!(phase, elapsed_ms, "ARR phase completed");
            self.start = Instant::now();
        }
    }
}
