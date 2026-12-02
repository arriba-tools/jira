use anyhow::Result;
use serde_json::Value;

use crate::api::projects;
use crate::cli::{ProjectArg, ProjectCommand, ProjectListArgs};
use crate::context::Ctx;
use crate::output::{print_json, table};

pub fn run(ctx: &Ctx, cmd: ProjectCommand) -> Result<()> {
    match cmd {
        ProjectCommand::List(args) => list(ctx, args),
        ProjectCommand::Components(args) => components(ctx, args),
        ProjectCommand::Versions(args) => versions(ctx, args),
    }
}

fn list(ctx: &Ctx, args: ProjectListArgs) -> Result<()> {
    let limit = if args.all { None } else { Some(args.limit) };
    let projects = projects::list(&ctx.client, args.query.as_deref(), limit)?;
    if ctx.json {
        return print_json(&projects);
    }
    if projects.is_empty() {
        println!("No projects found.");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = projects
        .iter()
        .map(|p| {
            vec![
                p["key"].as_str().unwrap_or("").to_string(),
                p["projectTypeKey"].as_str().unwrap_or("").to_string(),
                p["name"].as_str().unwrap_or("").to_string(),
            ]
        })
        .collect();
    println!("{}", table(&rows, ""));
    Ok(())
}

/// A project key as Jira stores it.
fn key(args: &ProjectArg) -> String {
    args.project.trim().to_uppercase()
}

fn components(ctx: &Ctx, args: ProjectArg) -> Result<()> {
    let key = key(&args);
    let components = projects::components(&ctx.client, &key)?;
    if ctx.json {
        return print_json(&components);
    }
    if components.is_empty() {
        println!("Project {key} has no components.");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = components.iter().map(component_row).collect();
    println!("{}", table(&rows, ""));
    Ok(())
}

/// A component's name, lead, and the first line of its description.
fn component_row(c: &Value) -> Vec<String> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let description = c["description"].as_str().unwrap_or("");
    vec![
        text(&c["name"]),
        text(&c["lead"]["displayName"]),
        description.lines().next().unwrap_or("").trim().to_string(),
    ]
}

fn versions(ctx: &Ctx, args: ProjectArg) -> Result<()> {
    let key = key(&args);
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
    // An archived version may also be released; archived decides whether issues can take it.
    let status = if v["archived"] == true {
        "archived"
    } else if v["released"] == true {
        "released"
    } else {
        "unreleased"
    };
    vec![
        v["name"].as_str().unwrap_or("").to_string(),
        status.to_string(),
        v["releaseDate"].as_str().unwrap_or("").to_string(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn components_show_their_lead_and_the_first_line_of_their_description() {
        let row = component_row(&json!({
            "name": "Launcher",
            "lead": {"displayName": "Ada Lovelace"},
            "description": "Starts the app.\nAnd updates it."
        }));
        assert_eq!(row, ["Launcher", "Ada Lovelace", "Starts the app."]);
        assert_eq!(component_row(&json!({"name": "Core"})), ["Core", "", ""]);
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
