# jira-arriba

[![Build](https://github.com/arriba-tools/jira/actions/workflows/build.yml/badge.svg)](https://github.com/arriba-tools/jira/actions/workflows/build.yml)
[![Lint](https://github.com/arriba-tools/jira/actions/workflows/lint.yml/badge.svg)](https://github.com/arriba-tools/jira/actions/workflows/lint.yml)
[![codecov](https://codecov.io/gh/arriba-tools/jira/graph/badge.svg)](https://codecov.io/gh/arriba-tools/jira)

A Jira CLI for the chores [acli](https://developer.atlassian.com/cloud/acli/) doesn't cover:
attachments, comments and descriptions in Markdown, and JQL searches that page. It reuses acli's
login, so there is nothing new to set up.

```
jira-arriba issue view PROJ-123                               # read it as Markdown
jira-arriba attachment download PROJ-123                      # fetch its logs and screenshots
jira-arriba issue comment add PROJ-123 'Fixed in `a1b2c3d`.'  # answer in Markdown
```

- [Install](#install)
- [Commands](#commands)
  - Issues: [issue view](#issue-view), [issue search](#issue-search), [issue create](#issue-create),
    [issue edit](#issue-edit), [issue transition](#issue-transition), [issue comment](#issue-comment)
  - Files and text: [attachment](#attachment), [adf](#adf)
  - Projects: [project](#project), [project version](#project-version)
  - The rest: [inbox](#inbox), [notify watch](#notify-watch), [auth](#auth), [upgrade](#upgrade)
- [Options for every command](#options-for-every-command)
- [Markdown and ADF](#markdown-and-adf)
- [Use with Claude](#use-with-claude)

## Install

Download a binary from the [releases](https://github.com/arriba-tools/jira/releases) and put
it on your `PATH`, or build it from source:

```
cargo install --git https://github.com/arriba-tools/jira
```

Then check the login with `jira-arriba auth status`, or see [auth](#auth) to set one up.

## Commands

| Command | Does |
|---------|------|
| [`issue view`](#issue-view) | Shows an issue with its description, comments, and attachments |
| [`issue search`](#issue-search) | Searches issues with JQL |
| [`issue create`](#issue-create) | Creates an issue |
| [`issue edit`](#issue-edit) | Changes an issue's fields |
| [`issue transition`](#issue-transition) | Moves an issue to another status |
| [`issue comment`](#issue-comment) | Lists, adds, edits, and deletes comments |
| [`attachment`](#attachment) | Lists, downloads, uploads, and deletes attachments |
| [`adf`](#adf) | Converts between Markdown and Jira's own format |
| [`project`](#project) | Lists projects, components, and sprints |
| [`project version`](#project-version) | Lists, creates, and releases versions |
| [`inbox`](#inbox) | Lists your Jira notifications and marks them read |
| [`notify watch`](#notify-watch) | Shows desktop notifications for your issues |
| [`auth`](#auth) | Shows the login, logs in, or prints the token |
| [`upgrade`](#upgrade) | Installs the latest release |

Wherever a command takes an issue `KEY`, it also takes the issue's URL.

### issue view

```
jira-arriba issue view <KEY> [OPTIONS]
```

| Option | Does |
|--------|------|
| `-f`, `--fields <FIELDS>` | Shows these fields instead of the usual set, comma-separated |
| `--all` | Shows every field, custom fields included |

Rich text prints as Markdown.

### issue search

```
jira-arriba issue search --jql <JQL> [OPTIONS]
```

| Option | Does |
|--------|------|
| `-j`, `--jql <JQL>` | The query |
| `-f`, `--fields <FIELDS>` | The columns: `issuetype,status,assignee,summary` by default |
| `-l`, `--limit <N>` | Most issues to return, 50 by default |
| `--all` | Returns every match |

```
jira-arriba issue search --jql 'project = PROJ AND text ~ "crash on start"' --all
```

### issue create

```
jira-arriba issue create -p <PROJECT> -t <TYPE> -s <SUMMARY> [OPTIONS]
```

| Option | Sets |
|--------|------|
| `-p`, `--project <KEY>` | The project |
| `-t`, `--type <TYPE>` | The type, such as `Bug` or `Task` |
| `-s`, `--summary <TEXT>` | The summary |
| `-d`, `--description <TEXT>` | The description, in [Markdown](#markdown-and-adf) |
| `--description-file <FILE>` | The description, from a file |
| `-a`, `--assignee <WHO>` | The assignee, by email, account ID, or `@me` |
| `-l`, `--label <LABEL>` | A label. Can be repeated or comma-separated |
| `--parent <KEY>` | The parent, for sub-tasks and stories under an epic |
| `--from-json <FILE>` | Everything in a file laid out as acli's `--generate-json` prints. Other options override it |

```
jira-arriba issue create -p PROJ -t Bug -s "Crash on start" --description-file bug.md
```

### issue edit

```
jira-arriba issue edit <KEY> [OPTIONS]
```

| Option | Changes |
|--------|---------|
| `-s`, `--summary <TEXT>` | The summary |
| `-d`, `--description <TEXT>` | The description, or `--description-file <FILE>` |
| `-t`, `--type <TYPE>` | The type |
| `-a`, `--assignee <WHO>` | The assignee, or `none` to unassign |
| `--add-label`, `--remove-label` | Labels |
| `--add-fix-version`, `--remove-fix-version` | Fix versions |
| `--add-affects-version`, `--remove-affects-version` | Affects versions |
| `--add-component`, `--remove-component` | Components |
| `--sprint <NAME>` | The [sprint](#sprints), or `none` for the backlog |
| `--from-json <FILE>` | Everything in a file laid out as acli's `--generate-json` prints. Other options override it |

```
jira-arriba issue edit PROJ-124 --add-component Launcher --add-fix-version 1.0.0
```

- The `--add-` and `--remove-` options can be repeated or comma-separated. Other values stay.
- Versions and components go by name, ignoring case. One the project lacks fails before anything
  changes. [`project`](#project) lists the names.

### issue transition

```
jira-arriba issue transition <KEY> --status <NAME> [OPTIONS]
```

| Option | Does |
|--------|------|
| `-l`, `--list` | Lists where the issue can go |
| `-s`, `--status <NAME>` | The status or transition to move to, ignoring case |
| `--resolution <NAME>` | Sets the resolution, such as `Fixed` |
| `--fix-version <NAME>` | Adds a fix version. Can be repeated or comma-separated |
| `--affects-version <NAME>` | Adds an affects version, likewise |
| `--component <NAME>` | Adds a component, likewise |
| `--sprint <NAME>` | Moves it into a [sprint](#sprints), or `none` for the backlog |

```
jira-arriba issue transition PROJ-124 --status Resolved --resolution Fixed --fix-version 1.0.0
```

The transition's screen must have the field. These fail before the issue moves, and name the option
and the values it takes:

- a field the screen lacks. Set it with [`issue edit`](#issue-edit) first
- a name it does not allow
- a required field with no value

### issue comment

| Command | Does |
|---------|------|
| `issue comment list <KEY>` | Prints the comments as Markdown |
| `issue comment add <KEY> [BODY]` | Adds a comment |
| `issue comment edit <KEY> <ID> [BODY]` | Replaces a comment |
| `issue comment delete <KEY> <ID>` | Deletes a comment, after confirming |

The body is [Markdown](#markdown-and-adf), from the argument, `-F` or `--file <FILE>`, or stdin:

```
jira-arriba issue comment add PROJ-123 <<'END'
Fixed in `a1b2c3d`.

- The window check ran before the buffer was sized.
- Added a regression test.
END
```

| Option of `add` | Does |
|-----------------|------|
| `--internal` | Hides the comment from customers. Only service projects have internal comments, so it fails in others |

### attachment

| Command | Does |
|---------|------|
| `attachment list <KEY>` | Lists attachments |
| `attachment download <KEY>` | Downloads them all, and extracts zip files |
| `attachment upload <KEY> <FILE>...` | Attaches files |
| `attachment delete <ID>...` | Deletes attachments, after confirming |

| Option of `download` | Does |
|----------------------|------|
| `-o`, `--dir <DIR>` | Where to, a `jira-arriba/KEY` folder in the temp directory by default |
| `-n`, `--name <GLOB>` | Only files that match, such as `'*.log'`. Can be repeated |
| `--no-extract` | Leaves zip files as they are |

It also finds files the Attachment field hides, from the issue's history and from images and links in
its description and comments.

### adf

| Command | Does |
|---------|------|
| `adf from-md [FILE]` | Prints Markdown as an ADF document |
| `adf from-md --project <KEY> [FILE]` | Turns `@mentions` into mentions of that project's users too |
| `adf to-md [FILE]` | Prints an ADF document, or an issue or comment holding one, as Markdown |

### project

| Command | Does |
|---------|------|
| `project list` | Lists projects. Takes `-q` or `--query <TEXT>`, `-l` or `--limit <N>`, and `--all` |
| `project components <KEY>` | Lists components with their leads |
| `project sprints <KEY>` | Lists active and future sprints, or past ones with `--state closed` |

These print the names that `issue edit` and `issue transition` take.

#### Sprints

- Issues can move into active and future sprints only, by name.
- Sprint names come from the Jira Software API. acli's OAuth login may not reach it, and a 401 or 403
  says so. A `JIRA_API_TOKEN` [login](#auth) does.

### project version

| Command | Does |
|---------|------|
| `project version list <KEY>` | Lists versions with their status and release date |
| `project version create <KEY> <NAME>` | Creates a version |
| `project version release <KEY> <NAME>` | Marks a version released, on `--date <DATE>`, its release date, or today |

| Option of `create` | Sets |
|--------------------|------|
| `-d`, `--description <TEXT>` | The description |
| `--start-date <DATE>` | The day work starts |
| `--release-date <DATE>` | The day it is due out |
| `--released` | It is out already |

- Dates are written as `YYYY-MM-DD`.
- Creating and releasing take the Administer Projects permission.
- Creating a name the project has, or releasing one that is out, fails before anything changes.

### inbox

```
jira-arriba inbox list [--all]
jira-arriba inbox read <KEY>...
jira-arriba inbox read --all
```

| Command | Does |
|---------|------|
| `list` | Lists your unread notifications, newest first |
| `list --all` | Lists the read ones too |
| `read <KEY>...` | Marks the notifications about these issues read |
| `read --all` | Marks every notification read, after asking. `--yes` skips the question |

These are the notifications behind the bell in Jira, which groups the ones about an issue. Each group
is one row, and `(+3)` counts the older ones in it.

They come from an Atlassian API that has no public documentation, so a change on Atlassian's side can
break this command.

### notify watch

Shows a desktop notification for each assignment, status change, comment, or mention on your issues,
until stopped.

```
jira-arriba notify watch [OPTIONS]
```

| Option | Does |
|--------|------|
| `--reason <KIND>` | Only `assigned`, `status`, `comment`, or `mention`. Can be repeated |
| `--jql <JQL>` | Watches these issues, not the ones you are assigned, reported, or watch |
| `--since <SPAN>` | Also reports activity from this long before the start, such as `2h` |
| `--interval <SECS>` | Seconds between polls, 60 by default |
| `--once` | Polls once and exits |
| `--install` | Starts this watch now and at every login, on macOS and Linux |
| `--uninstall` | Stops the watch that starts at login |

```
jira-arriba notify watch --reason mention --reason assigned --since 1h
jira-arriba notify watch --reason mention --reason assigned --install
```

Your own changes stay quiet. Clicking a notification opens the issue, where the system supports it.

| | macOS | Linux | Windows |
|-|-------|-------|---------|
| Shown with | `terminal-notifier` or `osascript` | `notify-send` | A toast |
| Stays up for | Set by macOS | 11 s | 25 s |
| Started at login by | LaunchAgent | systemd user service | – |
| Log | `~/Library/Logs/jira-arriba-notify-watch.log` | The journal | – |

On macOS:

- The first notification asks to allow a copy of terminal-notifier named jira-arriba, kept in
  `~/Library/Application Support/jira-arriba`. It is what gives notifications the Jira icon.
- To keep notifications up until dismissed, set jira-arriba to Alerts in System Settings >
  Notifications.

The icon comes from Atlassian's `@atlaskit/logo` package. Jira is a trademark of Atlassian.

### auth

| Command | Does |
|---------|------|
| `auth status` | Shows the login in use |
| `auth login` | Logs in with the browser, through acli. Offers to install acli with Homebrew when it is missing |
| `auth login --email <EMAIL> --site <SITE> --token` | Logs in with an API token read from stdin |
| `auth token` | Prints the token, or with `--header` a header for `curl -H` |

The login comes from the first of these that is set:

| Variables | Login |
|-----------|-------|
| `JIRA_API_TOKEN`, `JIRA_EMAIL`, `JIRA_SITE` | An [API token](https://id.atlassian.com/manage-profile/security/api-tokens) |
| `JIRA_ACCESS_TOKEN`, `JIRA_CLOUD_ID` | An OAuth token. `JIRA_SITE` can stand in for the cloud ID |
| none | acli's login, from `~/.config/acli` and the system's keyring |

An expired acli login is refreshed. Call the REST API yourself with the same login:

```
curl -H "$(jira-arriba auth token --header)" "https://api.atlassian.com/ex/jira/$CLOUD_ID/rest/api/3/myself"
```

### upgrade

| Command | Does |
|---------|------|
| `upgrade` | Installs the latest release, checked against GitHub's digest |
| `upgrade --check` | Only says whether a newer release is out |

It also restarts the watch that starts at login, and exports installed skills again. Set `GH_TOKEN` to
lift GitHub's rate limit for anonymous calls.

## Options for every command

| Option | Does |
|--------|------|
| `--site <SITE>` | The Jira site, as in `mysite.atlassian.net`, when acli has several logins |
| `--json` | Prints JSON |
| `-y`, `--yes` | Skips confirmation prompts |

## Markdown and ADF

Jira stores rich text as Atlassian Document Format (ADF) and shows Markdown as plain characters. So
descriptions and comments are written in Markdown and converted. A body that already is ADF JSON is
sent as it is, and `--adf` insists on that.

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

Everything in the table converts back unchanged. Dates, statuses, emoji, and attached media read back
as text.

### Mentions

- `@me` is you. Bracket a name with spaces, as in `@[Jane Doe]`.
- Only users who can see or be assigned the issue count.
- When several users match, an exact name or email wins. Otherwise the command fails and lists them.
- A name nobody matches stays plain text, with a warning.
- Write `\@` for a literal `@`.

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

## Development

```
cargo build --release
cargo test
```

## License

MIT
