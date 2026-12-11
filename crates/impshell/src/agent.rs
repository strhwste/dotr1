//! The keeper of the owner's agent's endpoint: the file in the safe that the window's scanned code becomes, read once
//! the partition is settled and told to the main loop, which hands it to the robot's turns.

use crate::log;
use crate::storage::Data;
use crate::sync::Board;
use crate::sys;
use r1_funcore::domain::agent::{Report, State};
use r1_funcore::openai::agent::{self, DIRECTORY, Endpoint, FILE, Order};
use std::io;
use std::os::fd::RawFd;
use std::sync::Arc;

struct Shared {
    board: Board<State>,
    data: Data,
}

impl Shared {
    fn note(&self, kept: Option<Endpoint>, done: Option<bool>) {
        self.board.lock().note(kept, done);
        self.board.raise();
    }

    fn read(&self) -> Option<Endpoint> {
        match self.data.text(DIRECTORY, FILE) {
            Ok(Some(text)) => {
                Endpoint::parse(&text).inspect_err(|_| log!("agent: the kept endpoint is unreadable")).ok()
            }
            Ok(None) => None,
            Err(e) => {
                log!("agent: the endpoint is not read: {e}");
                None
            }
        }
    }

    fn carry_out(&self, order: &Order) -> io::Result<()> {
        match order {
            Order::Keep(endpoint) => self.data.put(DIRECTORY, FILE, endpoint.to_file_text().as_bytes()),
            Order::Forget => self.data.remove(DIRECTORY, FILE),
        }
    }
}

fn work(shared: &Shared) -> ! {
    let kept = if shared.data.wait_settled() { shared.read() } else { None };
    shared.note(kept, None);
    loop {
        let order = shared.board.wait(State::take_order);
        match shared.carry_out(&order) {
            Ok(()) => {
                let kept = match order {
                    Order::Keep(endpoint) => Some(endpoint),
                    Order::Forget => None,
                };
                log!("{}", agent::to_kept_line(kept.as_ref()));
                shared.note(kept, Some(true));
            }
            Err(e) => {
                log!("agent: the endpoint is not kept: {e}");
                let kept = shared.read();
                shared.note(kept, Some(false));
            }
        }
    }
}

/// The main loop's handle of the agent's keeper.
pub struct Agent {
    shared: Arc<Shared>,
}

impl Agent {
    /// Starts the thread, which reads the kept endpoint once the partition is settled and carries out the orders.
    pub fn start(data: Data) -> io::Result<Agent> {
        let shared = Arc::new(Shared { board: Board::new(State::default())?, data });
        let worker = Arc::clone(&shared);
        sys::spawn_background("agent", move || work(&worker))?;
        Ok(Agent { shared })
    }

    /// Readable when the kept endpoint or an order's outcome is news.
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
        let agent = Agent::start(Data::unusable()).unwrap();
        let mut epoll = Epoll::with_fd(agent.fd());
        assert!(!epoll.wait(Some(Duration::from_secs(5))).unwrap().is_empty(), "the thread tells what is kept");
        assert_eq!(agent.latest().kept, Some(None), "a partition that never settles keeps none");
        let endpoint = Endpoint::parse("https://box.ts.net\nk").unwrap();
        agent.give(Order::Keep(endpoint));
        assert!(!epoll.wait(Some(Duration::from_secs(5))).unwrap().is_empty());
        let report = agent.latest();
        assert_eq!((report.kept, report.done), (Some(None), Some(false)), "nor is one kept there");
    }
}
