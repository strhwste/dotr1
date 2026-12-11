//! The keeper of the owner's home servers' endpoints: the order the window that scans gives it, and what it tells the
//! main loop.

use crate::openai::home::{Endpoint, Order, Role};
use alloc::vec::Vec;

/// What the main loop takes of the keeper.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Report {
    /// Each role's endpoint kept, or none, where that changed, in the order they changed.
    pub kept: Vec<(Role, Option<Endpoint>)>,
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

    /// Notes a role's endpoint kept now, read at the start or after an order.
    pub fn note(&mut self, role: Role, kept: Option<Endpoint>) {
        self.report.kept.retain(|(noted, _)| *noted != role);
        self.report.kept.push((role, kept));
    }

    /// Notes how an order went.
    pub fn note_done(&mut self, done: bool) {
        self.report.done = Some(done);
    }

    /// The report since it was last taken.
    pub fn take_report(&mut self) -> Report {
        core::mem::take(&mut self.report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::vec;

    #[test]
    fn orders_and_reports() {
        let mut state = State::default();
        assert_eq!(state.take_order(), None);
        state.note(Role::Agent, None);
        state.note(Role::Gateway, None);
        let report = state.take_report();
        assert_eq!(report.kept, [(Role::Agent, None), (Role::Gateway, None)], "the start tells what is kept");
        assert_eq!(state.take_report(), Report::default(), "once");
        let code = format!("r1metal-endpoint 1\nrole agent\nurl https://homeserver\nkey k\npin sha256:{}", "ab".repeat(32));
        let endpoint = Endpoint::parse(&code).unwrap();
        state.give(Order::Keep(endpoint.clone()));
        assert_eq!(state.take_order(), Some(Order::Keep(endpoint.clone())));
        assert_eq!(state.take_order(), None);
        state.note(Role::Agent, None);
        state.note(Role::Agent, Some(endpoint.clone()));
        state.note_done(true);
        assert_eq!(state.take_report(), Report { kept: vec![(Role::Agent, Some(endpoint))], done: Some(true) });
    }
}
