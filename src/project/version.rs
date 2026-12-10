use anyhow::Result;
use serde_json::Value;

use super::key;
use crate::api::projects;
use crate::cli::{ProjectArg, VersionCommand};
use crate::context::Ctx;
use crate::output::{print_json, table};

pub fn run(ctx: &Ctx, cmd: VersionCommand) -> Result<()> {
    match cmd {
        VersionCommand::List(args) => list(ctx, args),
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
