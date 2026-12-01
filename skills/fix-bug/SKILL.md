---
name: fix-bug
description: Fix a bug reported in a Jira issue with the user, by reading the issue, its comments, and its attachments, finding related issues and commits, proposing a fix, and after approval implementing it and updating the issue. Use when the user asks to fix a Jira bug or names a Jira issue to fix.
---

# Fix Bug

Read a Jira bug report, find its cause in the current repository, and fix it with the user's
approval.

The examples use `PROJ-123` and a few sample search terms. Put the issue the user named and the
real terms in their place. Every `KEY` argument also takes the issue's URL, so pass a URL as is.
`jira-arriba --skill` prints the guide to the commands.

Do not change code, comment on the issue, or transition it without the user's approval.

## Step 1: Check the Login

```bash
jira-arriba auth status
```

When it exits 1, tell the user to run `jira-arriba auth login` and stop.

## Step 2: Read the Issue

```bash
jira-arriba issue view PROJ-123
```

The output has the key, summary, status, priority, components, labels, description, comments, and
attachment list, with rich text as Markdown. Read the comments as closely as the description, since
they often hold the steps to reproduce or a narrower diagnosis.

## Step 3: Download the Attachments

```bash
jira-arriba attachment download PROJ-123 --json
```

It downloads the attachments and the inline media of the description and comments, and extracts
zip files into sibling folders. The output has `dir`, the folder, and `files`, each with its
`name`, `path`, `size`, and `extracted_to`. `files` is empty when the issue has none.

Read the screenshots, the logs, and the extracted archives for what the description leaves out.

## Step 4: Find Similar Issues

Take the key terms from the summary and description, and search by text, by component, and among
recently resolved issues:

```bash
jira-arriba issue search --jql 'text ~ "crash on start" AND key != PROJ-123' --fields summary,status,resolutiondate
jira-arriba issue search --jql 'component = "my-component" AND key != PROJ-123' --fields summary,status,resolutiondate
jira-arriba issue search --jql 'text ~ "crash on start" AND status in (Resolved, Done, Closed) AND resolved >= -30d' --fields summary,status,resolutiondate
```

Show what was found, and note any pattern the issues share:

```
📋 Similar Issues Found:

Open/In Progress:
- <key>: <summary> (<status>)

Recently Resolved:
- <key>: <summary> (Resolved <date>)
```

## Step 5: Check the Git History

Search the commit history for the issue's key, the keys of the similar issues, and the key terms:

```bash
git log --all --grep="PROJ-123" --oneline
git log --all --grep="PROJ-101" --oneline
git log --all --grep="crash on start" --oneline
```

Read the relevant commits with `git show <hash>`, or a file's history with `git log -p -- <path>`.
Look for the fix pattern:

- Which files did similar bug fixes change?
- What was the approach, such as adding a missing prop or changing the order of state updates?
- Did several files change in the same way?
- Did an earlier fix miss the file this bug is in?

Show the findings:

```
📜 Git History:

Related commits:
- <hash>: <message> (fixed <similar-issue-key>)

Fix pattern observed:
<what the fix did and how>

Files changed in similar fixes:
- <file>
- <file> (current bug file, was it missed?)
```

## Step 6: Analyze the Bug

Work out what the bug is from the description, the comments, the attachments, the similar issues,
and the git history. Look for:

- Error messages and stack traces
- Steps to reproduce
- Expected and actual behavior
- Files and components the issue names

When the description is unclear, ask the user rather than guess.

## Step 7: Search the Codebase

Find the code the bug names, and read it until the current behavior is clear. When the git history
showed a fix pattern, check which other files have the same shape, and whether each one already
has the fix.

When the relevant code can't be found, tell the user and ask for guidance.

## Step 8: Propose a Fix

Explain what the issue is and what causes it. Name the similar issues and the commits that informed
the approach, and say so plainly when an earlier fix missed this file. Propose specific code
changes, as small and targeted as the bug allows. List any other files that need the same fix.

Then ask the user to choose:

1. **Implement the fix** (recommended)
2. **Just explain the issue**
3. **Search for more information first**

Ask with your question tool, such as AskUserQuestion, when you have one.

## Step 9: Implement the Fix

When the user approves, make the changes. Apply the same fix to every file that needs it. Run the
tests that cover the changed code, and summarize what changed.

Then offer commit message options, and commit with the one the user picks.

## Step 10: Update the Issue

Ask the user whether to comment on the issue. When they agree, write a brief description of the
fix, the files changed, and a link to the commit, in Markdown:

```bash
jira-arriba issue comment add PROJ-123 <<'MD'
Fixed in `a1b2c3d`.

- The window check ran before the buffer was sized.
- Changed `src/window.rs`, covered by `window_waits_for_the_buffer`.
MD
```

Ask the user whether to transition the issue. Show where it can go, let them choose, and move it:

```bash
jira-arriba issue transition PROJ-123 --list
jira-arriba issue transition PROJ-123 --status "In Review"
```
