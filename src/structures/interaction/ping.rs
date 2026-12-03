//! `PingInteraction`: Discord checking an interactions endpoint.

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::structures::interaction::{InteractionBase, interaction_kind};

/// A ping (Eris's `PingInteraction`), answered with [`PingInteraction::pong`]. Dereferences to
/// [`InteractionBase`].
#[derive(Debug, Clone)]
pub struct PingInteraction {
    /// The common fields.
    pub base: InteractionBase,
}

interaction_kind!(PingInteraction);

impl PingInteraction {
    /// A ping from its payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        Self {
            base: InteractionBase::new(data, client),
        }
    }

    /// Answers the ping (Eris's `acknowledge`, see [`PingInteraction::pong`]).
    pub async fn acknowledge(&self) -> Result<()> {
        self.pong().await
    }

    /// Answers with a pong (Eris's `pong`).
    pub async fn pong(&self) -> Result<()> {
        self.base.ponged().await
    }
}
