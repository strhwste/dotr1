//! Requests to OpenAI's services and their answers.

pub mod account;
pub mod agent;
pub mod aloud;
pub mod chat;
pub mod fault;
pub mod gateway;
pub mod home;
pub mod image;
pub mod key;
pub mod ledger;
pub mod live;
pub mod models;
pub(crate) mod money;
pub(crate) mod output;
pub mod refusal;
pub mod request;
mod sse;
pub mod summary;
pub(crate) mod tokens;
pub mod transcript;
pub(crate) mod voice;
