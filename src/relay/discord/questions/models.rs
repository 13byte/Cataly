//! Owner controls on the ops panel. Each menu names both a process and its conversation.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::{intake::Intake, types::Press};
use crate::config::{Config, Destination, Language};
use crate::host::{Runtime, Snapshot, inbox::LEAD};
use crate::jobs::ops::render::{self, models as ui};
use crate::{log, sys::secrets};

pub(super) use ui::OPEN;

enum Action<'a> {
    Open,
    Page(usize),
    Session(&'a str, SessionAction<'a>),
}

enum SessionAction<'a> {
    Choose,
    Type,
    Apply(&'a str),
}

impl<'a> Action<'a> {
    fn parse(press: &'a Press) -> Option<Self> {
        let id = press.custom_id.as_str();
        let selected = || match press.values.as_slice() {
            [value] => Some(value.as_str()),
            _ => None,
        };
        if id == OPEN {
            Some(Self::Open)
        } else if id == ui::TARGET {
            Some(Self::Session(selected()?, SessionAction::Choose))
        } else if let Some(page) = id.strip_prefix(ui::PAGE) {
            Some(Self::Page(page.parse().ok()?))
        } else if let Some(handle) = id.strip_prefix(ui::TYPE) {
            Some(Self::Session(handle, SessionAction::Type))
        } else if let Some(handle) = id.strip_prefix(ui::PICK) {
            Some(Self::Session(handle, SessionAction::Apply(selected()?)))
        } else {
            let handle = id.strip_prefix(ui::SUBMIT)?;
            let (_, value) = press.inputs.iter().find(|(name, _)| name == ui::INPUT)?;
            Some(Self::Session(handle, SessionAction::Apply(value.trim())))
        }
    }
}

fn target(key: String, snapshot: &Snapshot) -> Option<ui::Target> {
    let session_id = snapshot.session_id.as_ref()?;
    let model = match (&snapshot.model, &snapshot.thinking) {
        (Some(model), Some(level)) => format!("{model}:{level}"),
        (Some(model), None) => model.clone(),
        (None, _) => String::new(),
    };
    Some(ui::Target {
        key,
        handle: snapshot.handle.clone(),
        session_id: session_id.clone(),
        model,
    })
}

fn ops_destination(config: &Config) -> Option<Destination> {
    config
        .ops
        .destination
        .as_deref()
        .and_then(|name| config.destination(name))
}

fn line(content: &str) -> Value {
    // At most two UTF-16 units per scalar, including the ellipsis added by cut.
    let text = render::cut(content, crate::relay::text::DISCORD_LIMIT / 2);
    json!({"content": text, "components": [], "allowed_mentions": {"parse": []}})
}

impl<T: Runtime> Intake<T> {
    fn model_targets(&self) -> Vec<ui::Target> {
        let mut lanes = self.lanes.live_model_sessions();
        lanes.sort_by(|left, right| left.0.cmp(&right.0));
        self.lead
            .snapshot()
            .filter(|s| s.stop.is_none())
            .and_then(|s| target(LEAD.into(), &s))
            .into_iter()
            .chain(lanes.into_iter().filter_map(|(key, s)| target(key, &s)))
            .collect()
    }

    /// Called after the application and owner check, including for a modal submission.
    pub(super) async fn model_press(&self, press: &Press, lang: Language) {
        let config = Arc::clone(&self.jobs.ctx().config.borrow());
        let destination = ops_destination(&config);
        let authorized = || {
            let active = self.jobs.ctx().config.borrow();
            active
                .discord
                .owner
                .is_some_and(|owner| press.by_owner(self.application, owner))
                && active.discord.guild == config.discord.guild
                && active
                    .discord
                    .guild
                    .is_none_or(|id| press.guild == Some(id))
                && active.ops.destination == config.ops.destination
                && ops_destination(&active) == destination
        };
        let allowed = match &destination {
            Some(Destination::Discord { channel }) if authorized() => {
                matches!(tokio::time::timeout(Duration::from_secs(1), self.rest.resolve(channel)).await,
                    Ok(Ok(id)) if id == press.channel)
            }
            _ => false,
        };
        if !allowed {
            let text = match lang {
                Language::Korean => "현재 설정된 상황판 채널에서 모델 버튼을 다시 열어 주세요.",
                Language::English => "Open Models in the currently configured ops channel.",
            };
            return self.refuse(press, text).await;
        }
        let targets = self.model_targets();
        let Some(action) = Action::parse(press) else {
            let text = match lang {
                Language::Korean => "모델 또는 세션을 다시 선택해 주세요.",
                Language::English => "Choose the session or model again.",
            };
            return self.refuse(press, text).await;
        };
        let (handle, requested) = match action {
            Action::Open => {
                let mut data = ui::targets(&targets, 0, lang);
                data.insert("flags".into(), json!(64));
                self.reply(press, json!({"type": 4, "data": data})).await;
                return;
            }
            Action::Page(page) => {
                self.reply(
                    press,
                    json!({"type": 7, "data": ui::targets(&targets, page, lang)}),
                )
                .await;
                return;
            }
            Action::Session(handle, requested) => (handle, requested),
        };
        let Some(chosen) = targets.iter().find(|t| t.binding() == handle) else {
            let text = match lang {
                Language::Korean => {
                    "선택한 세션이 종료되었거나 다시 시작됐어요. 모델 버튼에서 다시 선택해 주세요."
                }
                Language::English => {
                    "This session has stopped or restarted. Choose it again from Models."
                }
            };
            return self.refuse(press, text).await;
        };
        let data = match requested {
            SessionAction::Choose => {
                if !self.reply(press, json!({"type": 6})).await {
                    return;
                }
                let suggestions = self.model_suggestions(&config, &targets).await;
                ui::choices(chosen, &suggestions, lang)
            }
            SessionAction::Type => {
                self.reply(press, ui::modal(chosen, lang)).await;
                return;
            }
            SessionAction::Apply(selector) => {
                if !self.acknowledge_model_change(press, lang).await {
                    return;
                }
                self.apply_panel_model(chosen, selector, lang, authorized)
                    .await
            }
        };
        self.edit_model_result(press, data).await;
    }

    /// Each submitted change has its own private result, even when two menus overlap.
    async fn acknowledge_model_change(&self, press: &Press, lang: Language) -> bool {
        let working = match lang {
            Language::Korean => "세션의 모델을 변경하고 확인하는 중입니다.",
            Language::English => "Changing the session model and checking the result…",
        };
        let Err(error) = self
            .rest
            .callback(&press.id, &press.token, render::private(working))
            .await
        else {
            return true;
        };
        log::info(
            "model submission acknowledgement failed",
            &[("error", &error)],
        );
        if error.uncertain {
            let text = match lang {
                Language::Korean => {
                    "Discord의 접수 확인이 오지 않아 모델 변경을 실행하지 않았어요. 다시 선택해 주세요."
                }
                Language::English => {
                    "Discord did not confirm the submission. The model switch was not attempted. Select it again."
                }
            };
            self.edit_model_result(press, line(text)).await;
        }
        false
    }

    async fn edit_model_result(&self, press: &Press, data: Value) {
        if let Err(why) = self
            .rest
            .edit_original(self.application, &press.token, data)
            .await
        {
            log::warn(
                "could not update the private model picker",
                &[("error", &why)],
            );
        }
    }

    async fn model_suggestions(&self, config: &Config, targets: &[ui::Target]) -> Vec<String> {
        let mut models = Vec::new();
        if let Some(lead) = &config.lead {
            if let Some(level) = &lead.thinking {
                models.push(format!("{}:{level}", lead.model));
            }
            models.push(lead.model.clone());
        }
        models.extend(config.lanes.model.iter().cloned());
        if let Some(chain) = config.fallback.chains.get("default") {
            models.extend(chain.iter().cloned());
        }
        if let Some(omp) = self.jobs.ctx().omp.path() {
            models.extend(crate::omp::usage::model_suggestions(&omp).await);
        }
        models.extend(targets.iter().map(|t| t.model.clone()));
        models
    }

    async fn apply_panel_model(
        &self,
        target: &ui::Target,
        selector: &str,
        lang: Language,
        authorized: impl Fn() -> bool + Send + Sync,
    ) -> Value {
        let changed = if selector.len() > 256
            || crate::lanes::record::model_error(selector).is_some()
        {
            Err(match lang {
                Language::Korean => "정확한 provider/id를 입력해 주세요 (최대 256바이트).".into(),
                Language::English => "Enter an exact provider/id, up to 256 bytes.".into(),
            })
        } else if target.key == LEAD {
            self.jobs
                .change_panel_lead(
                    &self.lead,
                    &target.handle,
                    &target.session_id,
                    selector,
                    authorized,
                )
                .await
        } else {
            self.lanes
                .change_panel_model(
                    &target.key,
                    &target.handle,
                    &target.session_id,
                    selector,
                    authorized,
                )
                .await
        };
        let text = match changed {
            Ok(model) => {
                self.jobs.wake_ops_panel();
                match lang {
                    Language::Korean => format!(
                        "{} 세션의 모델을 {model}로 변경했어요. 다음 시작에도 적용돼요.",
                        target.key
                    ),
                    Language::English => format!(
                        "{} now uses {model}. It is saved for the next start.",
                        target.key
                    ),
                }
            }
            Err(why) => format!("{} · {}", target.key, secrets::mask(&why)),
        };
        line(&text)
    }
}
