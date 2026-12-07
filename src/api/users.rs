use std::fmt;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use super::Client;

/// The account the login belongs to.
pub fn myself(client: &Client) -> Result<Value> {
    client.get("myself")
}

/// The account ID for `who`: `@me`, an account ID, an email, or a display name.
pub fn account_id(client: &Client, who: &str) -> Result<String> {
    let who = who.trim();
    if who == "@me" {
        return myself(client)?["accountId"]
            .as_str()
            .map(str::to_string)
            .context("Could not read your account ID");
    }
    if looks_like_account_id(who) {
        return Ok(who.to_string());
    }
    let found = client.get_query("user/search", &[("query", who)])?;
    let Some(user) = pick(list(found), who)? else {
        bail!("No user matches {who}")
    };
    user["accountId"]
        .as_str()
        .map(str::to_string)
        .context("User has no account ID")
}

/// Issues a user search is limited to: one issue, or any issue in a project.
#[derive(Clone, Copy, Debug)]
pub enum Scope<'a> {
    Issue(&'a str),
    Project(&'a str),
}

impl fmt::Display for Scope<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Scope::Issue(key) => f.write_str(key),
            Scope::Project(key) => write!(f, "issues in {key}"),
        }
    }
}

/// The user `who` names, `@me` included, among those who can see or be assigned the issues of
/// every scope. None when nobody does.
pub fn find_in(client: &Client, who: &str, scopes: &[Scope]) -> Result<Option<Value>> {
    let who = who.trim();
    let me;
    let by = if who == "@me" {
        me = myself(client)?;
        let id = me["accountId"].as_str();
        ("accountId", id.context("Could not read your account ID")?)
    } else if looks_like_account_id(who) {
        ("accountId", who)
    } else {
        ("query", who)
    };
    let mut found: Option<Vec<Value>> = None;
    for scope in scopes {
        let here = in_scope(client, *scope, by)?;
        found = Some(match found {
            None => here,
            Some(prior) => prior
                .into_iter()
                .filter(|u| here.iter().any(|h| h["accountId"] == u["accountId"]))
                .collect(),
        });
    }
    pick(found.unwrap_or_default(), who)
}

/// The users `by` matches who can see or be assigned the issues of `scope`.
fn in_scope(client: &Client, scope: Scope, by: (&str, &str)) -> Result<Vec<Value>> {
    let (browse, assign) = match scope {
        Scope::Issue(key) => (("issueKey", key), ("issueKey", key)),
        Scope::Project(key) => (("projectKey", key), ("project", key)),
    };
    // Each search filters only this many of the site's users that `by` matches, so the default of
    // 50 can hide a project's member behind namesakes elsewhere on the site.
    let max = ("maxResults", "1000");
    let mut users = list(client.get_query("user/viewissue/search", &[browse, by, max])?);
    for user in list(client.get_query("user/assignable/search", &[assign, by, max])?) {
        if !users.iter().any(|u| u["accountId"] == user["accountId"]) {
            users.push(user);
        }
    }
    Ok(users)
}

fn list(v: Value) -> Vec<Value> {
    match v {
        Value::Array(users) => users,
        _ => Vec::new(),
    }
}

/// The one user of `users` that `who` names: the only one, or else the only one whose name or
/// email is exactly `who`.
fn pick(users: Vec<Value>, who: &str) -> Result<Option<Value>> {
    if users.len() <= 1 {
        return Ok(users.into_iter().next());
    }
    let folded = who.to_lowercase();
    let exact: Vec<&Value> = users
        .iter()
        .filter(|u| {
            ["displayName", "emailAddress"]
                .iter()
                .any(|k| u[k].as_str().is_some_and(|v| v.to_lowercase() == folded))
        })
        .collect();
    if let [one] = exact.as_slice() {
        return Ok(Some((*one).clone()));
    }
    let names: Vec<String> = users
        .iter()
        .map(|u| {
            format!(
                "{} <{}>",
                u["displayName"].as_str().unwrap_or("?"),
                u["emailAddress"].as_str().unwrap_or("hidden")
            )
        })
        .collect();
    bail!("Several users match {who}: {}", names.join(", "))
}

/// Account IDs look like `557058:uuid`, `712020:uuid`, or 24 hex digits.
fn looks_like_account_id(s: &str) -> bool {
    if s.contains('@') || s.contains(' ') {
        return false;
    }
    s.contains(':') || (s.len() == 24 && s.chars().all(|c| c.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockito::{Matcher, Server};

    #[test]
    fn account_ids_resolve_from_me_ids_and_searches() {
        let mut server = Server::new();
        server
            .mock("GET", "/myself")
            .with_body(r#"{"accountId": "me-id"}"#)
            .create();
        server
            .mock("GET", "/user/search")
            .match_query(Matcher::UrlEncoded("query".into(), "one@x.com".into()))
            .with_body(r#"[{"accountId": "one-id"}]"#)
            .create();
        server
            .mock("GET", "/user/search")
            .match_query(Matcher::UrlEncoded("query".into(), "nobody".into()))
            .with_body("[]")
            .create();
        server
            .mock("GET", "/user/search")
            .match_query(Matcher::UrlEncoded("query".into(), "Sam".into()))
            .with_body(r#"[{"accountId": "a", "displayName": "Sam A", "emailAddress": "a@x"}, {"accountId": "b", "displayName": "Sam B"}]"#)
            .create();
        server
            .mock("GET", "/user/search")
            .match_query(Matcher::UrlEncoded("query".into(), "sam a".into()))
            .with_body(r#"[{"accountId": "a", "displayName": "Sam A"}, {"accountId": "c", "displayName": "Sam Ames"}]"#)
            .create();
        let client = Client::for_tests(&server.url());
        assert_eq!(account_id(&client, "@me").unwrap(), "me-id");
        assert_eq!(account_id(&client, "sam a").unwrap(), "a");
        assert_eq!(account_id(&client, "557058:abc").unwrap(), "557058:abc");
        assert_eq!(account_id(&client, "one@x.com").unwrap(), "one-id");
        assert_eq!(
            account_id(&client, "nobody").unwrap_err().to_string(),
            "No user matches nobody"
        );
        assert_eq!(
            account_id(&client, "Sam").unwrap_err().to_string(),
            "Several users match Sam: Sam A <a@x>, Sam B <hidden>"
        );
    }

    /// A search of `path` for `scope` and `by`, answering `body`.
    fn search(server: &mut Server, path: &str, scope: (&str, &str), by: (&str, &str), body: &str) {
        server
            .mock("GET", path)
            .match_query(Matcher::AllOf(vec![
                Matcher::UrlEncoded(scope.0.into(), scope.1.into()),
                Matcher::UrlEncoded(by.0.into(), by.1.into()),
                Matcher::UrlEncoded("maxResults".into(), "1000".into()),
            ]))
            .with_body(body)
            .create();
    }

    const BROWSE: &str = "/user/viewissue/search";
    const ASSIGN: &str = "/user/assignable/search";

    #[test]
    fn scoped_users_can_see_or_be_assigned_the_issue() {
        let mut server = Server::new();
        let jane = ("query", "jane doe");
        search(
            &mut server,
            BROWSE,
            ("issueKey", "A-1"),
            jane,
            r#"[{"accountId": "d1", "displayName": "Jane Doerr"}]"#,
        );
        search(
            &mut server,
            ASSIGN,
            ("issueKey", "A-1"),
            jane,
            r#"[{"accountId": "d1", "displayName": "Jane Doerr"}, {"accountId": "d2", "displayName": "Jane Doe"}]"#,
        );
        let sam = ("query", "Sam");
        search(
            &mut server,
            BROWSE,
            ("projectKey", "A"),
            sam,
            r#"[{"accountId": "s1", "displayName": "Sam A"}]"#,
        );
        search(
            &mut server,
            ASSIGN,
            ("project", "A"),
            sam,
            r#"[{"accountId": "s2", "displayName": "Sam B"}]"#,
        );
        let id = ("accountId", "557058:x");
        search(
            &mut server,
            BROWSE,
            ("issueKey", "A-1"),
            id,
            r#"[{"accountId": "557058:x"}]"#,
        );
        search(&mut server, ASSIGN, ("issueKey", "A-1"), id, "[]");
        let client = Client::for_tests(&server.url());
        let found = |who, scopes: &[Scope]| {
            find_in(&client, who, scopes)
                .unwrap()
                .map(|u| u["accountId"].clone())
        };
        assert_eq!(found("jane doe", &[Scope::Issue("A-1")]).unwrap(), "d2");
        assert_eq!(
            found("557058:x", &[Scope::Issue("A-1")]).unwrap(),
            "557058:x"
        );
        assert_eq!(
            find_in(&client, "Sam", &[Scope::Project("A")])
                .unwrap_err()
                .to_string(),
            "Several users match Sam: Sam A <hidden>, Sam B <hidden>"
        );
    }

    #[test]
    fn several_scopes_keep_the_users_in_all_of_them() {
        let mut server = Server::new();
        let me = ("accountId", "me-id");
        server
            .mock("GET", "/myself")
            .with_body(r#"{"accountId": "me-id"}"#)
            .create();
        search(
            &mut server,
            BROWSE,
            ("issueKey", "A-1"),
            me,
            r#"[{"accountId": "me-id"}]"#,
        );
        search(&mut server, ASSIGN, ("issueKey", "A-1"), me, "[]");
        search(&mut server, BROWSE, ("issueKey", "B-1"), me, "[]");
        search(&mut server, ASSIGN, ("issueKey", "B-1"), me, "[]");
        let sam = ("query", "sam");
        for key in ["A-1", "B-1"] {
            search(&mut server, ASSIGN, ("issueKey", key), sam, "[]");
        }
        search(
            &mut server,
            BROWSE,
            ("issueKey", "A-1"),
            sam,
            r#"[{"accountId": "s1"}, {"accountId": "s2"}]"#,
        );
        search(
            &mut server,
            BROWSE,
            ("issueKey", "B-1"),
            sam,
            r#"[{"accountId": "s2"}]"#,
        );
        let client = Client::for_tests(&server.url());
        let both = [Scope::Issue("A-1"), Scope::Issue("B-1")];
        assert!(find_in(&client, "@me", &both[..1]).unwrap().is_some());
        assert!(find_in(&client, "@me", &both).unwrap().is_none());
        assert_eq!(
            find_in(&client, "sam", &both).unwrap().unwrap()["accountId"],
            "s2"
        );
    }

    #[test]
    fn account_id_shapes() {
        assert!(looks_like_account_id(
            "557058:950a000f-1e2b-429e-82a3-be2b67428976"
        ));
        assert!(looks_like_account_id("5b10ac8d82e05b22cc7d4ef5"));
        assert!(!looks_like_account_id("me@x.com"));
        assert!(!looks_like_account_id("Nathan M"));
    }
}
