//! Edits the lead's start settings using source spans from the TOML parser.

use std::cmp::Reverse;
use std::ops::Range;

use toml::de::DeTable;
use toml_parser::Source;
use toml_parser::lexer::TokenKind;

use super::toml_string;

/// Updates the existing lead model and explicit thinking, leaving unedited source bytes intact.
pub(crate) fn set_lead_model(
    text: &str,
    model: &str,
    thinking: Option<&str>,
) -> Result<String, String> {
    let document = DeTable::parse(text)
        .map_err(|e| format!("cannot read [lead] model settings ({})", e.message()))?;
    let lead = document
        .get_ref()
        .get("lead")
        .ok_or("cannot read [lead] model settings (missing field `lead`)")?;
    let settings = lead
        .get_ref()
        .as_table()
        .ok_or("cannot read [lead] model settings ([lead] must be a table)")?;
    let (model_key, model_value) = settings
        .get_key_value("model")
        .ok_or("cannot read [lead] model settings (missing field `model`)")?;
    let old_model = model_value
        .get_ref()
        .as_str()
        .ok_or("cannot read [lead] model settings (model must be a string)")?;
    let mut edits = Vec::with_capacity(3);
    if old_model != model {
        edits.push((model_value.span(), toml_string(model)));
    }
    match (settings.get_key_value("thinking"), thinking) {
        (Some((key, field)), thinking) => {
            let old_level = field
                .get_ref()
                .as_str()
                .ok_or("cannot read [lead] model settings (thinking must be a string)")?;
            match thinking {
                Some(level) if old_level != level => {
                    edits.push((field.span(), toml_string(level)));
                }
                Some(_) => {}
                None => {
                    let value = field.span();
                    let site = assignment(text, lead.span(), key.span().start, value.end)?;
                    edits.push((site.prefix.start..value.end, String::new()));
                    // Remove the separator separately to preserve intervening comments.
                    if let Layout::Inline(Some(comma)) = site.layout {
                        edits.push((comma, String::new()));
                    }
                }
            }
        }
        (None, Some(level)) => {
            let site = assignment(
                text,
                lead.span(),
                model_key.span().start,
                model_value.span().end,
            )?;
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
        (None, None) => {}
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

/// Finds the source around a setting whose key and value spans are already known.
fn assignment(
    text: &str,
    table: Range<usize>,
    key_start: usize,
    value_end: usize,
) -> Result<Assignment, String> {
    use TokenKind::{Comma, Comment, Newline, Whitespace};

    let invalid_span = "invalid [lead] key span";
    // An inline table span covers its entries. Standard and dotted table spans
    // cover the header or the parent key, respectively.
    if !table.contains(&key_start) {
        let before = text.get(..key_start).ok_or(invalid_span)?;
        let line = before.rsplit('\n').next().unwrap_or_default();
        let prefix = line.trim_start_matches(['\u{feff}', ' ', '\t']);
        return Ok(Assignment {
            prefix: key_start - prefix.len()..key_start,
            layout: Layout::Line,
        });
    }

    let table_start = table.start;
    let inline = text.get(table).ok_or(invalid_span)?;
    let key_offset = key_start - table_start;
    let value_end = value_end - table_start;
    let mut tokens = Source::new(inline)
        .lex()
        .filter(|token| !matches!(token.kind(), Whitespace | Comment | Newline));
    let preceding = tokens
        .by_ref()
        .take_while(|token| token.span().start() < key_offset)
        .last();
    let comma = match preceding {
        Some(token) if token.kind() == Comma => Some(token),
        _ => tokens
            .find(|token| token.span().start() >= value_end)
            .filter(|token| token.kind() == Comma),
    };
    Ok(Assignment {
        prefix: key_start..key_start,
        layout: Layout::Inline(comma.map(|token| {
            let span = token.span() + table_start;
            span.start()..span.end()
        })),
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
                "lead = {\n    \"think\\u0069ng\" = '''low''' # keep comma ,\n    ,\n    model='fake/old',\n}\n",
                "lead = {\n     # keep comma ,\n    \n    model=\"ollama/qwen:high\",\n}\n",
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

    #[test]
    fn unchanged_lead_settings_keep_their_original_string_spelling() {
        let text = "\u{feff}[lead]\r\n\"m\\u006fdel\" = \"\"\"\r\nollama/qwen@stable:high\"\"\" # selected\r\n 'thinking' = '''high'''\r\n";
        let saved = set_lead_model(text, "ollama/qwen@stable:high", Some("high")).unwrap();
        assert_eq!(saved, text);
    }
}
