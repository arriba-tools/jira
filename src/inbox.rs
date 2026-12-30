//! Your Jira notifications, the ones behind the bell in Jira.

use anyhow::Result;

use crate::api::issues::parse_key;
use crate::api::notifications::{self, Notification};
use crate::cli::{InboxCommand, InboxListArgs, InboxReadArgs};
use crate::context::Ctx;
use crate::output::{date, print_json, table};
use crate::prompt::confirm;

pub fn run(ctx: &Ctx, cmd: InboxCommand) -> Result<()> {
    match cmd {
        InboxCommand::List(args) => list(ctx, &args),
        InboxCommand::Read(args) => read(ctx, &args),
    }
}

fn cloud_id(ctx: &Ctx) -> Result<String> {
    match &ctx.creds.cloud_id {
        Some(id) => Ok(id.clone()),
        None => notifications::cloud_id(&ctx.client),
    }
}

fn list(ctx: &Ctx, args: &InboxListArgs) -> Result<()> {
    let found = notifications::list(&ctx.client, &cloud_id(ctx)?, args.all)?;
    if ctx.json {
        return print_json(&found);
    }
    if found.is_empty() {
        println!("No {}notifications.", if args.all { "" } else { "unread " });
        return Ok(());
    }
    let rows: Vec<Vec<String>> = found.iter().map(|n| row(n, args.all)).collect();
    println!("{}", table(&rows, ""));
    Ok(())
}

fn row(n: &Notification, all: bool) -> Vec<String> {
    let more = match n.count {
        0 | 1 => String::new(),
        count => format!(" (+{})", count - 1),
    };
    let mut row = vec![
        date(&n.at),
        n.key.clone().unwrap_or_else(|| "-".to_string()),
        format!("{}{more}", n.message),
        n.title.clone(),
    ];
    if all {
        row.insert(0, if n.unread { "unread" } else { "read" }.to_string());
    }
    row
}

fn read(ctx: &Ctx, args: &InboxReadArgs) -> Result<()> {
    let marked = mark(ctx, args)?;
    if ctx.json {
        return print_json(&marked);
    }
    match marked.len() {
        0 => println!("Nothing to mark read."),
        n => println!("Marked {} read.", counted(n)),
    }
    Ok(())
}

fn counted(n: usize) -> String {
    format!("{n} notification{}", if n == 1 { "" } else { "s" })
}

/// Mark the notifications `args` names read and return them.
fn mark(ctx: &Ctx, args: &InboxReadArgs) -> Result<Vec<Notification>> {
    let keys = args
        .keys
        .iter()
        .map(|k| parse_key(k))
        .collect::<Result<Vec<_>>>()?;
    let cloud_id = cloud_id(ctx)?;
    let mut unread = notifications::list(&ctx.client, &cloud_id, false)?;
    if !args.all {
        unread.retain(|n| n.key.as_ref().is_some_and(|k| keys.contains(k)));
    }
    if unread.is_empty() {
        return Ok(unread);
    }
    let question = format!("Mark all {} read?", counted(unread.len()));
    if args.all && !confirm(&question, ctx.yes)? {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = unread.iter().map(|n| n.id.as_str()).collect();
    notifications::mark_read(&ctx.client, &cloud_id, &ids)?;
    unread.iter_mut().for_each(|n| n.unread = false);
    Ok(unread)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Client;
    use crate::credentials::{Auth, Credentials, Source};
    use mockito::{Matcher, Mock, Server};
    use serde_json::{Value, json};

    const SITE: &str = "ari:cloud:jira::site/c1";

    fn ctx(server: &Server, cloud_id: Option<&str>, yes: bool) -> Ctx {
        Ctx {
            client: Client::for_tests(&server.url()),
            creds: Credentials {
                auth: Auth::Bearer("t".into()),
                api: server.url(),
                site: "x.atlassian.net".into(),
                cloud_id: cloud_id.map(str::to_string),
                email: None,
                expiry: None,
                source: Source::Env(vec![]),
            },
            site: None,
            json: false,
            yes,
        }
    }

    fn node(id: &str, url: &str, cloud: &str, count: u64) -> Value {
        json!({"groupId": id, "groupSize": count, "headNotification": {
            "timestamp": "2026-12-01T10:00:00.000Z", "readState": "unread", "category": "direct",
            "content": {"message": "Ann commented on a bug", "url": url,
                "entity": {"title": "Crash"}, "actor": {"displayName": "Ann"}},
            "analyticsAttributes": [{"key": "cloudId", "value": cloud}]
        }})
    }

    fn page(
        server: &mut Server,
        after: Value,
        filter: Value,
        nodes: Vec<Value>,
        end: &str,
    ) -> Mock {
        server
            .mock("POST", "/gateway/api/graphql")
            .match_body(Matcher::PartialJson(json!({"variables": {
                "after": after, "site": SITE, "filter": filter
            }})))
            .with_body(
                json!({"data": {"notifications": {"notificationFeed": {
                    "nodes": nodes, "pageInfo": {"endCursor": end}
                }}}})
                .to_string(),
            )
            .create()
    }

    /// Two pages of unread notifications, one of them from another site, then the empty page.
    fn unread(server: &mut Server) -> Vec<Mock> {
        let filter = json!({"productFilter": "jira", "readStateFilter": "unread"});
        let issue = |key: &str| format!("https://x.atlassian.net/browse/{key}?focusedCommentId=1");
        let first = vec![
            node("g1", &issue("A-1"), "c1", 3),
            node("g2", &issue("B-2"), "other", 1),
        ];
        let second = vec![
            node("g3", &issue("A-3"), "c1", 1),
            node("g4", "https://x.atlassian.net/issues/?jql=due", "c1", 1),
        ];
        vec![
            page(server, Value::Null, filter.clone(), first, "one"),
            page(server, json!("one"), filter.clone(), second, "two"),
            page(server, json!("two"), filter, vec![], "three"),
        ]
    }

    fn marks(server: &mut Server, variables: Value) -> Mock {
        server
            .mock("POST", "/gateway/api/graphql")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("markNotificationsByGroupIdAsRead".into()),
                Matcher::PartialJson(json!({"variables": variables})),
            ]))
            .with_body(r#"{"data": {"notifications": {"m0": ""}}}"#)
            .create()
    }

    fn args(keys: &[&str], all: bool) -> InboxReadArgs {
        InboxReadArgs {
            keys: keys.iter().map(|k| k.to_string()).collect(),
            all,
        }
    }

    fn ids(found: &[Notification]) -> Vec<&str> {
        found.iter().map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn the_list_joins_pages_and_skips_other_sites() {
        let mut server = Server::new();
        let pages = unread(&mut server);
        let ctx = ctx(&server, Some("c1"), true);
        let found = notifications::list(&ctx.client, "c1", false).unwrap();
        assert_eq!(ids(&found), ["g1", "g3", "g4"]);
        assert_eq!(found[0].key.as_deref(), Some("A-1"));
        assert_eq!(found[2].key, None);
        assert!(found[0].unread);
        pages.iter().for_each(Mock::assert);

        assert_eq!(
            row(&found[0], false)[1..],
            ["A-1", "Ann commented on a bug (+2)", "Crash"]
        );
        assert_eq!(row(&found[2], true)[0], "unread");
        assert_eq!(
            row(&found[2], true)[2..],
            ["-", "Ann commented on a bug", "Crash"]
        );
    }

    #[test]
    fn all_lists_the_read_ones_too() {
        let mut server = Server::new();
        let mut read = node("g1", "https://x.atlassian.net/browse/A-1", "c1", 1);
        read["headNotification"]["readState"] = json!("read");
        let filter = json!({"productFilter": "jira"});
        page(&mut server, Value::Null, filter.clone(), vec![read], "one");
        page(&mut server, json!("one"), filter, vec![], "two");
        let ctx = ctx(&server, Some("c1"), true);
        let found = notifications::list(&ctx.client, "c1", true).unwrap();
        assert_eq!(row(&found[0], true)[0], "read");
    }

    #[test]
    fn keys_and_links_pick_what_is_marked() {
        let mut server = Server::new();
        unread(&mut server);
        let marked = marks(&mut server, json!({"site": SITE, "g0": "g3"}));
        let ctx = ctx(&server, Some("c1"), false);
        let link = "https://x.atlassian.net/browse/A-3";
        assert_eq!(
            ids(&mark(&ctx, &args(&[link, "Z-9"], false)).unwrap()),
            ["g3"]
        );
        marked.assert();
        assert!(mark(&ctx, &args(&["Z-9"], false)).unwrap().is_empty());
        assert!(mark(&ctx, &args(&["nonsense"], false)).is_err());
        marked.expect(1).assert();
    }

    #[test]
    fn all_is_confirmed_and_marks_everything_on_the_site() {
        let mut server = Server::new();
        unread(&mut server);
        let marked = marks(
            &mut server,
            json!({"site": SITE, "g0": "g1", "g1": "g3", "g2": "g4"}),
        );
        let found = mark(&ctx(&server, Some("c1"), true), &args(&[], true)).unwrap();
        assert_eq!(ids(&found), ["g1", "g3", "g4"]);
        assert!(found.iter().all(|n| !n.unread));
        marked.assert();
    }

    #[test]
    fn many_are_marked_in_batches() {
        let mut server = Server::new();
        let first = marks(&mut server, json!({"g0": "n0", "g24": "n24"}));
        let second = marks(&mut server, json!({"g0": "n25"}));
        let names: Vec<String> = (0..26).map(|i| format!("n{i}")).collect();
        let ids: Vec<&str> = names.iter().map(String::as_str).collect();
        notifications::mark_read(&Client::for_tests(&server.url()), "c1", &ids).unwrap();
        first.assert();
        second.assert();
    }

    #[test]
    fn a_login_without_a_cloud_id_asks_the_site() {
        let mut server = Server::new();
        server
            .mock("GET", "/_edge/tenant_info")
            .with_body(r#"{"cloudId": "c1"}"#)
            .create();
        assert_eq!(cloud_id(&ctx(&server, None, true)).unwrap(), "c1");
    }

    #[test]
    fn graphql_errors_fail_the_command() {
        let mut server = Server::new();
        server
            .mock("POST", "/gateway/api/graphql")
            .with_body(r#"{"errors": [{"message": "Not allowed"}], "data": null}"#)
            .create();
        let err = notifications::list(&Client::for_tests(&server.url()), "c1", false).unwrap_err();
        assert!(err.to_string().contains("Not allowed"), "{err}");
    }
}
