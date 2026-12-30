---
name: jira-arriba
description: Read, search, create, edit, transition, and comment on Jira issues, download or upload their attachments, and create and release project versions, with the jira-arriba CLI, writing rich text in Markdown. Use for any Jira issue, comment, attachment, or version task.
---

# jira-arriba

`jira-arriba` is a Jira CLI that takes Markdown wherever Jira wants rich text and converts it to
ADF, so comments and descriptions are never written as JSON by hand. This guide is written for AI
agents and describes the version that printed it.

## Login

```bash
jira-arriba auth status
```

It exits 1 when no login works. Then tell the user to run `jira-arriba auth login`, which signs in
through acli in the browser and offers to install acli when it is missing, and stop.
`JIRA_API_TOKEN`, `JIRA_EMAIL`, and `JIRA_SITE` in the environment work without acli.

## Conventions

- Every `KEY` argument also accepts the issue's URL, so pass
  `https://x.atlassian.net/browse/PROJ-123` as is.
- Add `--json` to any command whose output you need to parse.
- Nothing waits on a prompt. Without a terminal, `issue comment delete` and `attachment delete`
  fail until you pass `--yes`.
- A comment body is an argument, a file with `--file`, or stdin when the argument is `-` or left
  out.
- Pass `--site mysite.atlassian.net` when acli holds logins for several sites.

## View an Issue

Summary, status, people, dates, labels, description, comments, and attachments, with rich text as
Markdown:

```bash
jira-arriba issue view PROJ-123
jira-arriba issue view PROJ-123 --json
jira-arriba issue view PROJ-123 --fields summary,status,priority,components
jira-arriba issue view PROJ-123 --all      # every field, custom ones included
```

With `--json` the issue is as Jira returns it, so its rich text is ADF. `adf to-md` turns that
back into Markdown.

## Search with JQL

```bash
jira-arriba issue search --jql 'text ~ "search terms" AND key != PROJ-123' --json
jira-arriba issue search --jql 'component = "my-component" AND status != Closed' --fields summary,status --limit 20
jira-arriba issue search --jql 'project = PROJ AND resolved >= -30d' --all
```

The key is always the first column, so `--fields` names the others. Without `--all`, a search
returns 50 issues at most.

Jira tokenizes hyphenated IDs such as CVEs badly in the `text` field, so search those with
`summary ~ "CVE-2024-1234"`.

## Comments

Bodies are Markdown. Headings, lists, task lists, tables, code blocks, links, and `> [!NOTE]`
style alerts all convert to ADF.

`@name`, `@email`, `@accountId`, and `@[Full Name]` mention a user who can see or be assigned the
issue, and Jira notifies them. `@me` is you. Of several users a name matches, the one whose name
or email is exactly that name wins. Without one, the command fails with their names and emails, so
retry with the email. A name nobody matches stays plain text with a warning. Write `\@` or code for
a literal `@`.

```bash
jira-arriba issue comment list PROJ-123
jira-arriba issue comment add PROJ-123 "Fixed in commit abc123, see the PR for details."
jira-arriba issue comment add PROJ-123 "@[Jane Doe] can you confirm the fix on staging?"
jira-arriba issue comment add PROJ-123 --file comment.md
jira-arriba issue comment add PROJ-123 <<'MD'
## Root cause

The cache was keyed by path, so a renamed file kept its stale entry.

- Fixed in `src/cache.rs`
- Covered by `cache_follows_renames`
MD
jira-arriba issue comment add PROJ-123 --internal "The customer's license expired."
jira-arriba issue comment edit PROJ-123 10001 --file comment.md
jira-arriba issue comment delete PROJ-123 10001 --yes
```

Comment IDs come from `issue comment list --json` or `issue view --json`.

In a service project, customers see a comment unless `--internal` hides it. In any other project
`--internal` fails without posting.

## Transition an Issue

List where the issue can go, then move it. Status names match ignoring case.

```bash
jira-arriba issue transition PROJ-123 --list
jira-arriba issue transition PROJ-123 --status "In Progress"
jira-arriba issue transition PROJ-123 --status Resolved --resolution Fixed
jira-arriba issue transition PROJ-123 --status Resolved --resolution Fixed --fix-version 1.0.0
```

`--resolution`, `--fix-version`, `--affects-version`, `--component`, and `--sprint` set fields on
the transition's screen, by name and ignoring case. Versions and components are added, so the issue
keeps its others. A transition whose screen requires a field the issue lacks fails before moving,
naming the flag and the values it takes, so read the error and run it again with the flag. A field
the screen lacks fails too: set versions, components, and the sprint with `issue edit` instead.

## Create an Issue

```bash
jira-arriba issue create --project PROJ --type Bug --summary "Crash on start" \
  --description-file description.md --assignee @me --label bug --label triage
```

`--description` takes inline Markdown, `--parent` makes a sub-task or places a story under an epic,
and `--from-json` reads a file in acli's `--generate-json` layout with flags overriding its fields.

## Edit an Issue

```bash
jira-arriba issue edit PROJ-123 --summary "Updated summary"
jira-arriba issue edit PROJ-123 --description-file description.md
jira-arriba issue edit PROJ-123 --assignee @me --add-label needs-review --remove-label triage
jira-arriba issue edit PROJ-123 --assignee none     # unassign
jira-arriba issue edit PROJ-123 --add-fix-version 1.0.0 --add-component Launcher
jira-arriba issue edit PROJ-123 --remove-fix-version 0.9.0,0.9.1 --remove-component Legacy
jira-arriba issue edit PROJ-123 --add-affects-version 0.9.1 --remove-affects-version 0.9.0
jira-arriba issue edit PROJ-123 --sprint "PROJ Sprint 4"
jira-arriba issue edit PROJ-123 --sprint none      # back to the backlog
```

Labels, fix and affects versions, and components are added and removed, so values not named stay.
Versions and components go by name, matched ignoring case. A name the project lacks fails with the
names it has, and nothing changes. `project version list PROJ` and `project components PROJ` list
them.

`--sprint` takes the name of an active or future sprint on the project's boards, which
`project sprints PROJ` lists. Sprints are found through the Jira Software API, which acli's OAuth
login may lack the scopes for. When the error says that API refused the login with HTTP 401 or 403,
tell the user, who can log in with an API token through `JIRA_API_TOKEN`, `JIRA_EMAIL`, and
`JIRA_SITE`. `--sprint none` needs no sprint lookup.

## Attachments

Attachments are found in the issue's attachment field, its changelog, and the inline images and
links of the description and comments, so pasted screenshots download even when the Attachment
field is hidden. Zip files are extracted into sibling folders.

```bash
jira-arriba attachment list PROJ-123
jira-arriba attachment download PROJ-123 --dir ./PROJ-123
jira-arriba attachment download PROJ-123 --name '*.log' --name '*.txt' --no-extract
jira-arriba attachment upload PROJ-123 crash.log screenshot.png
jira-arriba attachment delete 10042 --yes
```

Without `--dir`, downloads go to a `jira-arriba/PROJ-123` folder in the temp directory, and the
command prints the path. With `--json`, `attachment download` prints `dir` and `files`, each file
with its `id`, `name`, `path`, `size`, and `extracted_to`, the folder its zip was extracted into.

## Projects

```bash
jira-arriba project list
jira-arriba project list --query platform
jira-arriba project components PROJ
jira-arriba project version list PROJ
jira-arriba project version create PROJ 1.2.0
jira-arriba project version create PROJ 1.2.0 --description "Spring release" \
  --start-date 2026-12-01 --release-date 2026-12-15
jira-arriba project version release PROJ 1.2.0
jira-arriba project version release PROJ 1.2.0 --date 2026-12-15
jira-arriba project sprints PROJ
jira-arriba project sprints PROJ --state closed
```

`project components`, `project version list`, and `project sprints` print the names `issue edit`
and `issue transition` take. Versions show as released, unreleased, or archived, and issues cannot
take archived ones. Sprints are the active and future ones by default, the ones `--sprint` takes,
and need the same login as `--sprint`.

`project version create` makes a version that `--fix-version` and `--add-fix-version` can then
take. Dates are `YYYY-MM-DD`, and `--released` releases it right away. A name the project already
has, in any case, fails with that name and creates nothing, so check `project version list PROJ`
first when unsure. Creating a version takes the Administer Projects permission. With `--json` it
prints the version as Jira returns it, with its `id`.

`project version release` marks a version released on `--date`, or else on the release date it was
given, or else today, and `--released` dates a new version the same way. A name the project lacks
fails with its unreleased versions, and a version already released fails, both before anything
changes. It takes the same permission as creating one.

## ADF and Raw API Calls

Convert Markdown to ADF, or ADF JSON from the API back to Markdown. `from-md` leaves mentions as
text unless `--project` names the project whose users they mention:

```bash
jira-arriba adf from-md comment.md
jira-arriba adf from-md comment.md --project PROJ
jira-arriba adf to-md issue.json
```

For a REST call jira-arriba has no command for, reuse its login. The acli login is OAuth, which
Atlassian only accepts through its gateway with the site's cloud ID, and `@<(...)` keeps the header
out of the process list:

```bash
CLOUD_ID=$(jira-arriba auth status --json | jq -r .cloudId)
curl -sS -H @<(jira-arriba auth token --header) \
  "https://api.atlassian.com/ex/jira/$CLOUD_ID/rest/api/3/myself"
```

With a `JIRA_API_TOKEN` login the header is basic auth and the base is `https://<site>/rest/api/3`.

## Notifications

The user's own notifications, the ones behind the bell in Jira:

```bash
jira-arriba inbox list --json              # unread; add --all for the read ones too
jira-arriba inbox read PROJ-123 PROJ-124
```

Mark notifications read only when the user asks. `inbox read --all` marks every one and fails without
`--yes`.

`jira-arriba notify watch` polls your issues and raises a desktop notification for each assignment,
status change, comment, or mention. It runs until stopped, so it is not a way to wait on an issue.
`--install` keeps it running from login, `--uninstall` stops it, and `--once --since 2h` replays
recent activity and exits.

## Upgrade

`jira-arriba upgrade --check` reports whether a newer release is out. `jira-arriba upgrade` installs
it in place, restarts the notify watch, and exports the installed skills again. Run it only when the
user asks.

## Skills

This guide is the skill `jira-arriba`. Longer procedures are skills of their own, so read one only
when the user asks for that task.

| Task | Command |
|------|---------|
| Fix a bug reported in a Jira issue with the user | `jira-arriba --skill show fix-bug` |
| List the bundled skills | `jira-arriba --skill list` |
| Write a skill as a tar stream, for a skill installer | `jira-arriba --skill export jira-arriba` |

Run `jira-arriba <command> --help` for every option.
