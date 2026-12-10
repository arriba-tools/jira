# jira-arriba

[![Build](https://github.com/arriba-tools/jira/actions/workflows/build.yml/badge.svg)](https://github.com/arriba-tools/jira/actions/workflows/build.yml)
[![Lint](https://github.com/arriba-tools/jira/actions/workflows/lint.yml/badge.svg)](https://github.com/arriba-tools/jira/actions/workflows/lint.yml)
[![codecov](https://codecov.io/gh/arriba-tools/jira/graph/badge.svg)](https://codecov.io/gh/arriba-tools/jira)

A Jira CLI for the chores [acli](https://developer.atlassian.com/cloud/acli/) doesn't cover:
downloading attachments, writing comments and descriptions in Markdown, reading them back as
Markdown, and JQL searches that page. It reuses acli's login, so there is nothing new to set up.

Every command takes `--json`, and every prompt has a flag that answers it, so scripts and coding
agents can drive the same workflows a person runs by hand.

## Install

Download a binary from the [releases](https://github.com/arriba-tools/jira/releases) and put
it on your `PATH`, or build it from source:

```
cargo install --git https://github.com/arriba-tools/jira
```

`jira-arriba upgrade` replaces the binary with the latest release, once it matches the digest GitHub
publishes for it and runs. It then restarts the notify watch that starts at login and exports the
installed skills again. `--check` only reports whether a newer release is out. Set `GH_TOKEN` to lift
GitHub's rate limit for anonymous calls.

## Use with Claude

`jira-arriba --skill` prints a guide written for coding agents: the commands, how bodies are
written in Markdown, and how to reuse the login for a raw API call. It always describes the
installed version.

Longer procedures ship as skills of their own, served through the flags of the
[Skillflag](https://github.com/osolmaz/skillflag) convention:

| Command | Prints |
|---------|--------|
| `jira-arriba --skill list` | Each skill's ID and summary, or with `--json` its version and digest too |
| `jira-arriba --skill show <ID>` | One skill's `SKILL.md` |
| `jira-arriba --skill export <ID>` | One skill's directory as a tar stream |

| Skill | Use |
|-------|-----|
| `jira-arriba` | The guide to the commands, which `--skill` alone prints |
| `fix-bug` | Fix a bug reported in a Jira issue with the user, from its description, comments, and attachments |

An agent reads a skill with `show`. To install one instead, unpack an export into the agent's
skills directory, or pipe it to a Skillflag installer:

```
mkdir -p ~/.claude/skills
jira-arriba --skill export fix-bug | tar -x -C ~/.claude/skills
```

An installed copy does not follow the binary. `jira-arriba upgrade` exports the skills under
`~/.claude/skills` again, and after any other upgrade, export them again yourself.

Add this line to `~/.claude/CLAUDE.md` so Claude Code reaches for `jira-arriba` when a task
touches Jira:

```
* Use `jira-arriba` when interacting with Jira, for issues, JQL search, transitions, attachments, and comments or descriptions written in Markdown. Run `jira-arriba --skill` for a guide to the commands.
```

## Authentication

The login comes from the environment when it is set, and from acli otherwise.

| Variables | Login |
|-----------|-------|
| `JIRA_API_TOKEN`, `JIRA_EMAIL`, `JIRA_SITE` | An [API token](https://id.atlassian.com/manage-profile/security/api-tokens), sent as basic auth to the site |
| `JIRA_ACCESS_TOKEN`, `JIRA_CLOUD_ID` | An OAuth token, sent through the Atlassian gateway; `JIRA_SITE` can stand in for the cloud ID |
| none | acli's current login, read from `~/.config/acli` and the platform keyring |

With acli, `jira-arriba auth login` opens the browser through `acli jira auth login --web`, offering
to install acli with Homebrew when it is missing, and an expired OAuth token is refreshed by running
`acli jira auth status`. Pass `--site` to pick one of
several acli logins. Reading the keyring uses `security` on macOS, `secret-tool` on Linux, and the
Windows credential store.

```
jira-arriba auth status
jira-arriba auth login
jira-arriba auth token --header     # Authorization: Bearer ..., for curl -H
```

## Usage

```
jira-arriba [options] <command>
```

Wherever a command takes an issue `KEY`, it also takes the issue's URL.

### Issues

| Command | Description |
|---------|-------------|
| `issue view <KEY>` | Show an issue with its description, comments, and attachments, rich text as Markdown |
| `issue search --jql <JQL>` | Search issues, `--limit` or `--all`, with `--fields` to pick columns |
| `issue create` | Create an issue from `--project`, `--type`, `--summary`, and a Markdown `--description` |
| `issue edit <KEY>` | Change the summary, description, type, assignee, labels, fix and affects versions, components, or sprint |
| `issue transition <KEY> --status <NAME>` | Move an issue, with a `--resolution`, or `--list` where it can go |
| `issue comment list <KEY>` | Print the comments as Markdown |
| `issue comment add <KEY> [BODY]` | Add a comment, from the argument, `--file`, or stdin |
| `issue comment edit <KEY> <ID> [BODY]` | Replace a comment |
| `issue comment delete <KEY> <ID>` | Delete a comment, after confirming |

`issue create` and `issue edit` also take `--from-json` with a file in the layout acli's
`--generate-json` prints, and flags override its fields.

`issue edit` adds and removes labels, fix versions, affects versions, and components with
`--add-label`, `--add-fix-version`, `--add-affects-version`, `--add-component`, and their `--remove-`
twins, each repeatable or comma-separated, and keeps the values it is not told to change. Versions
and components go by name, matched ignoring case against the ones the issue's project has, and a
name it lacks fails before any issue changes.

`issue transition` sets the fields the transition's screen takes: `--resolution` by name, and
`--fix-version`, `--affects-version`, and `--component` to add, each repeatable or comma-separated.
A field the screen lacks, a name it does not allow, or a required field with no value given and none
on the issue fails before the issue moves, naming the flag and the values it takes.

`--sprint` on `issue edit`, and on `issue transition` where the screen has the field, moves an issue
into an active or future sprint of its project's boards by name, or to the backlog with
`--sprint none`. It sets the Sprint field, whose ID it reads from the site's field list. Sprint
names come from the Jira Software API, which acli's OAuth login may lack the scopes for; a 401 or
403 from it says so, and a `JIRA_API_TOKEN` login reaches it.

### Attachments

| Command | Description |
|---------|-------------|
| `attachment list <KEY>` | List attachments, including ones the project's field configuration hides |
| `attachment download <KEY>` | Download them all to a folder, extracting zip files, `--name '*.log'` to pick some |
| `attachment upload <KEY> <FILE>...` | Attach files |
| `attachment delete <ID>...` | Delete attachments, after confirming |

Attachments are found in the issue's attachment field, in its changelog, and in the inline images
and links of its description and comments, so files still download when the Attachment field is
hidden or when they were only ever pasted into a comment. Downloads go to a `jira-arriba/KEY` folder
in the temp directory unless `-o` names one.

### Projects and ADF

| Command | Description |
|---------|-------------|
| `project list` | List projects, `--query` to filter by key or name |
| `project components <KEY>` | List a project's components with their leads |
| `project version list <KEY>` | List a project's versions with their status and release date |
| `project version create <KEY> <NAME>` | Create a version, with `--description`, `--start-date`, `--release-date`, and `--released` |
| `project version release <KEY> <NAME>` | Mark a version released, on `--date`, its release date, or today |
| `project sprints <KEY>` | List the active and future sprints of a project's boards, `--state closed` for past ones |
| `adf from-md [FILE] [--project KEY]` | Print Markdown as an ADF document, mentioning the project's users |
| `adf to-md [FILE]` | Print an ADF document, or an issue or comment holding one, as Markdown |

`project components`, `project version list`, and `project sprints` print the names that
`issue edit` and `issue transition` take for components, fix and affects versions, and the sprint.
Archived versions and closed sprints are listed when asked, though issues cannot take them. Sprints
come from the same Jira Software API as `--sprint`, with the same login caveat.

`project version create` adds a version that issues can then take as a fix or affects version.
Dates are written as `YYYY-MM-DD`, and `--released` releases the version once it exists. A name the
project already has, matched ignoring case as `issue edit` matches it, fails before anything
changes. Creating a version takes the Administer Projects permission.

`project version release` marks a version released on `--date`, or else on the release date it was
given, or else today, and `--released` dates a new version the same way. A name the project lacks,
or a version already released, fails before anything changes. Releasing also takes the Administer
Projects permission.

### Notifications

| Command | Description |
|---------|-------------|
| `notify watch` | Poll your issues and show a desktop notification for each assignment, status change, comment, or mention, until stopped |
| `notify watch --install` | Start the watch with the options given, now and at every login, on macOS and Linux |
| `notify watch --uninstall` | Stop the watch that starts at login, and stop starting it |

Jira has no notification feed in its API, so the watch polls JQL once a minute for issues you are
assigned, reported, or watch that changed since the last poll, then reads each one's newest changelog
entries and comments. Your own changes stay quiet. Pass `--reason mention` or any of `assigned`,
`status`, and `comment` to hear about some kinds only, `--jql` to watch a different set of issues,
and `--since 2h` to replay recent activity at start. `--once` polls one time and exits.

Notifications use `terminal-notifier` or `osascript` on macOS, `notify-send` on Linux, and a toast on
Windows, and clicking one opens the issue where the notifier supports it. `--install` registers a
LaunchAgent on macOS, logging to `~/Library/Logs/jira-arriba-notify-watch.log`, or a systemd user
service on Linux, logging to the journal.

Notifications carry the Jira icon. macOS takes a notification's icon from the app that sends it, so
the first notification builds a copy of terminal-notifier named jira-arriba under
`~/Library/Application Support/jira-arriba`, and macOS asks once to allow its notifications. Until
they are allowed, the notes come through terminal-notifier itself and the watch says where to allow
them. Linux and Windows read the icon from a PNG kept under `~/.local/share/jira-arriba` or
`%LOCALAPPDATA%\jira-arriba`. The icon comes from Atlassian's `@atlaskit/logo` package, and Jira is
a trademark of Atlassian.

Banners stay up for 11 seconds on Linux and toasts for 25 on Windows. macOS times its own banners,
so to keep them until dismissed set jira-arriba's alert style to Alerts under System Settings >
Notifications.

### Options

| Option | Description |
|--------|-------------|
| `--site <SITE>` | Jira site, as in `mysite.atlassian.net`, when acli has several logins |
| `--json` | Print machine-readable JSON |
| `-y`, `--yes` | Skip confirmation prompts |
| `--skill [<REQUEST> <ID>]` | Print a guide for AI agents, or the bundled skills with `list`, `show ID`, or `export ID` |
| `-h`, `--help` | Print help for any command |
| `-V`, `--version` | Print version information |

## Markdown and ADF

Jira stores rich text as Atlassian Document Format (ADF), and renders Markdown as literal
characters. Bodies given to `issue create`, `issue edit`, and `issue comment` are written in
Markdown and converted, and bodies that already are ADF JSON are sent as they are. Pass `--adf` to
insist on ADF.

| Markdown | ADF |
|----------|-----|
| Headings, paragraphs, hard breaks, rules | `heading`, `paragraph`, `hardBreak`, `rule` |
| `*em*`, `**strong**`, `~~strike~~`, `` `code` ``, links | marks |
| Fenced code with a language | `codeBlock` |
| Bullet, numbered, and `- [ ]` task lists, nested | `bulletList`, `orderedList`, `taskList` |
| Blockquotes | `blockquote` |
| `> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]` | `panel` |
| Tables | `table` |
| Images by URL | `mediaSingle` with external media |
| `@name`, `@email`, `@accountId`, `@[Full Name]` | `mention` |

A mention names a user by display name, email, or account ID, and `@me` is you. Bracket a name
with spaces, as in `@[Jane Doe]`. Only users who can see or be assigned the issue count, or any
issue in the project for `issue create`, and an edit of several issues mentions only users all of
them allow. When several users match, the one whose name or email is exactly the one given wins,
and otherwise the command fails and lists them. A name nobody matches stays plain text, with a
warning. Write `\@` or code for a literal `@`. `adf from-md` leaves mentions as text unless
`--project` names the project whose users they mention.

Reading back, dates, statuses, emoji, and attached media render as text, and the conversion
round-trips for everything in the table.

## Examples

Read a bug report, its comments, and its attachments:

```
jira-arriba issue view PROJ-123
jira-arriba attachment download PROJ-123 -o /tmp/PROJ-123
```

Find related issues and leave a comment written in Markdown:

```
jira-arriba issue search --jql 'project = PROJ AND text ~ "crash on start" AND key != PROJ-123'
jira-arriba issue comment add PROJ-123 - <<'EOF'
Fixed in `a1b2c3d`.

- The window check ran before the buffer was sized.
- Added a regression test.
EOF
```

Create a bug with a description from a file, then move it along:

```
jira-arriba issue create -p PROJ -t Bug -s "Crash on start" --description-file bug.md
jira-arriba issue transition PROJ-124 --status "In Progress"
```

Resolve it as fixed in a release, adding the component its screen lacks with an edit:

```
jira-arriba issue edit PROJ-124 --add-component Launcher
jira-arriba issue transition PROJ-124 --status Resolved --resolution Fixed --fix-version 1.0.0
```

Call the REST API yourself with the same login:

```
curl -H "$(jira-arriba auth token --header)" "https://api.atlassian.com/ex/jira/$CLOUD_ID/rest/api/3/myself"
```

Hear about mentions and new assignments while you work, replaying the last hour first, then keep
that watch running from every login:

```
jira-arriba notify watch --reason mention --reason assigned --since 1h
jira-arriba notify watch --reason mention --reason assigned --install
```

## Development

```
cargo build --release
cargo test
```

## License

MIT
