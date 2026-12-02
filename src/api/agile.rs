//! Jira Software: the Sprint field, and the sprints of a project's boards through the Agile API.

use anyhow::{Context, Result, anyhow};
use serde_json::Value;
use std::collections::HashSet;

use super::{ApiError, Client, status};

/// The custom field type of the Sprint field Jira Software adds.
pub const SPRINT_TYPE: &str = "com.pyxis.greenhopper.jira:gh-sprint";

/// The ID of the Sprint field, such as `customfield_10020`, which differs between sites.
pub fn sprint_field(client: &Client) -> Result<String> {
    let fields = client.get("field")?;
    fields
        .as_array()
        .and_then(|a| a.iter().find(|f| f["schema"]["custom"] == SPRINT_TYPE))
        .and_then(|f| f["id"].as_str())
        .map(str::to_string)
        .context("This site has no Sprint field, which comes with Jira Software")
}

/// A sprint an issue can move into.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprint {
    pub id: u64,
    pub name: String,
}

/// The active and future sprints of the boards of `project`, each once.
pub fn sprints(client: &Client, project: &str) -> Result<Vec<Sprint>> {
    Ok(list(client, project, "active,future")?
        .iter()
        .filter_map(|s| {
            Some(Sprint {
                id: s["id"].as_u64()?,
                name: s["name"].as_str()?.to_string(),
            })
        })
        .collect())
}

/// The sprints of the boards of `project` in `states`, such as `active,future`, each once, as
/// Jira returns them.
pub fn list(client: &Client, project: &str, states: &str) -> Result<Vec<Value>> {
    let mut sprints = Vec::new();
    let mut seen = HashSet::new();
    for board in pages(client, "board", &[("projectKeyOrId", project)])? {
        // Kanban boards have no sprints.
        if board["type"] == "kanban" {
            continue;
        }
        let Some(id) = board["id"].as_u64() else {
            continue;
        };
        let path = format!("board/{id}/sprint");
        let found = match pages(client, &path, &[("state", states)]) {
            Ok(found) => found,
            // A board with sprints turned off answers 400.
            Err(e) if status(&e) == Some(400) => continue,
            Err(e) => return Err(e),
        };
        // A sprint shared by several boards is listed by each.
        sprints.extend(
            found
                .into_iter()
                .filter(|s| s["id"].as_u64().is_some_and(|id| seen.insert(id))),
        );
    }
    Ok(sprints)
}

/// Every value of a paged Agile listing.
fn pages(client: &Client, path: &str, query: &[(&str, &str)]) -> Result<Vec<Value>> {
    let url = client.agile(path);
    let mut values = Vec::new();
    loop {
        let start = values.len().to_string();
        let mut params = query.to_vec();
        params.push(("startAt", &start));
        let page = client.get_query(&url, &params).map_err(refused)?;
        let batch = page["values"].as_array().cloned().unwrap_or_default();
        let empty = batch.is_empty();
        values.extend(batch);
        if page["isLast"].as_bool().unwrap_or(true) || empty {
            break;
        }
    }
    Ok(values)
}

/// A 401 or 403 from the Agile API, explained: an OAuth login such as acli's may lack the Jira
/// Software scopes it needs.
fn refused(err: anyhow::Error) -> anyhow::Error {
    match err.downcast_ref::<ApiError>() {
        Some(e) if matches!(e.status, 401 | 403) => anyhow!(
            "The Jira Software API refused this login with HTTP {}: {}. Sprints are found \
             through that API, and an OAuth login such as acli's may lack its scopes. Log in with \
             an API token through JIRA_API_TOKEN, JIRA_EMAIL, and JIRA_SITE to list or set \
             sprints.",
            e.status,
            e.message
        ),
        _ => err,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockito::{Matcher, Server};

    #[test]
    fn the_sprint_field_is_found_by_its_type() {
        let mut server = Server::new();
        server
            .mock("GET", "/field")
            .with_body(
                r#"[{"id": "summary", "schema": {"type": "string"}},
                    {"id": "customfield_10760", "name": "Sprint",
                     "schema": {"custom": "com.pyxis.greenhopper.jira:gh-sprint"}}]"#,
            )
            .create();
        let client = Client::for_tests(&server.url());
        assert_eq!(sprint_field(&client).unwrap(), "customfield_10760");

        let mut bare = Server::new();
        bare.mock("GET", "/field").with_body("[]").create();
        let client = Client::for_tests(&bare.url());
        assert_eq!(
            sprint_field(&client).unwrap_err().to_string(),
            "This site has no Sprint field, which comes with Jira Software"
        );
    }

    #[test]
    fn sprints_come_from_each_board_that_has_them_once() {
        let mut server = Server::new();
        server
            .mock("GET", "/rest/agile/1.0/board")
            .match_query(Matcher::AllOf(vec![
                Matcher::UrlEncoded("projectKeyOrId".into(), "A".into()),
                Matcher::UrlEncoded("startAt".into(), "0".into()),
            ]))
            .with_body(
                r#"{"isLast": false, "values": [{"id": 1, "type": "scrum"}, {"id": 2, "type": "kanban"}]}"#,
            )
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board")
            .match_query(Matcher::UrlEncoded("startAt".into(), "2".into()))
            .with_body(r#"{"isLast": true, "values": [{"id": 3, "type": "simple"}, {"id": 4, "type": "scrum"}]}"#)
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board/1/sprint")
            .match_query(Matcher::UrlEncoded("state".into(), "active,future".into()))
            .with_body(r#"{"isLast": true, "values": [{"id": 7, "name": "A Sprint 1"}, {"id": 8, "name": "A Sprint 2"}]}"#)
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board/3/sprint")
            .match_query(Matcher::Any)
            .with_status(400)
            .with_body(r#"{"errorMessages": ["The board does not support sprints"]}"#)
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board/4/sprint")
            .match_query(Matcher::Any)
            .with_body(r#"{"isLast": true, "values": [{"id": 8, "name": "A Sprint 2"}, {"id": 9, "name": "Shared"}]}"#)
            .create();
        let client = Client::for_tests(&server.url());
        let names: Vec<String> = sprints(&client, "A")
            .unwrap()
            .into_iter()
            .map(|s| format!("{} {}", s.id, s.name))
            .collect();
        assert_eq!(names, ["7 A Sprint 1", "8 A Sprint 2", "9 Shared"]);
    }

    #[test]
    fn listed_sprints_keep_their_fields_in_the_states_asked() {
        let mut server = Server::new();
        server
            .mock("GET", "/rest/agile/1.0/board")
            .match_query(Matcher::Any)
            .with_body(r#"{"isLast": true, "values": [{"id": 1, "type": "scrum"}]}"#)
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board/1/sprint")
            .match_query(Matcher::UrlEncoded("state".into(), "closed".into()))
            .with_body(
                r#"{"isLast": true, "values": [{"id": 5, "name": "Old", "state": "closed"}]}"#,
            )
            .create();
        let client = Client::for_tests(&server.url());
        assert_eq!(
            list(&client, "A", "closed").unwrap(),
            [serde_json::json!({"id": 5, "name": "Old", "state": "closed"})]
        );
    }

    #[test]
    fn a_refused_login_is_explained() {
        let mut server = Server::new();
        server
            .mock("GET", "/rest/agile/1.0/board")
            .match_query(Matcher::Any)
            .with_status(401)
            .with_body(r#"{"code": 401, "message": "Unauthorized; scope does not match"}"#)
            .create();
        let client = Client::for_tests(&server.url());
        let err = sprints(&client, "A").unwrap_err().to_string();
        assert!(
            err.starts_with(
                "The Jira Software API refused this login with HTTP 401: Unauthorized; scope \
                 does not match. Sprints are found through that API"
            ),
            "{err}"
        );
    }
}
