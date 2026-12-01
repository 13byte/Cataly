//! Edits the lead's start settings using source spans from the TOML parser.

use std::cmp::Reverse;
use std::ops::Range;

use serde::Deserialize;
use toml::Spanned;
use toml_parser::Source;
use toml_parser::parser::{Event, EventKind, parse_document};

use super::toml_string;

#[derive(Deserialize)]
struct Document {
    lead: ModelSettings,
}

#[derive(Deserialize)]
struct ModelSettings {
    model: Spanned<String>,
    thinking: Option<Spanned<String>>,
}

/// Updates the existing lead model and explicit thinking, leaving unedited source bytes intact.
pub(crate) fn set_lead_model(
    text: &str,
    model: &str,
    thinking: Option<&str>,
) -> Result<String, String> {
    let lead = toml::from_str::<Document>(text)
        .map_err(|e| format!("cannot read [lead] model settings ({})", e.message()))?
        .lead;
    let mut edits = Vec::with_capacity(3);
    if lead.model.get_ref() != model {
        edits.push((lead.model.span(), toml_string(model)));
    }
    match (lead.thinking, thinking) {
        (Some(field), Some(level)) if field.get_ref() != level => {
            edits.push((field.span(), toml_string(level)));
        }
        (Some(field), None) => {
            let value = field.span();
            let site = assignment(text, &value)?;
            edits.push((site.prefix.start..value.end, String::new()));
            // Remove the separator separately so any intervening comment stays in the file.
            if let Layout::Inline(Some(comma)) = site.layout {
                edits.push((comma, String::new()));
            }
        }
        (None, Some(level)) => {
            let site = assignment(text, &lead.model.span())?;
            let start = site.prefix.start;
            let prefix = text.get(site.prefix).ok_or("invalid [lead] key span")?;
            let rendered = toml_string(level);
            let insertion = match site.layout {
                Layout::Inline(_) => format!("{prefix}thinking = {rendered}, "),
                Layout::Line => {
                    let before = text.get(..start).ok_or("invalid [lead] key span")?;
                    let indent = before.rsplit('\n').next().unwrap_or_default();
                    let indent = indent.trim_start_matches('\u{feff}');
                    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
                    format!("{prefix}thinking = {rendered}{newline}{indent}")
                }
            };
            edits.push((start..start, insertion));
        }
        (Some(_), Some(_)) | (None, None) => {}
    }
    // Order by descending source position so edits never shift the remaining spans.
    edits.sort_unstable_by_key(|(range, _)| Reverse(range.start));
    let mut output = text.to_owned();
    for (range, replacement) in edits {
        output.replace_range(range, &replacement);
    }
    Ok(output)
}

struct Assignment {
    /// Text preceding the leaf key, e.g. the quoted or spaced prefix of a dotted key.
    prefix: Range<usize>,
    layout: Layout,
}

enum Layout {
    Line,
    Inline(Option<Range<usize>>),
}

/// Finds the assignment around a known value. Writing to the original spans preserves
/// interleaved dotted keys, comments and line endings that a serializer can move or rewrite.
fn assignment(text: &str, value: &Range<usize>) -> Result<Assignment, String> {
    use EventKind::{
        Comment, InlineTableOpen, KeySep, KeyValSep, Newline, Scalar, SimpleKey, ValueSep,
        Whitespace,
    };

    let tokens = Source::new(text).lex().into_vec();
    let mut events = Vec::new();
    let mut error = None;
    parse_document(
        &tokens,
        &mut |event: Event| {
            if !matches!(event.kind(), Whitespace | Comment | Newline) {
                events.push(event);
            }
        },
        &mut error,
    );
    if let Some(error) = error {
        return Err(format!(
            "cannot locate [lead] model settings ({})",
            error.description()
        ));
    }

    let missing = "cannot locate the [lead] setting assignment";
    let offset = events
        .iter()
        .position(|event| {
            let span = event.span();
            event.kind() == Scalar && span.start() == value.start && span.end() == value.end
        })
        .ok_or(missing)?;
    let (before_value, from_value) = events.split_at(offset);
    let [before @ .., key, equals] = before_value else {
        return Err(missing.into());
    };
    if key.kind() != SimpleKey || equals.kind() != KeyValSep {
        return Err(missing.into());
    }

    let leaf = key.span().start();
    let mut start = leaf;
    let mut preceding = before;
    while let [previous @ .., parent, dot] = preceding {
        if dot.kind() != KeySep || parent.kind() != SimpleKey {
            break;
        }
        start = parent.span().start();
        preceding = previous;
    }
    let layout = match preceding.last() {
        Some(event) if event.kind() == ValueSep => {
            let comma = event.span();
            Layout::Inline(Some(comma.start()..comma.end()))
        }
        Some(event) if event.kind() == InlineTableOpen => {
            let comma = from_value
                .get(1)
                .filter(|event| event.kind() == ValueSep)
                .map(|event| event.span().start()..event.span().end());
            Layout::Inline(comma)
        }
        _ => Layout::Line,
    };
    Ok(Assignment {
        prefix: start..leaf,
        layout,
    })
}

#[cfg(test)]
mod tests {
    use super::set_lead_model;
    use crate::config;

    #[test]
    fn lead_model_edits_preserve_comments_and_table_spelling() {
        for (before, after, thinking) in [
            (
                "# config\r\n[\"l\\u0065ad\"] # standing\r\n\t'model'  = 'fake/old' # selected\r\n\t\"thinking\" = '''high''' # keep\r\n\r\n[hub]\r\nlog_level='warn'\r\n",
                "# config\r\n[\"l\\u0065ad\"] # standing\r\n\t'model'  = \"ollama/qwen:high\" # selected\r\n\t # keep\r\n\r\n[hub]\r\nlog_level='warn'\r\n",
                None,
            ),
            (
                "'lead'   = {\n    'thinking' = 'high', # keep\n    \"model\"='fake/old',\n    autostart=false,\n} # standing\n",
                "'lead'   = {\n     # keep\n    \"model\"=\"ollama/qwen:high\",\n    autostart=false,\n} # standing\n",
                None,
            ),
            (
                "lead = { model='fake/old', 'thinking' = 'low' } # standing",
                "lead = { model=\"ollama/qwen:high\", 'thinking' = \"high\" } # standing",
                Some("high"),
            ),
            (
                "'lead' = {'model'='fake/old', autostart = false} # standing",
                "'lead' = {thinking = \"high\", 'model'=\"ollama/qwen:high\", autostart = false} # standing",
                Some("high"),
            ),
            (
                "'lead'.model = 'fake/old'\nsetup.backup = false # interleaved\n\"lead\" . 'thinking'  = 'high' # keep\nlead.autostart=false\n",
                "'lead'.model = \"ollama/qwen:high\"\nsetup.backup = false # interleaved\n # keep\nlead.autostart=false\n",
                None,
            ),
            (
                "\u{feff}\t'lead' . 'model' = 'fake/old' # selected\r\nsetup.backup=false\r\nlead.autostart=false",
                "\u{feff}\t'lead' . thinking = \"high\"\r\n\t'lead' . 'model' = \"ollama/qwen:high\" # selected\r\nsetup.backup=false\r\nlead.autostart=false",
                Some("high"),
            ),
        ] {
            let out = set_lead_model(before, "ollama/qwen:high", thinking).unwrap();
            assert_eq!(out, after);
            let lead = config::parse(&out).unwrap().lead.unwrap();
            assert_eq!(lead.model, "ollama/qwen:high");
            assert_eq!(lead.thinking.as_deref(), thinking);
        }
    }
}
