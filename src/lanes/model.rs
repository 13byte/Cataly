//! Live lane model controls and their saved pins.

use std::sync::Arc;

use super::{Lanes, record};
use crate::host::{Control, Runtime, Snapshot};

impl<R: Runtime> Lanes<R> {
    /// The live processes the ops panel can select, with each lane's key and process handle.
    pub(crate) fn live_model_sessions(&self) -> Vec<(String, Arc<Snapshot>)> {
        self.live_map()
            .iter()
            .filter(|(_, session)| session.alive())
            .map(|(key, session)| (key.clone(), session.snapshot()))
            .collect()
    }

    pub(super) async fn set_model(
        &self,
        key: &str,
        revision: Option<&str>,
        selector: &str,
    ) -> Result<String, String> {
        let (model, _) = self.change_model(key, revision, None, selector).await?;
        Ok(model)
    }

    /// Changes the live process the owner selected and saves its verified pin for restarts.
    pub(crate) async fn change_panel_model(
        &self,
        key: &str,
        handle: &str,
        selector: &str,
    ) -> Result<String, String> {
        let (model, thinking) = self.change_model(key, None, Some(handle), selector).await?;
        Ok(match thinking {
            Some(level) => format!("{model}:{level}"),
            None => model,
        })
    }

    /// Keeps the lane turn from the binding check through the verified live change and pin write.
    async fn change_model(
        &self,
        key: &str,
        revision: Option<&str>,
        handle: Option<&str>,
        selector: &str,
    ) -> Result<(String, Option<String>), String> {
        if let Some(error) = record::model_error(selector) {
            return Err(error);
        }
        let _turn = self.turn(key).await?;
        let (mut rec, rev, session) = self.control_session(key, revision).await?;
        if handle.is_some_and(|handle| session.snapshot().handle != handle) {
            return Err("the lane session changed".into());
        }
        let resolved = session.set_model(selector).await?;
        rec.model = resolved.model();
        rec.thinking = resolved.requested;
        self.save(&rec, Some(rev), None).await.map_err(|error| {
            format!(
                "Live lane model changed to {}. Saving the lane model pin failed ({error}).",
                rec.model
            )
        })?;
        Ok((rec.model, rec.thinking))
    }
}
