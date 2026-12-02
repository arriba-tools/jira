use anyhow::Result;
use serde_json::Value;

use crate::api::{agile, projects};
use crate::cli::{ProjectArg, ProjectCommand, ProjectListArgs, SprintState, SprintsArgs};
use crate::context::Ctx;
use crate::output::{date, print_json, table};

pub fn run(ctx: &Ctx, cmd: ProjectCommand) -> Result<()> {
    match cmd {
        ProjectCommand::List(args) => list(ctx, args),
        ProjectCommand::Components(args) => components(ctx, args),
        ProjectCommand::Versions(args) => versions(ctx, args),
        ProjectCommand::Sprints(args) => sprints(ctx, args),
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
fn key(project: &str) -> String {
    project.trim().to_uppercase()
}

fn components(ctx: &Ctx, args: ProjectArg) -> Result<()> {
    let key = key(&args.project);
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

fn sprints(ctx: &Ctx, args: SprintsArgs) -> Result<()> {
    let key = key(&args.project);
    let states = states(&args.state);
    let sprints = agile::list(&ctx.client, &key, &states.join(","))?;
    if ctx.json {
        return print_json(&sprints);
    }
    if sprints.is_empty() {
        println!("Project {key} has no {} sprints.", either(&states));
        return Ok(());
    }
    let rows: Vec<Vec<String>> = sprints.iter().map(sprint_row).collect();
    println!("{}", table(&rows, ""));
    Ok(())
}

/// The Agile API's names for the states asked for, each once, or active and future by default.
fn states(asked: &[SprintState]) -> Vec<&'static str> {
    let asked = if asked.is_empty() {
        &[SprintState::Active, SprintState::Future][..]
    } else {
        asked
    };
    let mut names = Vec::new();
    for state in asked {
        let name = match state {
            SprintState::Active => "active",
            SprintState::Future => "future",
            SprintState::Closed => "closed",
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Words joined as alternatives, as in `a`, `a or b`, or `a, b, or c`.
fn either(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_string(),
        [a, b] => format!("{a} or {b}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
    }
}

/// A sprint's name, state, and start and end in local time.
fn sprint_row(s: &Value) -> Vec<String> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    vec![
        text(&s["name"]),
        text(&s["state"]),
        s["startDate"].as_str().map(date).unwrap_or_default(),
        s["endDate"].as_str().map(date).unwrap_or_default(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sprint_states_default_to_active_and_future_each_once() {
        use SprintState::*;
        assert_eq!(states(&[]), ["active", "future"]);
        assert_eq!(states(&[Closed, Active, Closed]), ["closed", "active"]);
        assert_eq!(either(&states(&[])), "active or future");
        assert_eq!(either(&["closed"]), "closed");
        assert_eq!(
            either(&states(&[Active, Future, Closed])),
            "active, future, or closed"
        );
    }

    #[test]
    fn sprints_show_their_state_and_dates() {
        let row = sprint_row(&json!({"name": "A Sprint 5", "state": "future"}));
        assert_eq!(row, ["A Sprint 5", "future", "", ""]);
        let row = sprint_row(&json!({
            "name": "A Sprint 4",
            "state": "active",
            "startDate": "2026-11-20T15:00:00.000Z",
            "endDate": "2026-12-04T15:00:00.000Z"
        }));
        assert_eq!(row[..2], ["A Sprint 4", "active"]);
        assert_eq!(row[2], date("2026-11-20T15:00:00.000Z"));
        assert_ne!(row[2], "2026-11-20T15:00:00.000Z");
    }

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
