use anyhow::{Context, Result};
use serde_json::Value;

use super::Client;

/// Projects the login can see, filtered by `query` against key and name, up to `limit`.
pub fn list(client: &Client, query: Option<&str>, limit: Option<usize>) -> Result<Vec<Value>> {
    let mut projects = Vec::new();
    let mut start = 0usize;
    loop {
        let remaining = limit.map(|l| l.saturating_sub(projects.len()));
        if remaining == Some(0) {
            break;
        }
        let page_size = remaining.unwrap_or(50).min(50).to_string();
        let start_text = start.to_string();
        let mut query_params = vec![
            ("startAt", start_text.as_str()),
            ("maxResults", page_size.as_str()),
            ("orderBy", "key"),
        ];
        if let Some(q) = query {
            query_params.push(("query", q));
        }
        let page = client.get_query("project/search", &query_params)?;
        let values = page["values"].as_array().cloned().unwrap_or_default();
        let count = values.len();
        projects.extend(values);
        if page["isLast"].as_bool().unwrap_or(true) || count == 0 {
            break;
        }
        start += count;
    }
    Ok(projects)
}

/// The components of project `key`.
pub fn components(client: &Client, key: &str) -> Result<Vec<Value>> {
    let list = client.get(&format!("project/{key}/components"))?;
    Ok(list.as_array().cloned().unwrap_or_default())
}

/// The versions of project `key`, archived ones included, in the project's release order.
pub fn versions(client: &Client, key: &str) -> Result<Vec<Value>> {
    let list = client.get(&format!("project/{key}/versions"))?;
    Ok(list.as_array().cloned().unwrap_or_default())
}

/// The numeric ID of project `key`, which the version endpoints take in place of the key.
pub fn id(client: &Client, key: &str) -> Result<u64> {
    let project = client.get(&format!("project/{key}"))?;
    project["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .with_context(|| format!("Jira returned project {key} without an ID"))
}

/// Create a version from `fields`, which hold at least its `name` and `projectId`.
pub fn create_version(client: &Client, fields: &Value) -> Result<Value> {
    client.post("version", fields)
}

/// Update version `id` with `fields`. Releasing a version takes an update, as Jira documents
/// `released` as not applicable on create.
pub fn update_version(client: &Client, id: &str, fields: &Value) -> Result<Value> {
    client.put(&format!("version/{id}"), fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockito::{Matcher, Server};

    #[test]
    fn pages_until_the_last_or_the_limit() {
        let mut server = Server::new();
        server
            .mock("GET", "/project/search")
            .match_query(Matcher::AllOf(vec![
                Matcher::UrlEncoded("startAt".into(), "0".into()),
                Matcher::UrlEncoded("query".into(), "d".into()),
            ]))
            .with_body(r#"{"values": [{"key": "D1"}, {"key": "D2"}], "isLast": false}"#)
            .create();
        server
            .mock("GET", "/project/search")
            .match_query(Matcher::UrlEncoded("startAt".into(), "2".into()))
            .with_body(r#"{"values": [{"key": "D3"}], "isLast": true}"#)
            .create();
        let client = Client::for_tests(&server.url());
        let all = list(&client, Some("d"), None).unwrap();
        assert_eq!(all.len(), 3);
        let some = list(&client, Some("d"), Some(2)).unwrap();
        assert_eq!(some.len(), 2);
    }

    #[test]
    fn components_and_versions_come_from_the_project() {
        let mut server = Server::new();
        server
            .mock("GET", "/project/A/components")
            .with_body(r#"[{"id": "1", "name": "Launcher"}]"#)
            .create();
        server
            .mock("GET", "/project/A/versions")
            .with_body(r#"[{"id": "2", "name": "0.9.0"}, {"id": "3", "name": "1.0.0"}]"#)
            .create();
        let client = Client::for_tests(&server.url());
        let names = |list: Vec<Value>| -> Vec<String> {
            list.iter()
                .map(|v| v["name"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(names(components(&client, "A").unwrap()), ["Launcher"]);
        assert_eq!(names(versions(&client, "A").unwrap()), ["0.9.0", "1.0.0"]);
    }
}
