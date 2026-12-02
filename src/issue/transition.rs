use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

use super::fields::{self, AFFECTS_VERSIONS, COMPONENTS, FIX_VERSIONS, Field, RESOLUTION};
use crate::api::agile;
use crate::api::issues::{self, Transition, parse_key};
use crate::cli::TransitionArgs;
use crate::context::Ctx;
use crate::output::{print_json, table};

pub fn run(ctx: &Ctx, args: TransitionArgs) -> Result<()> {
    let key = parse_key(&args.key)?;
    let transitions = issues::transitions(&ctx.client, &key)?;
    let Some(status) = args.status.clone().filter(|_| !args.list) else {
        if ctx.json {
            return print_json(&transitions);
        }
        if transitions.is_empty() {
            println!("{key} has no transitions available.");
            return Ok(());
        }
        let rows: Vec<Vec<String>> = transitions
            .iter()
            .map(|t| vec![t.id.clone(), t.name.clone(), format!("→ {}", t.to)])
            .collect();
        println!("{}", table(&rows, ""));
        return Ok(());
    };
    let transition = issues::find_transition(&transitions, &status)?;
    let mut screen = screen(&key, transition, &args)?;
    if let Some(name) = &args.sprint {
        set_sprint(ctx, &key, transition, name, &mut screen)?;
    }
    // Required fields left unset still pass when the issue already holds a value for them.
    let unset = unset_required(transition, &screen);
    let wanted: Vec<&str> = std::iter::once("status")
        .chain(unset.iter().copied())
        .collect();
    let issue = issues::fetch(&ctx.client, &key, &wanted.join(","), "")?;
    check_required(transition, &unset, &issue["fields"])?;
    let before = issue["fields"]["status"]["name"]
        .as_str()
        .unwrap_or("?")
        .to_string();
    issues::transition(
        &ctx.client,
        &key,
        &transition.id,
        screen.fields,
        screen.update,
    )?;
    if ctx.json {
        return print_json(&json!({
            "key": key,
            "from": before,
            "to": transition.to,
            "transition": transition.name,
            "changed": screen.names,
        }));
    }
    if screen.names.is_empty() {
        println!("{key}: {before} → {}", transition.to);
    } else {
        let names = screen.names.join(", ");
        println!("{key}: {before} → {} ({names})", transition.to);
    }
    Ok(())
}

/// What a transition sets on its screen from the flags, as the API takes it, and the names of
/// the fields it touches.
#[derive(Debug, Default)]
struct Screen {
    fields: Map<String, Value>,
    update: Map<String, Value>,
    names: Vec<&'static str>,
}

/// The fields a transition sets from flags: the flag on a transition, and on `issue edit` where
/// it sets the field apart from one.
const FLAGS: [(&Field, &str, Option<&str>); 4] = [
    (&RESOLUTION, "--resolution", None),
    (&FIX_VERSIONS, "--fix-version", Some("--add-fix-version")),
    (
        &AFFECTS_VERSIONS,
        "--affects-version",
        Some("--add-affects-version"),
    ),
    (&COMPONENTS, "--component", Some("--add-component")),
];

/// The transition and edit flags that set field `id`, from [`FLAGS`].
fn flags(id: &str) -> Option<(&'static str, Option<&'static str>)> {
    FLAGS
        .iter()
        .find(|(field, ..)| field.id == id)
        .map(|(_, on_transition, on_edit)| (*on_transition, *on_edit))
}

/// The resolution and the versions and components to add, with names resolved against the
/// transition's screen. Versions and components are added, so the issue keeps its others.
fn screen(key: &str, transition: &Transition, args: &TransitionArgs) -> Result<Screen> {
    let mut screen = Screen::default();
    if let Some(name) = &args.resolution {
        let meta = on_screen(transition, &RESOLUTION)?;
        let value = fields::reference(meta, &RESOLUTION, name, &transition.name)?;
        screen.fields.insert(RESOLUTION.id.into(), value);
        screen.names.push(RESOLUTION.id);
    }
    for (field, names) in [
        (&FIX_VERSIONS, &args.fix_versions),
        (&AFFECTS_VERSIONS, &args.affects_versions),
        (&COMPONENTS, &args.components),
    ] {
        if names.is_empty() {
            continue;
        }
        let meta = on_screen(transition, field)?;
        let ops = fields::ops(meta, field, &fields::project(key), names, &[])?;
        screen.update.insert(field.id.into(), Value::Array(ops));
        screen.names.push(field.id);
    }
    Ok(screen)
}

/// Put issue `key` in sprint `name`, or in the backlog for `none`, through the transition's
/// screen. The Sprint field's ID differs between sites, so it is looked up first.
fn set_sprint(
    ctx: &Ctx,
    key: &str,
    transition: &Transition,
    name: &str,
    screen: &mut Screen,
) -> Result<()> {
    let id = agile::sprint_field(&ctx.client)?;
    if !transition.fields.contains_key(&id) {
        bail!(
            "{} has no Sprint field on its screen. Use issue edit --sprint instead.",
            transition.name
        );
    }
    let value = fields::sprint(key, name, |project| agile::sprints(&ctx.client, project))?;
    screen.fields.insert(id, value);
    screen.names.push("sprint");
    Ok(())
}

/// The metadata of `field` on the transition's screen. A field missing from it that `issue edit`
/// sets points there.
fn on_screen<'a>(transition: &'a Transition, field: &Field) -> Result<&'a Value> {
    transition.fields.get(field.id).with_context(|| {
        let edit = match flags(field.id) {
            Some((_, Some(flag))) => format!(" Use issue edit {flag} instead."),
            _ => String::new(),
        };
        format!(
            "{} has no {} field on its screen.{edit}",
            transition.name, field.name
        )
    })
}

/// IDs of the fields the transition's screen requires that the flags leave unset and that Jira
/// does not default.
fn unset_required<'a>(transition: &'a Transition, screen: &Screen) -> Vec<&'a str> {
    transition
        .fields
        .iter()
        .filter(|(id, meta)| {
            meta["required"] == true
                && meta["hasDefaultValue"] != true
                && !screen.fields.contains_key(*id)
                && !screen.update.contains_key(*id)
        })
        .map(|(id, _)| id.as_str())
        .collect()
}

/// Fail on each field of `unset` that `current`, the issue's fields, holds no value for, naming
/// the flag that sets it and the values it takes.
fn check_required(transition: &Transition, unset: &[&str], current: &Value) -> Result<()> {
    let missing: Vec<String> = unset
        .iter()
        .filter(|id| match &current[**id] {
            Value::Null => true,
            Value::Array(a) => a.is_empty(),
            Value::String(s) => s.trim().is_empty(),
            _ => false,
        })
        .map(|id| {
            let meta = &transition.fields[*id];
            let name = meta["name"].as_str().unwrap_or(*id);
            let sprint = meta["schema"]["custom"] == agile::SPRINT_TYPE;
            let flag = flags(id)
                .map(|(flag, _)| flag)
                .or(sprint.then_some("--sprint"));
            match flag {
                Some(flag) if meta["allowedValues"].is_array() => format!(
                    "{} requires {name}. Pass {flag} with one of: {}.",
                    transition.name,
                    fields::names(meta)
                ),
                Some(flag) => format!("{} requires {name}. Pass {flag}.", transition.name),
                None => format!(
                    "{} requires {name}, which jira-arriba cannot set.",
                    transition.name
                ),
            }
        })
        .collect();
    if !missing.is_empty() {
        bail!("{}", missing.join(" "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Client;
    use crate::credentials::{Auth, Credentials, Source};
    use mockito::{Matcher, Server, ServerGuard};

    fn ctx(server: &Server, json: bool) -> Ctx {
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
            json,
            yes: true,
        }
    }

    #[test]
    fn moves_the_issue_through_the_named_transition() {
        let mut server = Server::new();
        server
            .mock("GET", "/issue/A-1/transitions")
            .match_query(Matcher::Any)
            .with_body(r#"{"transitions": [{"id": "31", "name": "Close Issue", "to": {"name": "Closed"}}]}"#)
            .expect(2)
            .create();
        server
            .mock("GET", "/issue/A-1")
            .match_query(Matcher::UrlEncoded("fields".into(), "status".into()))
            .with_body(r#"{"fields": {"status": {"name": "Open"}}}"#)
            .create();
        let post = server
            .mock("POST", "/issue/A-1/transitions")
            .match_body(Matcher::Json(json!({"transition": {"id": "31"}})))
            .with_status(204)
            .create();
        let args = TransitionArgs {
            key: "a-1".into(),
            status: Some("closed".into()),
            list: false,
            resolution: None,
            fix_versions: vec![],
            affects_versions: vec![],
            components: vec![],
            sprint: None,
        };
        run(&ctx(&server, true), args).unwrap();
        post.assert();

        let listing = TransitionArgs {
            key: "A-1".into(),
            status: None,
            list: true,
            resolution: None,
            fix_versions: vec![],
            affects_versions: vec![],
            components: vec![],
            sprint: None,
        };
        run(&ctx(&server, false), listing).unwrap();
    }

    fn to(status: &str) -> TransitionArgs {
        TransitionArgs {
            key: "A-1".into(),
            status: Some(status.into()),
            list: false,
            resolution: None,
            fix_versions: vec![],
            affects_versions: vec![],
            components: vec![],
            sprint: None,
        }
    }

    /// A workflow whose Resolve Issue screen takes a resolution, versions, and a sprint, and whose
    /// Close Issue screen also requires a field no flag sets.
    fn workflow() -> ServerGuard {
        let mut server = Server::new();
        server
            .mock("GET", "/issue/A-1/transitions")
            .match_query(Matcher::UrlEncoded(
                "expand".into(),
                "transitions.fields".into(),
            ))
            .with_body(
                json!({"transitions": [
                    {"id": "5", "name": "Resolve Issue", "to": {"name": "Resolved"}, "fields": {
                        "resolution": {"required": true, "name": "Resolution",
                            "operations": ["set"], "allowedValues": [
                                {"id": "1", "name": "Fixed"}, {"id": "2", "name": "Won't Fix"}]},
                        "fixVersions": {"required": false, "name": "Fix versions",
                            "operations": ["set", "add", "remove"],
                            "allowedValues": [{"id": "100", "name": "1.0.0"}]},
                        "versions": {"required": false, "name": "Affects versions",
                            "operations": ["set", "add", "remove"],
                            "allowedValues": [{"id": "100", "name": "1.0.0"}]},
                        "assignee": {"required": false, "name": "Assignee", "operations": ["set"]},
                        "customfield_10020": {"required": false, "name": "Sprint",
                            "schema": {"custom": "com.pyxis.greenhopper.jira:gh-sprint"}}
                    }},
                    {"id": "2", "name": "Close Issue", "to": {"name": "Closed"}, "fields": {
                        "resolution": {"required": true, "name": "Resolution",
                            "allowedValues": [{"id": "1", "name": "Fixed"}]},
                        "customfield_1": {"required": true, "name": "Root cause"}
                    }}
                ]})
                .to_string(),
            )
            .create();
        server
    }

    #[test]
    fn sets_the_resolution_and_adds_versions_on_the_screen() {
        let mut server = workflow();
        server
            .mock("GET", "/issue/A-1")
            .match_query(Matcher::UrlEncoded("fields".into(), "status".into()))
            .with_body(r#"{"fields": {"status": {"name": "Open"}}}"#)
            .create();
        let post = server
            .mock("POST", "/issue/A-1/transitions")
            .match_body(Matcher::Json(json!({
                "transition": {"id": "5"},
                "fields": {"resolution": {"id": "1"}},
                "update": {
                    "fixVersions": [{"add": {"id": "100"}}],
                    "versions": [{"add": {"id": "100"}}]
                }
            })))
            .with_status(204)
            .create();
        let args = TransitionArgs {
            resolution: Some("fixed".into()),
            fix_versions: vec!["1.0.0".into()],
            affects_versions: vec!["1.0.0".into()],
            ..to("Resolved")
        };
        run(&ctx(&server, true), args).unwrap();
        post.assert();
    }

    #[test]
    fn a_required_field_without_a_value_fails_before_moving() {
        let mut server = workflow();
        server
            .mock("GET", "/issue/A-1")
            .match_query(Matcher::UrlEncoded(
                "fields".into(),
                "status,resolution".into(),
            ))
            .with_body(r#"{"fields": {"status": {"name": "Open"}, "resolution": null}}"#)
            .create();
        server
            .mock("GET", "/issue/A-1")
            .match_query(Matcher::UrlEncoded(
                "fields".into(),
                "status,resolution,customfield_1".into(),
            ))
            .with_body(
                r#"{"fields": {"status": {"name": "Resolved"},
                "resolution": {"name": "Fixed"}, "customfield_1": null}}"#,
            )
            .create();
        let post = server
            .mock("POST", "/issue/A-1/transitions")
            .expect(0)
            .create();
        assert_eq!(
            run(&ctx(&server, true), to("Resolved"))
                .unwrap_err()
                .to_string(),
            "Resolve Issue requires Resolution. Pass --resolution with one of: Fixed, Won't Fix."
        );
        // The resolution the issue holds satisfies the screen, but the custom field does not.
        assert_eq!(
            run(&ctx(&server, true), to("Closed"))
                .unwrap_err()
                .to_string(),
            "Close Issue requires Root cause, which jira-arriba cannot set."
        );
        post.assert();
    }

    #[test]
    fn unknown_names_and_fields_off_the_screen_fail_before_moving() {
        let mut server = workflow();
        let reads = server.mock("GET", "/issue/A-1").expect(0).create();
        let post = server
            .mock("POST", "/issue/A-1/transitions")
            .expect(0)
            .create();
        let fails = |args: TransitionArgs| run(&ctx(&server, true), args).unwrap_err().to_string();
        assert_eq!(
            fails(TransitionArgs {
                components: vec!["Launcher".into()],
                ..to("Resolved")
            }),
            "Resolve Issue has no Components field on its screen. \
             Use issue edit --add-component instead."
        );
        assert_eq!(
            fails(TransitionArgs {
                resolution: Some("Fixd".into()),
                ..to("Resolved")
            }),
            "Resolve Issue has no resolution Fixd. Available: Fixed, Won't Fix"
        );
        assert_eq!(
            fails(TransitionArgs {
                resolution: Some("Fixed".into()),
                fix_versions: vec!["2.0".into()],
                ..to("Resolved")
            }),
            "Project A has no fix version 2.0. Available: 1.0.0"
        );
        reads.assert();
        post.assert();
    }

    #[test]
    fn a_sprint_goes_on_the_screen_that_has_it() {
        let mut server = workflow();
        server
            .mock("GET", "/field")
            .with_body(
                r#"[{"id": "customfield_10020", "schema": {"custom": "com.pyxis.greenhopper.jira:gh-sprint"}}]"#,
            )
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board")
            .match_query(Matcher::UrlEncoded("projectKeyOrId".into(), "A".into()))
            .with_body(r#"{"isLast": true, "values": [{"id": 1, "type": "scrum"}]}"#)
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board/1/sprint")
            .match_query(Matcher::Any)
            .with_body(r#"{"isLast": true, "values": [{"id": 7, "name": "A Sprint 1"}]}"#)
            .create();
        server
            .mock("GET", "/issue/A-1")
            .match_query(Matcher::UrlEncoded("fields".into(), "status".into()))
            .with_body(r#"{"fields": {"status": {"name": "Open"}}}"#)
            .create();
        let post = server
            .mock("POST", "/issue/A-1/transitions")
            .match_body(Matcher::Json(json!({
                "transition": {"id": "5"},
                "fields": {"resolution": {"id": "1"}, "customfield_10020": 7}
            })))
            .with_status(204)
            .create();
        let resolve = TransitionArgs {
            resolution: Some("Fixed".into()),
            sprint: Some("A Sprint 1".into()),
            ..to("Resolved")
        };
        run(&ctx(&server, true), resolve).unwrap();
        post.assert();
        let close = TransitionArgs {
            sprint: Some("A Sprint 1".into()),
            ..to("Closed")
        };
        assert_eq!(
            run(&ctx(&server, true), close).unwrap_err().to_string(),
            "Close Issue has no Sprint field on its screen. Use issue edit --sprint instead."
        );
    }

    #[test]
    fn a_required_sprint_names_its_flag() {
        let mut fields = Map::new();
        fields.insert(
            "customfield_10020".into(),
            json!({"required": true, "name": "Sprint",
                   "schema": {"custom": "com.pyxis.greenhopper.jira:gh-sprint"}}),
        );
        let plan = Transition {
            id: "4".into(),
            name: "Plan".into(),
            to: "Planned".into(),
            fields,
        };
        assert_eq!(
            check_required(
                &plan,
                &["customfield_10020"],
                &json!({"customfield_10020": null})
            )
            .unwrap_err()
            .to_string(),
            "Plan requires Sprint. Pass --sprint."
        );
    }
}
