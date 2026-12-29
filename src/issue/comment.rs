use anyhow::{Result, bail};
use serde_json::json;

use super::body;
use super::view::comment_header;
use crate::adf;
use crate::api::issues::{self, parse_key};
use crate::api::users::Scope;
use crate::api::{Client, comments};
use crate::cli::{CommentAddArgs, CommentCommand, CommentDeleteArgs, CommentEditArgs, KeyArg};
use crate::context::Ctx;
use crate::output::print_json;
use crate::prompt;

pub fn run(ctx: &Ctx, cmd: CommentCommand) -> Result<()> {
    match cmd {
        CommentCommand::List(args) => list(ctx, args),
        CommentCommand::Add(args) => add(ctx, args),
        CommentCommand::Edit(args) => edit(ctx, args),
        CommentCommand::Delete(args) => delete(ctx, args),
    }
}

fn list(ctx: &Ctx, args: KeyArg) -> Result<()> {
    let key = parse_key(&args.key)?;
    let comments = comments::list(&ctx.client, &key)?;
    if ctx.json {
        return print_json(&comments);
    }
    if comments.is_empty() {
        println!("No comments on {key}.");
        return Ok(());
    }
    for (i, c) in comments.iter().enumerate() {
        if i > 0 {
            println!();
        }
        println!("{}", comment_header(c));
        let text = adf::field_markdown(&c["body"]);
        if !text.trim().is_empty() {
            println!("{}", text.trim_end());
        }
    }
    Ok(())
}

fn add(ctx: &Ctx, args: CommentAddArgs) -> Result<()> {
    let key = parse_key(&args.key)?;
    if args.internal {
        require_service_project(&ctx.client, &key)?;
    }
    let doc = body(
        &ctx.client,
        &[Scope::Issue(&key)],
        args.body.as_deref(),
        args.file.as_deref(),
        args.adf,
        "comment",
    )?;
    let comment = comments::add(&ctx.client, &key, &doc, args.internal)?;
    let id = comment["id"].as_str().unwrap_or("?");
    if ctx.json {
        return print_json(&comment);
    }
    let kind = if args.internal {
        "internal comment"
    } else {
        "comment"
    };
    println!("Added {kind} {id} to {key}\n{}", comment_url(ctx, &key, id));
    Ok(())
}

/// Fail unless the issue is in a service project. Elsewhere Jira accepts an internal comment but
/// shows it to everyone who can see the issue.
fn require_service_project(client: &Client, key: &str) -> Result<()> {
    let issue = issues::fetch(client, key, "project", "")?;
    let kind = issue["fields"]["project"]["projectTypeKey"]
        .as_str()
        .unwrap_or("unknown");
    if kind != "service_desk" {
        bail!("--internal needs a service project, but the project type of {key} is {kind}");
    }
    Ok(())
}

fn edit(ctx: &Ctx, args: CommentEditArgs) -> Result<()> {
    let key = parse_key(&args.key)?;
    let doc = body(
        &ctx.client,
        &[Scope::Issue(&key)],
        args.body.as_deref(),
        args.file.as_deref(),
        args.adf,
        "comment",
    )?;
    let comment = comments::edit(&ctx.client, &key, &args.id, &doc)?;
    if ctx.json {
        return print_json(&comment);
    }
    println!(
        "Updated comment {} on {key}\n{}",
        args.id,
        comment_url(ctx, &key, &args.id)
    );
    Ok(())
}

fn delete(ctx: &Ctx, args: CommentDeleteArgs) -> Result<()> {
    let key = parse_key(&args.key)?;
    let question = format!("Delete comment {} on {key}?", args.id);
    if !prompt::confirm(&question, ctx.yes)? {
        println!("Cancelled.");
        return Ok(());
    }
    comments::delete(&ctx.client, &key, &args.id)?;
    if ctx.json {
        return print_json(&json!({ "key": key, "deleted": args.id }));
    }
    println!("Deleted comment {} from {key}", args.id);
    Ok(())
}

fn comment_url(ctx: &Ctx, key: &str, id: &str) -> String {
    format!("{}?focusedCommentId={id}", ctx.browse_url(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{Auth, Credentials, Source};
    use mockito::{Matcher, Mock, Server};

    fn ctx(server: &Server) -> Ctx {
        Ctx {
            client: Client::for_tests(&server.url()),
            creds: Credentials {
                auth: Auth::Bearer("t".into()),
                api: server.url(),
                site: "x.atlassian.net".into(),
                cloud_id: None,
                email: None,
                expiry: None,
                source: Source::Env(vec![]),
            },
            site: None,
            json: true,
            yes: false,
        }
    }

    fn internal() -> CommentAddArgs {
        CommentAddArgs {
            key: "A-1".into(),
            body: Some("Not for the customer.".into()),
            file: None,
            adf: false,
            internal: true,
        }
    }

    fn mock_project(server: &mut Server, kind: &str) {
        server
            .mock("GET", "/issue/A-1")
            .match_query(Matcher::UrlEncoded("fields".into(), "project".into()))
            .with_body(json!({"fields": {"project": {"projectTypeKey": kind}}}).to_string())
            .create();
    }

    fn mock_post(server: &mut Server) -> Mock {
        server
            .mock("POST", "/issue/A-1/comment")
            .match_body(Matcher::PartialJson(json!({
                "properties": [{"key": "sd.public.comment", "value": {"internal": true}}],
            })))
            .with_body(r#"{"id": "7"}"#)
    }

    #[test]
    fn an_internal_comment_posts_in_a_service_project() {
        let mut server = Server::new();
        mock_project(&mut server, "service_desk");
        let post = mock_post(&mut server).expect(1).create();
        add(&ctx(&server), internal()).unwrap();
        post.assert();
    }

    #[test]
    fn an_internal_comment_is_refused_unposted_elsewhere() {
        let mut server = Server::new();
        mock_project(&mut server, "software");
        let post = mock_post(&mut server).expect(0).create();
        let err = add(&ctx(&server), internal()).unwrap_err();
        assert_eq!(
            err.to_string(),
            "--internal needs a service project, but the project type of A-1 is software"
        );
        post.assert();
    }
}
