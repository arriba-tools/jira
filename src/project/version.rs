use anyhow::{Context, Result, bail};
use chrono::{Local, NaiveDate};
use serde_json::{Value, json};

use super::key;
use crate::api::{Client, projects};
use crate::cli::{ProjectArg, VersionCommand, VersionCreateArgs, VersionReleaseArgs};
use crate::context::Ctx;
use crate::output::{print_json, table};

pub fn run(ctx: &Ctx, cmd: VersionCommand) -> Result<()> {
    match cmd {
        VersionCommand::List(args) => list(ctx, args),
        VersionCommand::Create(args) => create(ctx, args),
        VersionCommand::Release(args) => release(ctx, args),
    }
}

pub fn list(ctx: &Ctx, args: ProjectArg) -> Result<()> {
    let key = key(&args.project);
    let versions = projects::versions(&ctx.client, &key)?;
    if ctx.json {
        return print_json(&versions);
    }
    if versions.is_empty() {
        println!("Project {key} has no versions.");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = versions.iter().map(version_row).collect();
    println!("{}", table(&rows, ""));
    Ok(())
}

/// A version's name, status, and release date.
fn version_row(v: &Value) -> Vec<String> {
    vec![
        v["name"].as_str().unwrap_or("").to_string(),
        version_status(v).to_string(),
        v["releaseDate"].as_str().unwrap_or("").to_string(),
    ]
}

/// Whether a version is archived, released, or unreleased.
fn version_status(v: &Value) -> &'static str {
    // An archived version may also be released; archived decides whether issues can take it.
    if v["archived"] == true {
        "archived"
    } else if v["released"] == true {
        "released"
    } else {
        "unreleased"
    }
}

/// The version in `versions` named `name`, matched exactly, then ignoring case, as issue edit and
/// transition match version names.
fn named<'a>(versions: &'a [Value], name: &str) -> Option<&'a Value> {
    fn trimmed(v: &Value) -> Option<&str> {
        v["name"].as_str().map(str::trim)
    }
    versions
        .iter()
        .find(|v| trimmed(v) == Some(name))
        .or_else(|| {
            versions
                .iter()
                .find(|v| trimmed(v).is_some_and(|n| n.eq_ignore_ascii_case(name)))
        })
}

fn create(ctx: &Ctx, args: VersionCreateArgs) -> Result<()> {
    let key = key(&args.project);
    let version = new_version(&ctx.client, &key, &args, Local::now().date_naive())?;
    if ctx.json {
        return print_json(&version);
    }
    println!("{}", summary("Created", &key, &version));
    Ok(())
}

/// Create the version `args` describe in project `key`, then release it when asked, dated `today`
/// unless `args` gives a release date. A name the project already has fails before anything
/// changes.
fn new_version(
    client: &Client,
    key: &str,
    args: &VersionCreateArgs,
    today: NaiveDate,
) -> Result<Value> {
    let name = args.name.trim();
    if name.is_empty() {
        bail!("The version name is empty");
    }
    if let (Some(start), Some(release)) = (args.start_date, args.release_date)
        && start > release
    {
        bail!("The start date {start} is after the release date {release}");
    }
    let versions = projects::versions(client, key)?;
    if let Some(taken) = named(&versions, name) {
        let taken = taken["name"].as_str().unwrap_or(name);
        bail!("Project {key} already has version {taken}");
    }
    let mut fields = json!({ "projectId": projects::id(client, key)?, "name": name });
    if let Some(description) = &args.description {
        fields["description"] = json!(description);
    }
    // Jira takes both dates as YYYY-MM-DD, which is how a date prints.
    if let Some(start) = args.start_date {
        fields["startDate"] = json!(start.to_string());
    }
    if let Some(release) = args.release_date {
        fields["releaseDate"] = json!(release.to_string());
    }
    let created = projects::create_version(client, &fields)?;
    if !args.released {
        return Ok(created);
    }
    release_version(client, &created, None, today)
        .with_context(|| format!("Created version {name} in {key}, but failed to release it"))
}

fn release(ctx: &Ctx, args: VersionReleaseArgs) -> Result<()> {
    let key = key(&args.project);
    let version = release_named(&ctx.client, &key, &args, Local::now().date_naive())?;
    if ctx.json {
        return print_json(&version);
    }
    println!("{}", summary("Released", &key, &version));
    Ok(())
}

/// Release the version of project `key` that `args` names. A version the project lacks, or one
/// already released, fails before anything changes.
fn release_named(
    client: &Client,
    key: &str,
    args: &VersionReleaseArgs,
    today: NaiveDate,
) -> Result<Value> {
    let name = args.name.trim();
    if name.is_empty() {
        bail!("The version name is empty");
    }
    let versions = projects::versions(client, key)?;
    let Some(version) = named(&versions, name) else {
        let unreleased: Vec<&str> = versions
            .iter()
            .filter(|v| version_status(v) == "unreleased")
            .filter_map(|v| v["name"].as_str())
            .collect();
        bail!(
            "Project {key} has no version {name}. Unreleased: {}",
            if unreleased.is_empty() {
                "none".into()
            } else {
                unreleased.join(", ")
            }
        );
    };
    if version["released"] == true {
        let found = version["name"].as_str().unwrap_or(name);
        bail!("Version {found} in {key} is already released");
    }
    release_version(client, version, args.date, today)
}

/// Mark `version` released on `day`, or else on its own release date, or else `today`.
fn release_version(
    client: &Client,
    version: &Value,
    day: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<Value> {
    let id = version["id"]
        .as_str()
        .context("Jira returned the version without an ID")?;
    // Jira takes the date as YYYY-MM-DD, which is how a date prints.
    let day = day
        .map(|d| d.to_string())
        .or_else(|| version["releaseDate"].as_str().map(str::to_string))
        .unwrap_or_else(|| today.to_string());
    projects::update_version(client, id, &json!({ "released": true, "releaseDate": day }))
}

/// A version after `done`, such as Created: its name, then its ID, status, dates, and
/// description's first line.
fn summary(done: &str, key: &str, v: &Value) -> String {
    let text = |field: &str| v[field].as_str().unwrap_or("").to_string();
    let description = text("description");
    let rows: Vec<Vec<String>> = [
        ("ID", text("id")),
        ("Status", version_status(v).to_string()),
        ("Start", text("startDate")),
        ("Release", text("releaseDate")),
        (
            "Description",
            description.lines().next().unwrap_or("").trim().to_string(),
        ),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(label, value)| vec![label.to_string(), value])
    .collect();
    format!(
        "{done} version {} in {key}\n{}",
        text("name"),
        table(&rows, "")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{Auth, Credentials, Source};
    use mockito::{Matcher, Server};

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

    fn version_args(name: &str) -> VersionCreateArgs {
        VersionCreateArgs {
            project: "a".into(),
            name: name.into(),
            description: None,
            start_date: None,
            release_date: None,
            released: false,
        }
    }

    fn day(text: &str) -> Option<NaiveDate> {
        Some(text.parse().unwrap())
    }

    fn today() -> NaiveDate {
        day("2026-12-10").unwrap()
    }

    fn release_args(name: &str, date: Option<NaiveDate>) -> VersionReleaseArgs {
        VersionReleaseArgs {
            project: "a".into(),
            name: name.into(),
            date,
        }
    }

    /// A project A with an undated version Beta, a version 1.1 due 2026-12-20, a released 0.9, and
    /// an archived 0.8.
    fn releasable(server: &mut Server) {
        server
            .mock("GET", "/project/A/versions")
            .with_body(
                r#"[{"id": "1", "name": "Beta", "released": false},
                    {"id": "2", "name": "1.1", "released": false, "releaseDate": "2026-12-20"},
                    {"id": "3", "name": "0.9", "released": true},
                    {"id": "4", "name": "0.8", "released": false, "archived": true}]"#,
            )
            .create();
    }

    /// A project A with the versions in `listed`, as Jira lists them.
    fn project_with(server: &mut Server, listed: &str) {
        server
            .mock("GET", "/project/A/versions")
            .with_body(listed)
            .create();
        server
            .mock("GET", "/project/A")
            .with_body(r#"{"id": "10000", "key": "A"}"#)
            .create();
    }

    #[test]
    fn a_version_is_created_by_project_id_with_its_dates() {
        let mut server = Server::new();
        project_with(&mut server, r#"[{"id": "1", "name": "1.0.0"}]"#);
        let post = server
            .mock("POST", "/version")
            .match_body(Matcher::Json(json!({
                "projectId": 10000,
                "name": "1.1.0",
                "description": "Next release",
                "startDate": "2026-12-01",
                "releaseDate": "2026-12-15"
            })))
            .with_status(201)
            .with_body(r#"{"id": "10042", "name": "1.1.0", "released": false}"#)
            .create();
        let put = server.mock("PUT", Matcher::Any).expect(0).create();
        let args = VersionCreateArgs {
            description: Some("Next release".into()),
            start_date: day("2026-12-01"),
            release_date: day("2026-12-15"),
            ..version_args(" 1.1.0 ")
        };
        create(&ctx(&server), args).unwrap();
        post.assert();
        put.assert();
    }

    #[test]
    fn released_marks_the_new_version_released_by_update() {
        let mut server = Server::new();
        project_with(&mut server, "[]");
        server
            .mock("POST", "/version")
            .match_body(Matcher::Json(json!({"projectId": 10000, "name": "2.0"})))
            .with_status(201)
            .with_body(r#"{"id": "10043", "name": "2.0", "released": false}"#)
            .create();
        let put = server
            .mock("PUT", "/version/10043")
            .match_body(Matcher::Json(
                json!({"released": true, "releaseDate": "2026-12-10"}),
            ))
            .with_body(r#"{"id": "10043", "name": "2.0", "released": true}"#)
            .create();
        let args = VersionCreateArgs {
            released: true,
            ..version_args("2.0")
        };
        let version = new_version(&Client::for_tests(&server.url()), "A", &args, today()).unwrap();
        assert_eq!(version_status(&version), "released");
        put.assert();
    }

    #[test]
    fn a_failed_release_says_the_version_was_created() {
        let mut server = Server::new();
        project_with(&mut server, "[]");
        server
            .mock("POST", "/version")
            .with_status(201)
            .with_body(r#"{"id": "10044", "name": "2.1"}"#)
            .create();
        server
            .mock("PUT", "/version/10044")
            .with_status(403)
            .create();
        let args = VersionCreateArgs {
            released: true,
            ..version_args("2.1")
        };
        let err = new_version(&Client::for_tests(&server.url()), "A", &args, today()).unwrap_err();
        assert_eq!(
            format!("{err:#}"),
            "Created version 2.1 in A, but failed to release it: Jira API 403 on PUT version/10044: \
             Forbidden"
        );
    }

    #[test]
    fn a_name_the_project_has_fails_ignoring_case_before_anything_changes() {
        let mut server = Server::new();
        project_with(
            &mut server,
            r#"[{"id": "1", "name": "1.0.0"}, {"id": "2", "name": "Beta", "archived": true}]"#,
        );
        let post = server.mock("POST", Matcher::Any).expect(0).create();
        let client = Client::for_tests(&server.url());
        let fail = |args: VersionCreateArgs| {
            new_version(&client, "A", &args, today())
                .unwrap_err()
                .to_string()
        };
        assert_eq!(
            fail(version_args(" BETA ")),
            "Project A already has version Beta"
        );
        assert_eq!(
            fail(version_args("1.0.0")),
            "Project A already has version 1.0.0"
        );
        assert_eq!(fail(version_args("  ")), "The version name is empty");
        let backwards = VersionCreateArgs {
            start_date: day("2026-12-15"),
            release_date: day("2026-12-01"),
            ..version_args("3.0")
        };
        assert_eq!(
            fail(backwards),
            "The start date 2026-12-15 is after the release date 2026-12-01"
        );
        post.assert();
    }

    #[test]
    fn a_release_is_dated_as_asked_or_as_planned_or_today() {
        let mut server = Server::new();
        releasable(&mut server);
        let mut put = |id: &str, date: &str| {
            server
                .mock("PUT", format!("/version/{id}").as_str())
                .match_body(Matcher::Json(
                    json!({"released": true, "releaseDate": date}),
                ))
                .with_body(json!({"id": id, "released": true, "releaseDate": date}).to_string())
                .create()
        };
        let undated = put("1", "2026-12-10");
        let planned = put("2", "2026-12-20");
        let asked = put("2", "2026-12-18");
        let client = Client::for_tests(&server.url());
        let release =
            |name: &str, date| release_named(&client, "A", &release_args(name, date), today());
        release(" beta ", None).unwrap();
        release("1.1", None).unwrap();
        let version = release("1.1", day("2026-12-18")).unwrap();
        assert_eq!(version["releaseDate"], "2026-12-18");
        undated.assert();
        planned.assert();
        asked.assert();
    }

    #[test]
    fn a_released_or_missing_version_fails_before_anything_changes() {
        let mut server = Server::new();
        releasable(&mut server);
        let put = server.mock("PUT", Matcher::Any).expect(0).create();
        let client = Client::for_tests(&server.url());
        let fail = |name: &str| {
            release_named(&client, "A", &release_args(name, None), today())
                .unwrap_err()
                .to_string()
        };
        assert_eq!(fail("0.9"), "Version 0.9 in A is already released");
        assert_eq!(
            fail("2.0"),
            "Project A has no version 2.0. Unreleased: Beta, 1.1"
        );
        assert_eq!(fail("  "), "The version name is empty");
        put.assert();
    }

    #[test]
    fn a_created_version_shows_what_it_was_given() {
        let shown = summary(
            "Created",
            "A",
            &json!({
                "id": "10042",
                "name": "1.1.0",
                "description": "Next release\nWith notes.",
                "released": false,
                "startDate": "2026-12-01",
                "releaseDate": "2026-12-15"
            }),
        );
        assert_eq!(
            shown,
            "Created version 1.1.0 in A\n\
             ID           10042\n\
             Status       unreleased\n\
             Start        2026-12-01\n\
             Release      2026-12-15\n\
             Description  Next release"
        );
        let bare = summary(
            "Created",
            "A",
            &json!({"id": "7", "name": "2.0", "released": true}),
        );
        assert_eq!(
            bare,
            "Created version 2.0 in A\nID      7\nStatus  released"
        );
    }

    #[test]
    fn versions_show_archived_over_released() {
        let row = |v| version_row(&v)[1..].join(" ");
        assert_eq!(
            row(json!({"released": false, "archived": false})),
            "unreleased "
        );
        assert_eq!(
            row(json!({"released": true, "releaseDate": "2026-11-20"})),
            "released 2026-11-20"
        );
        assert_eq!(
            row(json!({"released": true, "archived": true})),
            "archived "
        );
    }
}
