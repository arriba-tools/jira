//! Mentions in Markdown, as `@name`, `@email`, `@accountId`, or `@[Full Name]`: read into ADF
//! mention nodes for the people Jira finds, and written back so they read the same.

use std::collections::HashMap;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::to_markdown::merge_text;

/// Someone a mention names.
pub struct Person {
    pub id: String,
    pub name: String,
}

/// An `@` that Markdown escaped as `\@`, which never starts a mention. Unicode reserves
/// noncharacters for such internal use, so text does not carry one.
pub(super) const ESCAPED_AT: char = '\u{FDD0}';

/// The name a mention at byte `at` of `text` gives, and the byte just past it. `prev` is the
/// character before `at`, or None where a run of text starts.
pub(super) fn parse(text: &str, at: usize, prev: Option<char>) -> Option<(&str, usize)> {
    let rest = text[at..].strip_prefix('@')?;
    // Brackets delimit the name, so `@[...]` needs no boundary before it.
    if let Some(inner) = rest.strip_prefix('[') {
        let close = inner.find(']')?;
        let name = inner[..close].trim();
        if name.is_empty() || name.contains(['[', '\n']) {
            return None;
        }
        return Some((name, at + "@[".len() + close + "]".len()));
    }
    if prev.is_some_and(|c| !opens(c)) {
        return None;
    }
    let len = rest.find(|c: char| !in_word(c)).unwrap_or(rest.len());
    // Punctuation that ends a sentence or an address, as in `@ann:`, is not part of the name.
    let name = rest[..len].trim_end_matches(['.', '-', ':', '@', '+']);
    // A slash after the name makes a path or scoped package, as in `@types/node`.
    if !name.starts_with(char::is_alphanumeric) || rest[name.len()..].starts_with('/') {
        return None;
    }
    Some((name, at + "@".len() + name.len()))
}

/// Characters a mention may follow. Word characters and `/` are left out, so addresses and URLs
/// such as `jane@x.com` and `x.com/@jane` mention nobody.
fn opens(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | '[' | '{' | '"' | '\'' | '“' | '‘' | ',' | ';')
}

/// Characters of a bare name, which also spell emails and account IDs.
fn in_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | ':' | '@')
}

/// Inline nodes with each mention in plain text split out as a placeholder for [`resolve`], and
/// escaped `@`s restored. Code and link text mention nobody.
pub(super) fn split(content: Vec<Value>) -> Vec<Value> {
    let mut out = Vec::new();
    let mut prev = None;
    for node in content {
        if node["type"] != "text" {
            prev = None;
            out.push(node);
            continue;
        }
        let text = node["text"].as_str().unwrap_or("");
        let marks = &node["marks"];
        let plain = !marks
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["type"] == "code" || m["type"] == "link"));
        let before = |at: usize| match at {
            0 => prev,
            _ => text[..at].chars().next_back(),
        };
        let (mut last, mut from) = (0, 0);
        while plain && let Some(found) = text[from..].find('@') {
            let at = from + found;
            let Some((name, end)) = parse(text, at, before(at)) else {
                from = at + 1;
                continue;
            };
            push_text(&mut out, &text[last..at], marks);
            out.push(json!({
                "type": "__mention",
                "name": restore(name),
                "text": restore(&text[at..end]),
                "marks": marks,
            }));
            (last, from) = (end, end);
        }
        push_text(&mut out, &text[last..], marks);
        prev = text.chars().next_back();
    }
    out
}

fn push_text(out: &mut Vec<Value>, text: &str, marks: &Value) {
    if text.is_empty() {
        return;
    }
    let mut node = json!({ "type": "text", "text": restore(text) });
    if !marks.is_null() {
        node["marks"] = marks.clone();
    }
    out.push(node);
}

fn restore(text: &str) -> String {
    text.replace(ESCAPED_AT, "@")
}

/// The placeholders from [`split`] as mentions of the people `find` names, or as their text
/// again where it finds nobody. Each name is looked up once.
pub(super) fn resolve(
    doc: &mut Value,
    find: &mut impl FnMut(&str) -> Result<Option<Person>>,
) -> Result<()> {
    resolve_in(doc, find, &mut HashMap::new())
}

fn resolve_in(
    node: &mut Value,
    find: &mut impl FnMut(&str) -> Result<Option<Person>>,
    found: &mut HashMap<String, Option<Value>>,
) -> Result<()> {
    let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    if !content.iter().any(|n| n["type"] == "__mention") {
        return content
            .iter_mut()
            .try_for_each(|child| resolve_in(child, find, found));
    }
    let mut nodes = Vec::with_capacity(content.len());
    for node in content.drain(..) {
        if node["type"] != "__mention" {
            nodes.push(node);
            continue;
        }
        let name = node["name"].as_str().unwrap_or("");
        if !found.contains_key(name) {
            let person =
                find(name).with_context(|| format!("Could not resolve the mention @{name}"))?;
            found.insert(name.to_string(), person.map(mention));
        }
        match &found[name] {
            Some(mention) => nodes.push(mention.clone()),
            None => push_text(
                &mut nodes,
                node["text"].as_str().unwrap_or(""),
                &node["marks"],
            ),
        }
    }
    *content = merge_text(&nodes);
    Ok(())
}

/// A mention node, which carries no marks.
fn mention(person: Person) -> Value {
    let mut attrs = json!({ "id": person.id });
    if !person.name.is_empty() {
        attrs["text"] = json!(format!("@{}", person.name));
    }
    json!({ "type": "mention", "attrs": attrs })
}

/// Markdown that reads back as the mention after the character `prev` and before the Markdown
/// `after`: `@name` or `@[Full Name]` by its text, or else by its account ID.
pub(super) fn to_markdown(node: &Value, prev: Option<char>, after: &str) -> String {
    let attrs = &node["attrs"];
    let text = attrs["text"].as_str().unwrap_or("");
    let name = text.strip_prefix('@').unwrap_or(text);
    let id = attrs["id"].as_str().unwrap_or("?");
    [name, id]
        .into_iter()
        // `@me` reads back as the login's own account.
        .filter(|n| *n != "me")
        .flat_map(|n| [format!("@{n}"), format!("@[{n}]")].map(|md| (n, md)))
        .find(|(n, md)| parse(&format!("{md}{after}"), 0, prev) == Some((*n, md.len())))
        .map_or_else(|| format!("@[{id}]"), |(_, md)| md)
}

/// Plain text with a backslash before each `@` that would read back as a mention.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    for (at, c) in text.char_indices() {
        // Reading may consume Markdown punctuation before the `@`, as in `**@ann**`, and leave
        // it where a run of text starts.
        let before = prev.filter(|p| !"*_~[]()<>|!`\\".contains(*p));
        if c == '@' && parse(text, at, before).is_some() {
            out.push('\\');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adf::{adf_to_markdown, markdown_to_adf};
    use anyhow::bail;

    fn names(text: &str) -> Vec<&str> {
        text.match_indices('@')
            .filter_map(|(at, _)| parse(text, at, text[..at].chars().next_back()))
            .map(|(name, _)| name)
            .collect()
    }

    #[test]
    fn names_end_at_punctuation_and_need_a_boundary() {
        assert_eq!(names("@ann, (@bo) @cy: @dee."), ["ann", "bo", "cy", "dee"]);
        assert_eq!(
            names("@jane.doe+x@y.com. @557058:950a000f-1e2b"),
            ["jane.doe+x@y.com", "557058:950a000f-1e2b"]
        );
        assert_eq!(names("@[ Jane Doe ] @José"), ["Jane Doe", "José"]);
        assert!(names("jane@x.com x.com/@jane @types/node @ @. @[] @[a\nb] @[open").is_empty());
        assert_eq!(parse("@[Jane Doe]!", 0, None), Some(("Jane Doe", 11)));
        assert_eq!(parse("x @ann's", 2, Some(' ')), Some(("ann", 6)));
        assert_eq!(parse("x@[Ann]", 1, Some('x')), Some(("Ann", 7)));
    }

    /// People by name: `ann` and `Jane Doe` exist, `Sam` is ambiguous, and the rest are nobody.
    fn people(name: &str) -> Result<Option<Person>> {
        match name {
            "ann" => Ok(Some(Person {
                id: "a1".into(),
                name: "Ann".into(),
            })),
            "Jane Doe" => Ok(Some(Person {
                id: "j1".into(),
                name: "Jane Doe".into(),
            })),
            "Sam" => bail!("Several users match Sam"),
            _ => Ok(None),
        }
    }

    fn mention(id: &str, text: &str) -> Value {
        json!({ "type": "mention", "attrs": { "id": id, "text": text } })
    }

    fn text(t: &str) -> Value {
        json!({ "type": "text", "text": t })
    }

    fn inline(md: &str) -> Value {
        markdown_to_adf(md, people).unwrap()["content"][0]["content"].clone()
    }

    #[test]
    fn mentions_resolve_or_stay_text() {
        assert_eq!(
            inline("hi @ann, @[Jane Doe] and @nobody."),
            json!([
                text("hi "),
                mention("a1", "@Ann"),
                text(", "),
                mention("j1", "@Jane Doe"),
                text(" and @nobody."),
            ])
        );
    }

    #[test]
    fn code_links_and_escapes_mention_nobody() {
        assert_eq!(
            inline("`@ann` [@ann](https://x.y) \\@ann jane@ann"),
            json!([
                { "type": "text", "text": "@ann", "marks": [{ "type": "code" }] },
                text(" "),
                { "type": "text", "text": "@ann", "marks": [{ "type": "link", "attrs": { "href": "https://x.y" } }] },
                text(" @ann jane@ann"),
            ])
        );
        let block = markdown_to_adf("```\n@ann\n```", people).unwrap();
        assert_eq!(block["content"][0]["content"], json!([text("@ann")]));
    }

    #[test]
    fn mentions_drop_marks_and_reach_every_block() {
        assert_eq!(
            inline("**see @ann**"),
            json!([
                { "type": "text", "text": "see ", "marks": [{ "type": "strong" }] },
                mention("a1", "@Ann"),
            ])
        );
        let doc = markdown_to_adf(
            "# @ann\n\n- [ ] @ann\n\n| @ann |\n| --- |\n\n> @ann",
            people,
        )
        .unwrap();
        let found = doc.to_string().matches(r#""id":"a1""#).count();
        assert_eq!(found, 4);
    }

    #[test]
    fn each_name_is_looked_up_once() {
        let mut asked = Vec::new();
        let doc = markdown_to_adf("@ann @ann @bo @bo", |name| {
            asked.push(name.to_string());
            people(name)
        })
        .unwrap();
        assert_eq!(asked, ["ann", "bo"]);
        assert_eq!(
            doc["content"][0]["content"],
            json!([
                mention("a1", "@Ann"),
                text(" "),
                mention("a1", "@Ann"),
                text(" @bo @bo")
            ])
        );
    }

    #[test]
    fn lookup_failures_name_the_mention() {
        let err = markdown_to_adf("ask @Sam", people).unwrap_err();
        assert_eq!(err.to_string(), "Could not resolve the mention @Sam");
        assert_eq!(err.root_cause().to_string(), "Several users match Sam");
    }

    #[test]
    fn mentions_write_back_whatever_surrounds_them() {
        let doc = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
            text("x"),
            mention("a1", "@Ann"),
            text("ette and "),
            mention("557058:m", "@me"),
            text(" wrote **@ann**"),
        ]}]});
        let md = adf_to_markdown(&doc);
        assert_eq!(md, "x@[Ann]ette and @557058:m wrote **\\@ann**");
        let back = markdown_to_adf(&md, |name| {
            Ok(match name {
                "Ann" => Some(Person {
                    id: "a1".into(),
                    name: "Ann".into(),
                }),
                "557058:m" => Some(Person {
                    id: name.into(),
                    name: "me".into(),
                }),
                _ => None,
            })
        })
        .unwrap();
        let content = back["content"][0]["content"].as_array().unwrap();
        let ids: Vec<&Value> = content
            .iter()
            .filter(|n| n["type"] == "mention")
            .map(|n| &n["attrs"]["id"])
            .collect();
        assert_eq!(ids, ["a1", "557058:m"]);
        assert_eq!(
            content[..4],
            doc["content"][0]["content"].as_array().unwrap()[..4]
        );
    }

    #[test]
    fn mentions_write_back_as_they_read() {
        let doc = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
            mention("a1", "@Ann"),
            text(" "),
            mention("j1", "@Jane Doe"),
            text(" "),
            { "type": "mention", "attrs": { "id": "557058:x" } },
            text(" @ann and mail ann@x.y"),
        ]}]});
        let md = adf_to_markdown(&doc);
        assert_eq!(md, "@Ann @[Jane Doe] @557058:x \\@ann and mail ann@x.y");
        let back = markdown_to_adf(&md, |name| {
            Ok(match name {
                "Ann" => Some(Person {
                    id: "a1".into(),
                    name: "Ann".into(),
                }),
                "557058:x" => Some(Person {
                    id: name.into(),
                    name: String::new(),
                }),
                _ => people(name)?,
            })
        })
        .unwrap();
        assert_eq!(
            back,
            json!({ "type": "doc", "version": 1, "content": doc["content"] })
        );
    }
}
