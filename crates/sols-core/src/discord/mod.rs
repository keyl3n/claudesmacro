//! Discord webhook delivery and message builders.

pub mod messages;
pub mod webhook;

pub use webhook::{Attachment, OutgoingMessage, WebhookSender};
