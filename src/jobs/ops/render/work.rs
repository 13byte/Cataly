//! Work-session rows and their owner-only stop controls.

use serde_json::{Value, json};

use super::{Language, button, cut, plain, t, text_display};
use crate::lanes::ThreadStatus;

pub(crate) const STOP: &str = "ops:stop:";
pub(crate) const LIST: &str = "ops:work:";
const SHOWN: usize = 2;
const PAGE: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) key: String,
    pub(crate) run: String,
    pub(crate) title: String,
    pub(crate) status: ThreadStatus,
}

pub(crate) fn stop(key: &str, run: &str, lang: Language) -> Value {
    button(
        t(lang, "중지", "Stop"),
        "⏹",
        &format!("{STOP}{run}:{key}"),
        4,
    )
}

/// The same title and state shown in the owner panel and `status lanes`.
pub(crate) fn summary(title: &str, status: ThreadStatus, lang: Language) -> String {
    let title = cut(&crate::sys::secrets::mask(title), 100);
    let title = title.replace(char::is_control, " ");
    format!("{title} · {}", status.word(lang))
}

fn row(line: &Line, lang: Language) -> (String, Value) {
    (
        plain(&summary(&line.title, line.status, lang)),
        stop(&line.key, &line.run, lang),
    )
}

pub(crate) fn rows(lines: &[Line], error: Option<&str>, lang: Language) -> Vec<(String, Value)> {
    if error.is_some() {
        return vec![(
            t(
                lang,
                "작업 세션을 읽지 못했습니다.",
                "Could not read work sessions.",
            )
            .into(),
            button(t(lang, "다시 읽기", "Reload"), "🔄", &format!("{LIST}0"), 2),
        )];
    }
    let mut rows: Vec<_> = lines
        .iter()
        .take(SHOWN)
        .map(|line| row(line, lang))
        .collect();
    if lines.len() > SHOWN {
        rows.push((
            match lang {
                Language::Korean => format!("작업 세션 {}개 더", lines.len() - SHOWN),
                Language::English => format!("{} more work sessions", lines.len() - SHOWN),
            },
            button(
                t(lang, "전체 목록", "All sessions"),
                "📋",
                &format!("{LIST}0"),
                2,
            ),
        ));
    }
    rows
}

pub(crate) fn page(lines: &[Line], offset: usize, lang: Language) -> Value {
    let start = offset.min(lines.len().saturating_sub(1)) / PAGE * PAGE;
    let mut parts: Vec<Value> = lines
        .iter()
        .skip(start)
        .take(PAGE)
        .map(|line| {
            let (text, control) = row(line, lang);
            json!({"type": 9, "components": [text_display(&text)], "accessory": control})
        })
        .collect();
    if parts.is_empty() {
        parts.push(text_display(t(
            lang,
            "열린 작업 세션이 없습니다.",
            "No open work sessions.",
        )));
    }
    let mut navigation = Vec::new();
    if start > 0 {
        navigation.push(button(
            t(lang, "이전", "Previous"),
            "⬅️",
            &format!("{LIST}{}", start - PAGE),
            2,
        ));
    }
    if lines.len().saturating_sub(start) > PAGE {
        navigation.push(button(
            t(lang, "다음", "Next"),
            "➡️",
            &format!("{LIST}{}", start + PAGE),
            2,
        ));
    }
    if !navigation.is_empty() {
        parts.push(json!({"type": 1, "components": navigation}));
    }
    json!({"flags": super::COMPONENTS_V2 | 64, "components": [{"type": 17, "components": parts}]})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize) -> Vec<Line> {
        (0..n)
            .map(|i| Line {
                key: format!("k{i}"),
                run: format!("r{i}"),
                title: format!("session {i}"),
                status: ThreadStatus::Working,
            })
            .collect()
    }

    /// Every `emoji.name` in `v`, recursively.
    fn emojis(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(map) => {
                if let Some(name) = map
                    .get("emoji")
                    .and_then(|e| e.get("name"))
                    .and_then(Value::as_str)
                {
                    out.push(name.to_string());
                }
                map.values().for_each(|x| emojis(x, out));
            }
            Value::Array(items) => items.iter().for_each(|x| emojis(x, out)),
            _ => {}
        }
    }

    /// Discord refuses a button whose `emoji.name` is not an emoji (`COMPONENT_INVALID_EMOJI`,
    /// which fails the whole message with 50035): plain symbols such as `≡`, `↻`, `←` and `→` are
    /// text. An emoji here is a pictograph from U+1F000 up, or a character with the emoji
    /// presentation selector U+FE0F, or one of the few older emoji Discord takes bare.
    fn is_emoji(name: &str) -> bool {
        name.chars().any(|c| c as u32 >= 0x1F000 || c == '\u{FE0F}') || ["⏹"].contains(&name)
    }

    #[test]
    fn every_work_button_uses_an_emoji_discord_accepts() {
        let mut found = Vec::new();
        for lang in [Language::Korean, Language::English] {
            for (_, control) in rows(&lines(3), None, lang) {
                emojis(&control, &mut found);
            }
            for (_, control) in rows(&[], Some("boom"), lang) {
                emojis(&control, &mut found);
            }
            emojis(&page(&lines(12), 5, lang), &mut found);
        }
        assert!(found.len() >= 8, "buttons checked: {found:?}");
        let bad: Vec<_> = found.iter().filter(|n| !is_emoji(n)).collect();
        assert!(bad.is_empty(), "not emoji: {bad:?}");
    }
}
