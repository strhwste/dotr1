//! The keeper of the owner's agent endpoint: the order the window that scans gives it, and what it tells the main loop.

use crate::openai::agent::{Endpoint, Order};

/// What the main loop takes of the keeper.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Report {
    /// The endpoint kept, or none, where that changed.
    pub kept: Option<Option<Endpoint>>,
    /// Whether the last order was carried out, where one was.
    pub done: Option<bool>,
}

/// The keeper's state, shared by its thread and the main loop.
#[derive(Debug, Default)]
pub struct State {
    order: Option<Order>,
    report: Report,
}

impl State {
    /// Takes an order for the thread.
    pub fn give(&mut self, order: Order) {
        self.order = Some(order);
    }

    /// The thread's next order.
    pub fn take_order(&mut self) -> Option<Order> {
        self.order.take()
    }

    /// Notes the endpoint kept now, read at the start or after an order; `done` tells how an order went.
    pub fn note(&mut self, kept: Option<Endpoint>, done: Option<bool>) {
        self.report.kept = Some(kept);
        self.report.done = done.or(self.report.done);
    }

    /// The report since it was last taken.
    pub fn take_report(&mut self) -> Report {
        core::mem::take(&mut self.report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_and_reports() {
        let mut state = State::default();
        assert_eq!(state.take_order(), None);
        state.note(None, None);
        assert_eq!(state.take_report(), Report { kept: Some(None), done: None }, "the start tells what is kept");
        assert_eq!(state.take_report(), Report::default(), "once");
        let endpoint = Endpoint::parse("https://box.ts.net\nk").unwrap();
        state.give(Order::Keep(endpoint.clone()));
        assert_eq!(state.take_order(), Some(Order::Keep(endpoint.clone())));
        assert_eq!(state.take_order(), None);
        state.note(Some(endpoint.clone()), Some(true));
        assert_eq!(state.take_report(), Report { kept: Some(Some(endpoint)), done: Some(true) });
    }
}
