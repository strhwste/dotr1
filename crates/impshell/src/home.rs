//! The keeper of the owner's home servers' endpoints: a file in the safe for each role, which the window's scanned code
//! becomes, read once the partition is settled and told to the main loop, which hands them to the parts that use them.

use crate::log;
use crate::storage::Data;
use crate::sync::Board;
use crate::sys;
use r1_funcore::domain::home::{Report, State};
use r1_funcore::openai::home::{self, DIRECTORY, Endpoint, Order, Role};
use std::io;
use std::os::fd::RawFd;
use std::sync::Arc;

struct Shared {
    board: Board<State>,
    data: Data,
}

impl Shared {
    fn note(&self, role: Role, kept: Option<Endpoint>, done: Option<bool>) {
        let mut state = self.board.lock();
        state.note(role, kept);
        if let Some(done) = done {
            state.note_done(done);
        }
        drop(state);
        self.board.raise();
    }

    fn read(&self, role: Role) -> Option<Endpoint> {
        match self.data.text(DIRECTORY, role.to_word()) {
            Ok(Some(text)) => {
                Endpoint::parse(&text).inspect_err(|_| log!("home: the kept {} is unreadable", role.to_word())).ok()
            }
            Ok(None) => None,
            Err(e) => {
                log!("home: the {} is not read: {e}", role.to_word());
                None
            }
        }
    }

    fn carry_out(&self, order: &Order) -> io::Result<()> {
        match order {
            Order::Keep(endpoint) => {
                self.data.put(DIRECTORY, endpoint.role().to_word(), endpoint.to_file_text().as_bytes())
            }
            Order::Forget(role) => self.data.remove(DIRECTORY, role.to_word()),
        }
    }
}

fn work(shared: &Shared) -> ! {
    let is_settled = shared.data.wait_settled();
    for role in Role::ALL {
        let kept = if is_settled { shared.read(role) } else { None };
        log!("{}", home::to_kept_line(role, kept.as_ref()));
        shared.note(role, kept, None);
    }
    loop {
        let order = shared.board.wait(State::take_order);
        let role = match &order {
            Order::Keep(endpoint) => endpoint.role(),
            Order::Forget(role) => *role,
        };
        match shared.carry_out(&order) {
            Ok(()) => {
                let kept = match order {
                    Order::Keep(endpoint) => Some(endpoint),
                    Order::Forget(_) => None,
                };
                log!("{}", home::to_kept_line(role, kept.as_ref()));
                shared.note(role, kept, Some(true));
            }
            Err(e) => {
                log!("home: the {} is not kept: {e}", role.to_word());
                let kept = shared.read(role);
                shared.note(role, kept, Some(false));
            }
        }
    }
}

/// The main loop's handle of the home servers' keeper.
pub struct Homes {
    shared: Arc<Shared>,
}

impl Homes {
    /// Starts the thread, which reads the kept endpoints once the partition is settled and carries out the orders.
    pub fn start(data: Data) -> io::Result<Homes> {
        let shared = Arc::new(Shared { board: Board::new(State::default())?, data });
        let worker = Arc::clone(&shared);
        sys::spawn_background("home", move || work(&worker))?;
        Ok(Homes { shared })
    }

    /// Readable when a kept endpoint or an order's outcome is news.
    pub fn fd(&self) -> RawFd {
        self.shared.board.fd()
    }

    /// Hands an order to the thread.
    pub fn give(&self, order: Order) {
        self.shared.board.lock().give(order);
        self.shared.board.notify();
    }

    /// Takes the report since the last.
    pub fn latest(&self) -> Report {
        self.shared.board.take(State::take_report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::Epoll;
    use std::time::Duration;

    #[test]
    fn no_partition_keeps_nothing() {
        let homes = Homes::start(Data::unusable()).unwrap();
        let mut epoll = Epoll::with_fd(homes.fd());
        assert!(!epoll.wait(Some(Duration::from_secs(5))).unwrap().is_empty(), "the thread tells what is kept");
        let mut kept = Vec::new();
        while kept.len() < Role::ALL.len() {
            kept.extend(homes.latest().kept);
        }
        assert_eq!(kept, [(Role::Agent, None), (Role::Gateway, None)], "a partition that never settles keeps none");
        let code = format!("r1metal-endpoint 1\nrole agent\nurl https://homeserver\nkey k\npin sha256:{}", "ab".repeat(32));
        homes.give(Order::Keep(Endpoint::parse(&code).unwrap()));
        let report = loop {
            let report = homes.latest();
            if report.done.is_some() {
                break report;
            }
            epoll.wait(Some(Duration::from_secs(5))).unwrap();
        };
        assert_eq!(report.kept, [(Role::Agent, None)], "nor is one kept there");
        assert_eq!(report.done, Some(false));
    }
}
