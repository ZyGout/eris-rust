//! The REST API: the request handler and the endpoints.

pub mod endpoints;
pub mod request_handler;

pub use request_handler::{FileContent, RequestFiles, RequestHandler, RequestOptions, RestOptions, RestRequest};
