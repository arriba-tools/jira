//! The notifications behind the bell in Jira. Atlassian only serves them through its GraphQL API,
//! which doesn't document them.

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

use super::{Client, issues};

const PAGE: usize = 50;

/// Marked read in one request.
const BATCH: usize = 25;

const FEED: &str = "query Feed($first: Int, $after: String, $site: String, $filter: InfluentsNotificationFilter) {
  notifications {
    notificationFeed(first: $first, after: $after, collabContextRoutingAri: $site, filter: $filter) {
      nodes {
        groupId
        groupSize
        headNotification {
          timestamp
          readState
          category
          content { message url entity { title } actor { displayName } }
          analyticsAttributes { key value }
        }
      }
      pageInfo { endCursor }
    }
  }
}";

/// The latest notification of a group, which holds the ones about the same issue.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Notification {
    /// The group's ID, which marks all of it read.
    pub id: String,
    /// None when it is not about an issue, such as a reminder of what is due.
    pub key: Option<String>,
    pub title: String,
    pub message: String,
    pub by: String,
    /// `direct`, or `watching` for an issue you only watch.
    pub category: String,
    pub url: String,
    pub at: String,
    pub unread: bool,
    /// Notifications in the group.
    pub count: u64,
}

/// The cloud ID of the site, for a login that came without one.
pub fn cloud_id(client: &Client) -> Result<String> {
    client.get(&client.site_url("_edge/tenant_info"))?["cloudId"]
        .as_str()
        .map(str::to_string)
        .context("Could not read the site's cloud ID")
}

/// Without the site, the API returns no notifications and marks none read, yet reports success.
fn site_ari(cloud_id: &str) -> String {
    format!("ari:cloud:jira::site/{cloud_id}")
}

/// The site's notifications, newest first: the unread ones, or with `all` the read ones too.
pub fn list(client: &Client, cloud_id: &str, all: bool) -> Result<Vec<Notification>> {
    let mut filter = json!({"productFilter": "jira"});
    if !all {
        filter["readStateFilter"] = json!("unread");
    }
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut after = Value::Null;
    loop {
        let variables = json!({
            "first": PAGE, "after": after, "site": site_ari(cloud_id), "filter": filter
        });
        let data = client.graphql(FEED, variables)?;
        let feed = &data["notifications"]["notificationFeed"];
        let nodes = feed["nodes"]
            .as_array()
            .context("Jira returned no notification feed")?;
        let before = seen.len();
        for node in nodes {
            let Some(notification) = parse(node) else {
                continue;
            };
            if seen.insert(notification.id.clone()) && on_site(node, cloud_id) {
                found.push(notification);
            }
        }
        // The API reports a next page even after the last one.
        after = feed["pageInfo"]["endCursor"].clone();
        if seen.len() == before || after.is_null() {
            return Ok(found);
        }
    }
}

/// Mark the groups with these IDs read.
pub fn mark_read(client: &Client, cloud_id: &str, ids: &[&str]) -> Result<()> {
    for batch in ids.chunks(BATCH) {
        let mut variables = Map::from_iter([("site".to_string(), json!(site_ari(cloud_id)))]);
        let mut params = String::new();
        let mut calls = String::new();
        for (i, id) in batch.iter().enumerate() {
            params += &format!(", $g{i}: String!");
            calls += &format!(
                " m{i}: markNotificationsByGroupIdAsRead(groupId: $g{i}, collabContextRoutingAri: $site)"
            );
            variables.insert(format!("g{i}"), json!(id));
        }
        let query =
            format!("mutation MarkRead($site: String{params}) {{ notifications {{{calls} }} }}");
        client.graphql(&query, Value::Object(variables))?;
    }
    Ok(())
}

fn parse(node: &Value) -> Option<Notification> {
    let head = &node["headNotification"];
    let content = &head["content"];
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let url = text(&content["url"]);
    Some(Notification {
        id: node["groupId"].as_str()?.to_string(),
        key: issues::parse_key(&url).ok(),
        title: text(&content["entity"]["title"]),
        message: text(&content["message"]),
        by: text(&content["actor"]["displayName"]),
        category: text(&head["category"]),
        url,
        at: text(&head["timestamp"]),
        unread: head["readState"] == "unread",
        count: node["groupSize"].as_u64().unwrap_or(1),
    })
}

/// Whether a notification is from the site, since the feed can hold those of the account's others.
fn on_site(node: &Value, cloud_id: &str) -> bool {
    node["headNotification"]["analyticsAttributes"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["key"] == "cloudId"))
        .is_none_or(|a| a["value"] == cloud_id)
}
