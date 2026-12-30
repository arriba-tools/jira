//! Communication with Jira: the authenticated REST client and the helpers that shape its
//! requests and read its responses.

pub mod activity;
pub mod agile;
pub mod attachments;
mod client;
pub mod comments;
pub mod issues;
pub mod notifications;
pub mod projects;
pub mod users;

pub use client::{ApiError, Client, init_tls, status};
