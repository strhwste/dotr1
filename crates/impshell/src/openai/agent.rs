//! A turn of the robot's conversation sent to the owner's agent instead of OpenAI: one request, its answer streamed.

use crate::net::web;
use crate::wifi::radio::NetworkDown;
use r1_funcore::codec::http::{POST, READ_BYTES};
use r1_funcore::openai::agent::{self, Chunk};
use r1_funcore::openai::fault::Fault;
use r1_funcore::openai::home::Endpoint;
use r1_funcore::openai::models::TIMEOUT;
use r1_funcore::openai::request::Body;
use std::io::{self, Read};

/// Sends `message` to the agent and hands `on_text` the reply's text as it streams in; returns the whole reply.
pub fn ask(
    endpoint: &Endpoint,
    message: &str,
    down: &NetworkDown,
    mut on_text: impl FnMut(&str),
) -> Result<String, Fault> {
    let target = agent::target(endpoint).ok_or_else(|| Fault::Refused("the agent's address is no URL".into()))?;
    let bearer = endpoint.bearer();
    let mut stream = web::reach_pinned(&target, endpoint.pin(), down)?;
    stream.set_timeout(TIMEOUT);
    web::send(&mut stream, POST, &target, &agent::headers(&bearer), agent::to_body(message).as_bytes())?;
    let mut answer = web::answer(&mut stream, POST)?;
    let status = answer.head.status;
    let (mut body, mut piece, mut text) = (Body::new(status), vec![0u8; READ_BYTES], String::new());
    loop {
        let count = answer.read(&mut piece)?;
        if count == 0 {
            break;
        }
        for data in body.take(&piece[..count]).map_err(io::Error::other)? {
            match agent::parse_chunk(&data) {
                Chunk::Text(delta) => {
                    on_text(&delta);
                    text.push_str(&delta);
                }
                Chunk::Done => return Ok(text),
                Chunk::Other => {}
            }
        }
    }
    agent::check_status(status)?;
    Ok(text)
}
