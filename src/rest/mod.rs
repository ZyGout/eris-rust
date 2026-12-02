//! The REST API: the request handler and the endpoints.

pub mod endpoints;
pub mod request_handler;

#[cfg(test)]
mod endpoint_tests;

pub use request_handler::{
    FileContent, HttpAgent, RequestFiles, RequestHandler, RequestOptions, RestOptions, RestRequest,
};
