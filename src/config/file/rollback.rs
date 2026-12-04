//! Prepare old config spellings without serializing the user's TOML.

use std::borrow::Cow;
use std::ops::Range;

use toml_parser::decoder::Encoding;
use toml_parser::parser::{Event, EventKind, RecursionGuard, parse_document};
use toml_parser::{ParseError, Raw, Source};

use super::super::{CATALY_SECTION, WORK_CAPACITY, WORK_SECTION, WORK_THREADS, parse};

/// Change only the names introduced in this release. Invalid or conflicting input is never
/// normalized into a different effective config.
pub(crate) fn legacy_rollback_text(text: &str) -> Result<Option<String>, String> {
    parse(text).map_err(|_| "the current configuration is not valid")?;
    let source = Source::new(text);
    let mut names = Names {
        source,
        path: Vec::new(),
        tables: vec![0],
        arrays: 0,
        edits: Vec::new(),
    };
    let mut decode_error = None;
    let mut parse_error = None;
    let mut receive = |event| names.visit(event, &mut decode_error);
    let tokens: Vec<_> = source.lex().collect();
    parse_document(
        &tokens,
        &mut RecursionGuard::new(&mut receive, 128),
        &mut parse_error,
    );
    if parse_error.is_some() || decode_error.is_some() {
        return Err("cannot locate the older config spellings in the source".into());
    }
    if names.edits.is_empty() {
        return Ok(None);
    }
    let mut edited = text.to_owned();
    for (span, replacement) in names.edits.into_iter().rev() {
        edited.replace_range(span, replacement);
    }
    Ok(Some(edited))
}

/// The parser emits every physical key, including repeated prefixes in dotted assignments that
/// appear only once in the logical table. Track just the logical path of each token we can edit.
struct Names<'a> {
    source: Source<'a>,
    path: Vec<Cow<'a, str>>,
    tables: Vec<usize>,
    arrays: usize,
    edits: Vec<(Range<usize>, &'static str)>,
}

impl Names<'_> {
    fn visit(&mut self, event: Event, error: &mut Option<ParseError>) {
        use EventKind::{
            ArrayClose, ArrayOpen, ArrayTableClose, ArrayTableOpen, Comment, Error,
            InlineTableClose, InlineTableOpen, KeySep, KeyValSep, Newline, Scalar, SimpleKey,
            StdTableClose, StdTableOpen, ValueSep, Whitespace,
        };

        match event.kind() {
            ArrayOpen => self.arrays += 1,
            ArrayClose => {
                self.arrays -= 1;
                if self.arrays == 0 {
                    self.end_value();
                }
            }
            _ if self.arrays != 0 => {}
            StdTableOpen | ArrayTableOpen => self.path.clear(),
            StdTableClose | ArrayTableClose => {
                self.tables.clear();
                self.tables.push(self.path.len());
            }
            InlineTableOpen => self.tables.push(self.path.len()),
            InlineTableClose => {
                self.tables.pop();
                self.end_value();
            }
            SimpleKey => {
                let Some(raw) = self.source.get(event) else {
                    return;
                };
                let mut key = Cow::Borrowed("");
                raw.decode_key(&mut key, error);
                self.path.push(key);
                let replacement = match self.path.as_slice() {
                    [section] if section == CATALY_SECTION.canonical => Some(CATALY_SECTION.legacy),
                    [section] if section == WORK_SECTION.canonical => Some(WORK_SECTION.legacy),
                    [section, key] if cataly(section) && key == WORK_THREADS.canonical => {
                        Some(WORK_THREADS.legacy)
                    }
                    [section, _, key] if section == "workers" && key == WORK_CAPACITY.canonical => {
                        Some(WORK_CAPACITY.legacy)
                    }
                    _ => None,
                };
                if let Some(replacement) = replacement {
                    self.replace(event, raw, replacement);
                }
            }
            Scalar => {
                if let [section, key] = self.path.as_slice()
                    && cataly(section)
                    && (key == WORK_THREADS.canonical || key == WORK_THREADS.legacy)
                    && let Some(raw) = self.source.get(event)
                {
                    let mut value = Cow::Borrowed("");
                    let _kind = raw.decode_scalar(&mut value, error);
                    match value.as_ref() {
                        "cataly" => self.replace(event, raw, CATALY_SECTION.legacy),
                        "work" => self.replace(event, raw, "lane"),
                        _ => {}
                    }
                }
                self.end_value();
            }
            KeySep | KeyValSep | ValueSep | Whitespace | Comment | Newline | Error => {}
        }
    }

    fn end_value(&mut self) {
        self.path.truncate(self.tables.last().copied().unwrap_or(0));
    }

    fn replace(&mut self, event: Event, raw: Raw<'_>, replacement: &'static str) {
        let quote = match event.encoding() {
            None => 0,
            Some(Encoding::LiteralString | Encoding::BasicString) => 1,
            Some(Encoding::MlLiteralString | Encoding::MlBasicString) => 3,
        };
        let mut start = event.span().start() + quote;
        if quote == 3
            && let Some(body) = raw.as_str().get(quote..)
        {
            // Keep the optional opening newline, which TOML strips from the string value.
            if body.starts_with("\r\n") {
                start += 2;
            } else if body.starts_with('\n') {
                start += 1;
            }
        }
        self.edits
            .push((start..event.span().end() - quote, replacement));
    }
}

fn cataly(section: &str) -> bool {
    section == CATALY_SECTION.canonical || section == CATALY_SECTION.legacy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_rollback_spelling_preserves_source_and_effective_settings() {
        let cases = [
            (
                "# cataly.work_threads\r\n[ \"c\\u0061taly\" ] # main\r\nmodel = 'fake/chat'\r\n\"work_threads\" = '''\r\nwork''' # route\r\n[ 'work' ]\r\nmodel = 'fake/work'\r\n[workers.'box'] # capacity\r\ndestination = 'dev@box'\r\n'work' = 0x3\r\n",
                "# cataly.work_threads\r\n[ \"lead\" ] # main\r\nmodel = 'fake/chat'\r\n\"lane_threads\" = '''\r\nlane''' # route\r\n[ 'lanes' ]\r\nmodel = 'fake/work'\r\n[workers.'box'] # capacity\r\ndestination = 'dev@box'\r\n'lanes' = 0x3\r\n",
            ),
            (
                "'cataly' . work_threads = \"cataly\"\ncataly.model = 'fake/cataly'\nwork = { cwd = '/work' }\nworkers = { work = { destination = 'dev@box', work = 2 } } # worker named work\n",
                "'lead' . lane_threads = \"lead\"\nlead.model = 'fake/cataly'\nlanes = { cwd = '/work' }\nworkers = { work = { destination = 'dev@box', lanes = 2 } } # worker named work\n",
            ),
            (
                "lead = { lane_threads = 'work', model = 'fake/chat' }\nworkers.'a.b'.destination = 'dev@box'\nworkers.'a.b'.work = 2\n",
                "lead = { lane_threads = 'lane', model = 'fake/chat' }\nworkers.'a.b'.destination = 'dev@box'\nworkers.'a.b'.lanes = 2\n",
            ),
        ];
        for (canonical, expected) in cases {
            let original = parse(canonical).unwrap();
            let legacy = legacy_rollback_text(canonical).unwrap().unwrap();
            assert_eq!(legacy, expected);
            let older = parse(&legacy).unwrap();
            assert_eq!(original.lead, older.lead);
            assert_eq!(original.lanes, older.lanes);
            assert_eq!(original.workers, older.workers);
        }
    }

    #[test]
    fn legacy_rollback_spelling_rejects_conflicts_without_dropping_either_value() {
        assert!(legacy_rollback_text("[lead]\nmodel = 'a/b'\n[cataly]\nmodel = 'c/d'").is_err());
    }
}
