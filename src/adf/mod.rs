//! Atlassian Document Format, the JSON Jira uses for rich text, and its conversion to and from
//! Markdown.

mod from_markdown;
mod mention;
mod to_markdown;

use anyhow::{Context, Result, bail};
use serde_json::Value;

pub use from_markdown::markdown_to_adf;
pub use mention::Person;
pub use to_markdown::adf_to_markdown;

use crate::api::Client;
use crate::api::users::{self, Scope};
use crate::cli::{AdfCommand, FileArg};
use crate::context::Ctx;
use crate::output::print_json;

/// Whether a value is an ADF document.
pub fn is_doc(v: &Value) -> bool {
    v["type"] == "doc" && v["content"].is_array()
}

/// The ADF document in a JSON value: the value itself, or the `body` or `description` it holds,
/// as a comment or issue from the API does.
pub fn find_doc(v: &Value) -> Option<Value> {
    [
        v,
        &v["body"],
        &v["description"],
        &v["fields"]["description"],
    ]
    .into_iter()
    .find(|c| is_doc(c))
    .cloned()
}

/// The ADF for a body: the document `text` already is, or its Markdown converted with `find`
/// naming who each `@mention` refers to. `force` rejects anything that is not already ADF.
pub fn body(
    text: &str,
    force: bool,
    find: impl FnMut(&str) -> Result<Option<Person>>,
) -> Result<Value> {
    let trimmed = text.trim();
    if trimmed.starts_with('{')
        && let Ok(v) = serde_json::from_str::<Value>(trimmed)
        && let Some(doc) = find_doc(&v)
    {
        return Ok(doc);
    }
    if force {
        bail!("The body is not an ADF document");
    }
    markdown_to_adf(text, find)
}

/// The user a Markdown `@name` mentions, `@me` included, among those who can see or be assigned
/// the issues of every scope. Nobody matching is a warning, since an `@` in prose need not mention
/// anyone.
pub fn person(client: &Client, scopes: &[Scope], name: &str) -> Result<Option<Person>> {
    let who = if name == "me" { "@me" } else { name };
    let Some(user) = users::find_in(client, who, scopes)? else {
        let scopes: Vec<String> = scopes.iter().map(Scope::to_string).collect();
        eprintln!(
            "warning: nobody who can see or be assigned {} matches @{name}, so it stays plain text",
            scopes.join(" and ")
        );
        return Ok(None);
    };
    Ok(Some(Person {
        id: user["accountId"]
            .as_str()
            .context("User has no account ID")?
            .to_string(),
        name: user["displayName"].as_str().unwrap_or("").to_string(),
    }))
}

/// A field that may hold ADF, plain text, or nothing, as Markdown.
pub fn field_markdown(v: &Value) -> String {
    if is_doc(v) {
        adf_to_markdown(v)
    } else {
        v.as_str().unwrap_or("").to_string()
    }
}

/// Run an `adf` command. `login` is called only to look up mentions for `from-md --project`.
pub fn run(cmd: AdfCommand, login: impl FnOnce() -> Result<Ctx>) -> Result<()> {
    match cmd {
        AdfCommand::FromMd(args) => {
            let markdown = read(args.input)?;
            let doc = match args.project {
                Some(key) => {
                    let key = key.trim().to_uppercase();
                    let client = login()?.client;
                    markdown_to_adf(&markdown, |name| {
                        person(&client, &[Scope::Project(&key)], name)
                    })?
                }
                None => markdown_to_adf(&markdown, |_| Ok(None))?,
            };
            print_json(&doc)
        }
        AdfCommand::ToMd(arg) => {
            let v: Value = serde_json::from_str(&read(arg)?).context("The input is not JSON")?;
            let doc = find_doc(&v).context("The JSON holds no ADF document")?;
            println!("{}", adf_to_markdown(&doc));
            Ok(())
        }
    }
}

fn read(arg: FileArg) -> Result<String> {
    match arg.file {
        Some(path) if path.as_os_str() != "-" => std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display())),
        _ => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                .context("Failed to read stdin")?;
            Ok(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bodies_pass_adf_through_and_convert_markdown() {
        let nobody = |_: &str| Ok(None);
        let doc = json!({"type": "doc", "version": 1, "content": []});
        assert_eq!(body(&doc.to_string(), false, nobody).unwrap(), doc);
        assert_eq!(
            body(&json!({"body": doc}).to_string(), true, nobody).unwrap(),
            doc
        );
        let md = body("hi", false, nobody).unwrap();
        assert_eq!(md["content"][0]["content"][0]["text"], "hi");
        assert!(body("hi", true, nobody).is_err());
        assert!(body("{not json", true, nobody).is_err());
    }

    #[test]
    fn mentions_find_people_and_me_on_the_issue() {
        use mockito::{Matcher, Server};
        let mut server = Server::new();
        server
            .mock("GET", "/myself")
            .with_body(r#"{"accountId": "me-id"}"#)
            .create();
        let found = [
            (
                "accountId",
                "me-id",
                r#"[{"accountId": "me-id", "displayName": "Me Myself"}]"#,
            ),
            (
                "query",
                "ann",
                r#"[{"accountId": "a1", "displayName": "Ann"}]"#,
            ),
            ("query", "nobody", "[]"),
        ];
        for path in ["/user/viewissue/search", "/user/assignable/search"] {
            for (param, value, users) in found {
                server
                    .mock("GET", path)
                    .match_query(Matcher::AllOf(vec![
                        Matcher::UrlEncoded("issueKey".into(), "A-1".into()),
                        Matcher::UrlEncoded(param.into(), value.into()),
                    ]))
                    .with_body(users)
                    .create();
            }
        }
        let client = Client::for_tests(&server.url());
        let scopes = [Scope::Issue("A-1")];
        let doc = body("@me @ann @nobody", false, |name| {
            person(&client, &scopes, name)
        })
        .unwrap();
        assert_eq!(
            doc["content"][0]["content"],
            json!([
                { "type": "mention", "attrs": { "id": "me-id", "text": "@Me Myself" } },
                { "type": "text", "text": " " },
                { "type": "mention", "attrs": { "id": "a1", "text": "@Ann" } },
                { "type": "text", "text": " @nobody" },
            ])
        );
    }

    #[test]
    fn docs_are_found_in_api_shapes() {
        let doc = json!({"type": "doc", "version": 1, "content": []});
        assert_eq!(
            find_doc(&json!({"fields": {"description": doc}})).unwrap(),
            doc
        );
        assert!(find_doc(&json!({"fields": {}})).is_none());
        assert_eq!(field_markdown(&json!("plain")), "plain");
        assert_eq!(field_markdown(&Value::Null), "");
    }
}
