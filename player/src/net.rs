//! One small HTTP client for the whole program.
use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body, ResponseExt, http::Response};

use crate::language::tr;

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The server answered with an error code.
    Status(u16),
    Offline,
    TooLarge,
    Damaged,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Status(code) => f.write_str(&trf!("Serwer odpowiedział błędem {code}. Spróbuj ponownie.", "The server answered with error {code}. Try again.")),
            Error::Offline => f.write_str(tr("Brak połączenia z serwerem. Sprawdź internet.", "No connection to the server. Check your internet.")),
            Error::TooLarge | Error::Damaged => f.write_str(tr("Serwer zwrócił nieczytelną odpowiedź. Spróbuj ponownie.", "The server sent an unreadable answer. Try again.")),
        }
    }
}

impl From<Error> for String {
    fn from(e: Error) -> String {
        e.to_string()
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(code) => Error::Status(code),
            _ => Error::Offline,
        }
    }
}

pub const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

fn agent() -> &'static Agent {
    static CLIENT: OnceLock<Agent> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Agent::config_builder()
            .user_agent(AGENT)
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            .timeout_recv_body(Some(Duration::from_secs(25)))
            .input_buffer_size(16 * 1024)
            .output_buffer_size(8 * 1024)
            .max_idle_connections(4)
            .max_idle_connections_per_host(2)
            .max_idle_age(Duration::from_secs(40))
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
            .build()
            .new_agent()
    })
}

fn body(mut reply: Response<Body>, limit: u64) -> Result<Vec<u8>, Error> {
    let size = reply.body().content_length().unwrap_or(0);
    if size > limit {
        return Err(Error::TooLarge);
    }
    let mut data = Vec::with_capacity(size as usize);
    reply.body_mut().as_reader().take(limit + 1).read_to_end(&mut data).map_err(|_| Error::Offline)?;
    if data.len() as u64 > limit { Err(Error::TooLarge) } else { Ok(data) }
}

pub fn bytes(url: &str, limit: u64) -> Result<Vec<u8>, Error> {
    body(agent().get(url).call()?, limit)
}

pub fn text(url: &str, limit: u64) -> Result<String, Error> {
    Ok(String::from_utf8_lossy(&bytes(url, limit)?).into_owned())
}

/// A page as a visitor who refused optional cookies sees it.
pub fn page(url: &str, limit: u64) -> Result<String, Error> {
    let reply = agent().get(url).header("accept-language", "en").header("cookie", "SOCS=CAI").call()?;
    Ok(String::from_utf8_lossy(&body(reply, limit)?).into_owned())
}

pub fn json(url: &str) -> Result<Value, Error> {
    serde_json::from_slice(&bytes(url, 12_000_000)?).map_err(|_| Error::Damaged)
}

pub fn post(url: &str, data: &Value) -> Result<Value, Error> {
    let data = serde_json::to_vec(data).map_err(|_| Error::Damaged)?;
    let reply = agent().post(url).header("content-type", "application/json").send(&data[..])?;
    serde_json::from_slice(&body(reply, 12_000_000)?).map_err(|_| Error::Damaged)
}

/// The address a short link leads to.
pub fn follow(url: &str) -> Result<String, Error> {
    Ok(agent().get(url).call()?.get_uri().to_string())
}
