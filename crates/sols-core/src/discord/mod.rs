//! Discord webhook delivery and message builders, and the optional remote-control bot.

pub mod bot;
pub mod messages;
pub mod webhook;

pub use webhook::{Attachment, OutgoingMessage, WebhookSender};
