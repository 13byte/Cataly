//! Find the bot's existing panel before creating another after a lost acknowledgement.

use serde_json::Value;

use super::{Messages, channel_id, render};
use crate::lanes::board::Found;
use crate::relay::discord::Snowflake;

impl Messages<'_> {
    pub(super) async fn find_panel(
        &self,
        channel: &str,
        before: Option<&str>,
    ) -> Result<Found, String> {
        let channel = channel_id(channel)?;
        let before = before.map(channel_id).transpose()?;
        let bot = self.rest.me().await.map_err(|error| error.to_string())?;
        let bot = bot
            .get("id")
            .and_then(Value::as_str)
            .and_then(Snowflake::parse)
            .ok_or("Discord did not identify the bot")?;
        let page = self
            .rest
            .messages(channel, before, 100)
            .await
            .map_err(|error| error.to_string())?;
        let mut oldest = before;
        for message in &page {
            let id = message
                .get("id")
                .and_then(Value::as_str)
                .and_then(Snowflake::parse)
                .filter(|id| oldest.is_none_or(|oldest| *id < oldest))
                .ok_or("invalid panel history order")?;
            oldest = Some(id);
            let author = message
                .pointer("/author/id")
                .and_then(Value::as_str)
                .and_then(Snowflake::parse)
                .ok_or("panel history did not identify an author")?;
            if author != bot {
                continue;
            }
            let mut components = vec![message];
            while let Some(component) = components.pop() {
                if component.get("custom_id").and_then(Value::as_str) == Some(render::REFRESH) {
                    return Ok(Found::Message(id.to_string()));
                }
                if let Some(children) = component.get("components").and_then(Value::as_array) {
                    components.extend(children);
                }
            }
        }
        if page.is_empty() {
            self.rest.history_readable(channel).await?;
        }
        if page.len() < 100 {
            Ok(Found::Absent)
        } else {
            oldest
                .map(|id| Found::More(id.to_string()))
                .ok_or_else(|| "panel history has no cursor".into())
        }
    }
}
