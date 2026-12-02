//! Field values given by name, checked against the values an edit or transition screen allows.

use anyhow::{Result, bail};
use serde_json::{Value, json};

/// A field set by the names of its values.
#[derive(Debug, PartialEq)]
pub struct Field {
    /// Jira's field ID.
    pub id: &'static str,
    /// Jira's name for the field.
    pub name: &'static str,
    /// What one value is called in messages.
    pub noun: &'static str,
}

pub const FIX_VERSIONS: Field = Field {
    id: "fixVersions",
    name: "Fix versions",
    noun: "fix version",
};

pub const AFFECTS_VERSIONS: Field = Field {
    id: "versions",
    name: "Affects versions",
    noun: "affects version",
};

pub const COMPONENTS: Field = Field {
    id: "components",
    name: "Components",
    noun: "component",
};

pub const RESOLUTION: Field = Field {
    id: "resolution",
    name: "Resolution",
    noun: "resolution",
};

/// The project of an issue key, as `Project PROJ`, for naming where values come from.
pub fn project(key: &str) -> String {
    let code = key.rsplit_once('-').map_or(key, |(p, _)| p);
    format!("Project {code}")
}

/// A reference to the value named `name` among those `meta` allows, matched exactly, then
/// ignoring case. Without `allowedValues` in `meta` the name is sent as is. `owner` names where
/// the values come from in errors, such as `Project PROJ`.
pub fn reference(meta: &Value, field: &Field, name: &str, owner: &str) -> Result<Value> {
    let name = name.trim();
    let Some(allowed) = meta["allowedValues"].as_array() else {
        return Ok(json!({ "name": name }));
    };
    let found = allowed.iter().find(|v| v["name"] == name).or_else(|| {
        allowed.iter().find(|v| {
            v["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
    });
    match found {
        Some(v) if v["id"].is_string() => Ok(json!({ "id": v["id"] })),
        Some(v) => Ok(json!({ "name": v["name"] })),
        None => bail!(
            "{owner} has no {} {name}. Available: {}",
            field.noun,
            names(meta)
        ),
    }
}

/// The names of the values `meta` allows, comma-separated, or `none`.
pub fn names(meta: &Value) -> String {
    let list: Vec<&str> = meta["allowedValues"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v["name"].as_str()).collect())
        .unwrap_or_default();
    if list.is_empty() {
        "none".into()
    } else {
        list.join(", ")
    }
}

/// `update` operations that add and then remove values of a multi-value field by name, each
/// checked against `meta` as [`reference`] does.
pub fn ops(
    meta: &Value,
    field: &Field,
    owner: &str,
    add: &[String],
    remove: &[String],
) -> Result<Vec<Value>> {
    let mut ops = Vec::new();
    for (op, names) in [("add", add), ("remove", remove)] {
        if names.is_empty() {
            continue;
        }
        // Jira lists the operations a screen takes; a missing list takes them all.
        if let Some(allowed) = meta["operations"].as_array()
            && !allowed.iter().any(|o| o == op)
        {
            bail!(
                "Jira does not allow {op} on {}",
                meta["name"].as_str().unwrap_or(field.name)
            );
        }
        for name in names {
            ops.push(json!({ op: reference(meta, field, name, owner)? }));
        }
    }
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions() -> Value {
        json!({
            "name": "Fix versions",
            "operations": ["set", "add", "remove"],
            "allowedValues": [
                {"id": "1", "name": "1.0.0"},
                {"id": "2", "name": "Beta"},
                {"id": "3", "name": "beta"}
            ]
        })
    }

    #[test]
    fn projects_come_from_keys() {
        assert_eq!(project("RL-17"), "Project RL");
        assert_eq!(project("D4T-1"), "Project D4T");
    }

    #[test]
    fn names_resolve_to_ids_exactly_then_ignoring_case() {
        let meta = versions();
        let r = |name| reference(&meta, &FIX_VERSIONS, name, "Project A").unwrap();
        assert_eq!(r(" 1.0.0 "), json!({"id": "1"}));
        assert_eq!(r("beta"), json!({"id": "3"}));
        assert_eq!(r("BETA"), json!({"id": "2"}));
        assert_eq!(
            reference(&meta, &FIX_VERSIONS, "2.0", "Project A")
                .unwrap_err()
                .to_string(),
            "Project A has no fix version 2.0. Available: 1.0.0, Beta, beta"
        );
    }

    #[test]
    fn names_pass_through_without_allowed_values() {
        let meta = json!({"name": "Components"});
        assert_eq!(
            reference(&meta, &COMPONENTS, "Core", "Project A").unwrap(),
            json!({"name": "Core"})
        );
        let empty = json!({"allowedValues": []});
        assert_eq!(
            reference(&empty, &COMPONENTS, "Core", "Project A")
                .unwrap_err()
                .to_string(),
            "Project A has no component Core. Available: none"
        );
    }

    #[test]
    fn ops_add_then_remove_where_the_screen_allows() {
        let meta = versions();
        let ops = ops(
            &meta,
            &FIX_VERSIONS,
            "Project A",
            &["1.0.0".into()],
            &["Beta".into()],
        )
        .unwrap();
        assert_eq!(
            ops,
            [json!({"add": {"id": "1"}}), json!({"remove": {"id": "2"}})]
        );
        let set_only = json!({"name": "Fix versions", "operations": ["set"]});
        assert_eq!(
            super::ops(
                &set_only,
                &FIX_VERSIONS,
                "Project A",
                &["1.0.0".into()],
                &[]
            )
            .unwrap_err()
            .to_string(),
            "Jira does not allow add on Fix versions"
        );
    }
}
