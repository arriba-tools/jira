use anyhow::{Result, bail};
use serde_json::{Map, Value, json};

use super::fields::{self, AFFECTS_VERSIONS, COMPONENTS, FIX_VERSIONS, Field};
use super::{body, load_spec, spec_description, spec_string, spec_strings};
use crate::api::agile;
use crate::api::issues::{self, parse_key};
use crate::api::users::{self, Scope};
use crate::cli::EditArgs;
use crate::context::Ctx;
use crate::output::print_json;

pub fn run(ctx: &Ctx, args: EditArgs) -> Result<()> {
    let spec = match &args.from_json {
        Some(path) => load_spec(path)?,
        None => Map::new(),
    };
    let keys: Vec<String> = match &args.key {
        Some(key) => vec![parse_key(key)?],
        None => spec_strings(&spec, "issues")
            .iter()
            .map(|k| parse_key(k))
            .collect::<Result<_>>()?,
    };
    if keys.is_empty() {
        bail!("Pass an issue key, or list issues in --from-json");
    }
    // One description goes to every issue, so it mentions only users each issue allows.
    let scopes: Vec<Scope> = keys.iter().map(|key| Scope::Issue(key)).collect();
    let description = if args.description.is_some() || args.description_file.is_some() {
        Some(body(
            &ctx.client,
            &scopes,
            args.description.as_deref(),
            args.description_file.as_deref(),
            args.adf,
            "description",
        )?)
    } else {
        spec_description(&ctx.client, &scopes, &spec, args.adf)?
    };
    let change = changes(&args, &spec, description, |who| {
        users::account_id(&ctx.client, who)
    })?;
    let sprint_field = match change.sprint {
        Some(_) => Some(agile::sprint_field(&ctx.client)?),
        None => None,
    };
    // Names resolve against each issue's edit screen, all before the first issue changes.
    let edits: Vec<(Map<String, Value>, Map<String, Value>)> = keys
        .iter()
        .map(|key| for_issue(ctx, key, &change, sprint_field.as_deref()))
        .collect::<Result<_>>()?;
    for (key, (fields, update)) in keys.iter().zip(edits) {
        issues::edit(&ctx.client, key, fields, update)?;
        if !ctx.json {
            println!("Updated {key}: {}", change.names.join(", "));
        }
    }
    if ctx.json {
        return print_json(&json!({ "updated": keys, "changed": change.names }));
    }
    Ok(())
}

/// What an edit sets, as the API takes it, and the names of the fields it touches.
#[derive(Debug, Default)]
struct Change {
    fields: Map<String, Value>,
    update: Map<String, Value>,
    /// Values added and removed by name, which resolve per issue.
    named: Vec<Named>,
    /// Sprint to move into by name, or `none`, which resolves per issue.
    sprint: Option<String>,
    names: Vec<&'static str>,
}

/// The fields and `update` operations for issue `key`: the shared change, with names resolved
/// against the issue's edit screen and its project's sprints. `sprint_field` is the Sprint
/// field's ID, when the change sets a sprint.
fn for_issue(
    ctx: &Ctx,
    key: &str,
    change: &Change,
    sprint_field: Option<&str>,
) -> Result<(Map<String, Value>, Map<String, Value>)> {
    let mut fields = change.fields.clone();
    let mut update = change.update.clone();
    if change.named.is_empty() && change.sprint.is_none() {
        return Ok((fields, update));
    }
    let meta = issues::edit_meta(&ctx.client, key)?;
    update.extend(named_ops(key, &meta, &change.named)?);
    if let (Some(name), Some(id)) = (&change.sprint, sprint_field) {
        if !meta.contains_key(id) {
            bail!("{key} has no Sprint field on its edit screen");
        }
        let value = fields::sprint(key, name, |project| agile::sprints(&ctx.client, project))?;
        fields.insert(id.into(), value);
    }
    Ok((fields, update))
}

/// Values of a multi-value field to add and remove, by name.
#[derive(Debug, PartialEq)]
struct Named {
    field: &'static Field,
    add: Vec<String>,
    remove: Vec<String>,
}

/// The `update` operations for `named`, with names resolved against the edit screen `meta` of
/// issue `key`.
fn named_ops(key: &str, meta: &Map<String, Value>, named: &[Named]) -> Result<Map<String, Value>> {
    let mut update = Map::new();
    for n in named {
        let Some(field) = meta.get(n.field.id) else {
            bail!("{key} has no {} field on its edit screen", n.field.name);
        };
        let ops = fields::ops(field, n.field, &fields::project(key), &n.add, &n.remove)?;
        update.insert(n.field.id.into(), Value::Array(ops));
    }
    Ok(update)
}

fn changes(
    args: &EditArgs,
    spec: &Map<String, Value>,
    description: Option<Value>,
    resolve: impl Fn(&str) -> Result<String>,
) -> Result<Change> {
    let mut change = Change::default();
    if let Some(summary) = args
        .summary
        .clone()
        .or_else(|| spec_string(spec, "summary"))
    {
        change.fields.insert("summary".into(), json!(summary));
        change.names.push("summary");
    }
    if let Some(description) = description {
        change.fields.insert("description".into(), description);
        change.names.push("description");
    }
    if let Some(kind) = args
        .issue_type
        .clone()
        .or_else(|| spec_string(spec, "type"))
    {
        change
            .fields
            .insert("issuetype".into(), json!({ "name": kind }));
        change.names.push("type");
    }
    if let Some(who) = args
        .assignee
        .clone()
        .or_else(|| spec_string(spec, "assignee"))
    {
        let value = match who.trim().to_lowercase().as_str() {
            "none" | "null" | "unassigned" => Value::Null,
            _ => json!({ "accountId": resolve(&who)? }),
        };
        change.fields.insert("assignee".into(), value);
        change.names.push("assignee");
    }
    let add = if args.add_label.is_empty() {
        spec_strings(spec, "labelsToAdd")
    } else {
        args.add_label.clone()
    };
    let remove = if args.remove_label.is_empty() {
        spec_strings(spec, "labelsToRemove")
    } else {
        args.remove_label.clone()
    };
    if !add.is_empty() || !remove.is_empty() {
        let ops: Vec<Value> = add
            .iter()
            .map(|l| json!({ "add": l }))
            .chain(remove.iter().map(|l| json!({ "remove": l })))
            .collect();
        change.update.insert("labels".into(), Value::Array(ops));
        change.names.push("labels");
    }
    for (field, add, remove) in [
        (
            &FIX_VERSIONS,
            &args.add_fix_version,
            &args.remove_fix_version,
        ),
        (
            &AFFECTS_VERSIONS,
            &args.add_affects_version,
            &args.remove_affects_version,
        ),
        (&COMPONENTS, &args.add_component, &args.remove_component),
    ] {
        if !add.is_empty() || !remove.is_empty() {
            change.named.push(Named {
                field,
                add: add.clone(),
                remove: remove.clone(),
            });
            change.names.push(field.id);
        }
    }
    if let Some(sprint) = &args.sprint {
        change.sprint = Some(sprint.clone());
        change.names.push("sprint");
    }
    if change.names.is_empty() {
        bail!(
            "Nothing to change. Pass --summary, --description, --type, --assignee, --sprint, or \
             a label, version, or component flag."
        );
    }
    Ok(change)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Client;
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
            yes: true,
        }
    }

    fn args() -> EditArgs {
        EditArgs {
            key: Some("A-1".into()),
            summary: None,
            description: None,
            description_file: None,
            assignee: None,
            issue_type: None,
            add_label: vec![],
            remove_label: vec![],
            add_fix_version: vec![],
            remove_fix_version: vec![],
            add_affects_version: vec![],
            remove_affects_version: vec![],
            add_component: vec![],
            remove_component: vec![],
            sprint: None,
            from_json: None,
            adf: false,
        }
    }

    fn resolve(who: &str) -> Result<String> {
        Ok(format!("id-of-{who}"))
    }

    #[test]
    fn flags_and_spec_build_fields_and_updates() {
        let spec: Map<String, Value> = serde_json::from_value(json!({
            "summary": "spec summary", "type": "Bug", "labelsToRemove": ["old"]
        }))
        .unwrap();
        let flags = EditArgs {
            summary: Some("flag summary".into()),
            assignee: Some("@me".into()),
            add_label: vec!["new".into()],
            ..args()
        };
        let change = changes(&flags, &spec, Some(json!({"type": "doc"})), resolve).unwrap();
        assert_eq!(change.fields["summary"], "flag summary");
        assert_eq!(change.fields["description"], json!({"type": "doc"}));
        assert_eq!(change.fields["issuetype"], json!({"name": "Bug"}));
        assert_eq!(change.fields["assignee"], json!({"accountId": "id-of-@me"}));
        assert_eq!(
            change.update["labels"],
            json!([{"add": "new"}, {"remove": "old"}])
        );
        assert_eq!(
            change.names,
            ["summary", "description", "type", "assignee", "labels"]
        );
    }

    #[test]
    fn none_unassigns_and_nothing_is_an_error() {
        let flags = EditArgs {
            assignee: Some("None".into()),
            ..args()
        };
        let change = changes(&flags, &Map::new(), None, resolve).unwrap();
        assert_eq!(change.fields["assignee"], Value::Null);
        assert!(changes(&args(), &Map::new(), None, resolve).is_err());
    }

    #[test]
    fn version_and_component_flags_are_named_for_each_issue() {
        let flags = EditArgs {
            add_fix_version: vec!["1.0.0".into()],
            remove_component: vec!["Old".into()],
            ..args()
        };
        let change = changes(&flags, &Map::new(), None, resolve).unwrap();
        assert!(change.update.is_empty());
        assert_eq!(
            change.named,
            [
                Named {
                    field: &FIX_VERSIONS,
                    add: vec!["1.0.0".into()],
                    remove: vec![],
                },
                Named {
                    field: &COMPONENTS,
                    add: vec![],
                    remove: vec!["Old".into()],
                },
            ]
        );
        assert_eq!(change.names, ["fixVersions", "components"]);
    }

    const EDITMETA: &str = r#"{"fields": {
        "fixVersions": {"name": "Fix versions", "operations": ["set", "add", "remove"],
            "allowedValues": [{"id": "100", "name": "1.0.0"}, {"id": "101", "name": "1.1.0"}]},
        "versions": {"name": "Affects versions", "operations": ["set", "add", "remove"],
            "allowedValues": [{"id": "100", "name": "1.0.0"}, {"id": "101", "name": "1.1.0"}]},
        "components": {"name": "Components", "operations": ["add", "set", "remove"],
            "allowedValues": [{"id": "200", "name": "Launcher"}]}
    }}"#;

    #[test]
    fn names_become_add_and_remove_operations_by_id() {
        let mut server = Server::new();
        server
            .mock("GET", "/issue/A-1/editmeta")
            .with_body(EDITMETA)
            .create();
        let put = server
            .mock("PUT", "/issue/A-1")
            .match_body(Matcher::Json(json!({"update": {
                "labels": [{"add": "x"}],
                "fixVersions": [{"add": {"id": "101"}}, {"remove": {"id": "100"}}],
                "versions": [{"add": {"id": "100"}}],
                "components": [{"add": {"id": "200"}}]
            }})))
            .with_status(204)
            .create();
        let flags = EditArgs {
            add_label: vec!["x".into()],
            add_fix_version: vec!["1.1.0".into()],
            remove_fix_version: vec!["1.0.0".into()],
            add_affects_version: vec!["1.0.0".into()],
            add_component: vec!["launcher".into()],
            ..args()
        };
        run(&ctx(&server), flags).unwrap();
        put.assert();
    }

    #[test]
    fn unknown_names_and_missing_fields_fail_before_any_change() {
        let mut server = Server::new();
        server
            .mock("GET", "/issue/A-1/editmeta")
            .with_body(EDITMETA)
            .create();
        server
            .mock("GET", "/issue/B-1/editmeta")
            .with_body(r#"{"fields": {"summary": {}}}"#)
            .create();
        let put = server.mock("PUT", Matcher::Any).expect(0).create();
        let unknown = EditArgs {
            add_component: vec!["Core".into()],
            ..args()
        };
        assert_eq!(
            run(&ctx(&server), unknown).unwrap_err().to_string(),
            "Project A has no component Core. Available: Launcher"
        );
        // A-1 could take the version, but B-1 cannot, so neither changes.
        let dir = tempfile::tempdir().unwrap();
        let spec = dir.path().join("edit.json");
        std::fs::write(&spec, r#"{"issues": ["A-1", "B-1"]}"#).unwrap();
        let both = EditArgs {
            key: None,
            add_fix_version: vec!["1.0.0".into()],
            from_json: Some(spec),
            ..args()
        };
        assert_eq!(
            run(&ctx(&server), both).unwrap_err().to_string(),
            "B-1 has no Fix versions field on its edit screen"
        );
        put.assert();
    }

    #[test]
    fn a_sprint_is_set_by_id_or_cleared_for_the_backlog() {
        let mut server = Server::new();
        server
            .mock("GET", "/field")
            .with_body(
                r#"[{"id": "customfield_10020", "schema": {"custom": "com.pyxis.greenhopper.jira:gh-sprint"}}]"#,
            )
            .create();
        server
            .mock("GET", "/issue/A-1/editmeta")
            .with_body(
                r#"{"fields": {"customfield_10020": {"name": "Sprint", "operations": ["set"]}}}"#,
            )
            .create();
        server
            .mock("GET", "/issue/B-1/editmeta")
            .with_body(r#"{"fields": {"summary": {}}}"#)
            .create();
        let boards = server
            .mock("GET", "/rest/agile/1.0/board")
            .match_query(Matcher::UrlEncoded("projectKeyOrId".into(), "A".into()))
            .with_body(r#"{"isLast": true, "values": [{"id": 1, "type": "scrum"}]}"#)
            .expect(1)
            .create();
        server
            .mock("GET", "/rest/agile/1.0/board/1/sprint")
            .match_query(Matcher::Any)
            .with_body(r#"{"isLast": true, "values": [{"id": 7, "name": "A Sprint 1"}]}"#)
            .create();
        let into = server
            .mock("PUT", "/issue/A-1")
            .match_body(Matcher::Json(json!({"fields": {"customfield_10020": 7}})))
            .with_status(204)
            .create();
        let out = server
            .mock("PUT", "/issue/A-1")
            .match_body(Matcher::Json(
                json!({"fields": {"customfield_10020": null}}),
            ))
            .with_status(204)
            .create();
        let sprint = |key: &str, name: &str| EditArgs {
            key: Some(key.into()),
            sprint: Some(name.into()),
            ..args()
        };
        run(&ctx(&server), sprint("A-1", "a sprint 1")).unwrap();
        // The backlog needs no sprint listing.
        run(&ctx(&server), sprint("A-1", "none")).unwrap();
        assert_eq!(
            run(&ctx(&server), sprint("B-1", "A Sprint 1"))
                .unwrap_err()
                .to_string(),
            "B-1 has no Sprint field on its edit screen"
        );
        into.assert();
        out.assert();
        boards.assert();
    }
}
