mod adf;
mod api;
mod attachment;
mod auth;
mod cli;
mod context;
mod credentials;
mod inbox;
mod issue;
mod notifications;
mod notify;
mod output;
mod project;
mod prompt;
mod skill;
mod upgrade;

use anyhow::Result;
use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use std::ffi::OsString;

use cli::{Cli, Command};
use context::Ctx;

/// What a command line asks for.
enum Asked {
    Command(Box<Cli>),
    /// The words after `--skill`, and whether `--json` came with them.
    Skill(Vec<String>, bool),
}

/// Parse a command line, on which `--skill` stands in for the command.
fn parse(argv: impl IntoIterator<Item = OsString>) -> Result<Asked, clap::Error> {
    let argv: Vec<OsString> = argv.into_iter().collect();
    match Cli::try_parse_from(&argv) {
        Ok(cli) if cli.skill.is_none() => Ok(Asked::Command(Box::new(cli))),
        Ok(_) => Err(Cli::command().error(
            ErrorKind::ArgumentConflict,
            "--skill cannot be used with a command",
        )),
        // Clap requires a command, so --skill is read from a parse that requires none.
        Err(e) if e.kind() == ErrorKind::MissingSubcommand => {
            let lenient = Cli::command().subcommand_required(false);
            match lenient.try_get_matches_from(&argv) {
                Ok(found) if found.contains_id("skill") => {
                    let request = found.get_many::<String>("skill");
                    Ok(Asked::Skill(
                        request.unwrap_or_default().cloned().collect(),
                        found.get_flag("json"),
                    ))
                }
                _ => Err(e),
            }
        }
        Err(e) => Err(e),
    }
}

fn main() -> Result<()> {
    // Exit quietly when stdout closes early, as when piped into head, instead of panicking.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }

    let cli = match parse(std::env::args_os()) {
        Ok(Asked::Command(cli)) => *cli,
        Ok(Asked::Skill(request, json)) => return skill::run(&request, json),
        Err(e) => e.exit(),
    };
    api::init_tls();

    // Built on first use, so commands that never reach Jira need no login.
    let ctx = || Ctx::new(cli.site.clone(), cli.json, cli.yes);

    match cli.command {
        Command::Auth(cmd) => auth::run(cli.site.as_deref(), cli.json, cli.yes, cmd),
        Command::Issue(cmd) => issue::run(&ctx()?, cmd),
        Command::Attachment(cmd) => attachment::run(&ctx()?, cmd),
        Command::Project(cmd) => project::run(&ctx()?, cmd),
        Command::Adf(cmd) => adf::run(cmd, ctx),
        Command::Inbox(cmd) => inbox::run(&ctx()?, cmd),
        Command::Notify(cmd) => notifications::run(ctx, cmd),
        Command::Upgrade(args) => upgrade::run(&args, cli.json),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Split a command line into words, honoring single and double quotes.
    fn words(line: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut word = String::new();
        let mut quote = None;
        let mut open = false;
        for c in line.chars() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (None, '\'' | '"') => (quote, open) = (Some(c), true),
                (None, c) if c.is_whitespace() => {
                    if open {
                        out.push(std::mem::take(&mut word));
                    }
                    open = false;
                }
                (_, c) => {
                    word.push(c);
                    open = true;
                }
            }
        }
        if open {
            out.push(word);
        }
        out
    }

    fn argv(line: &str) -> Vec<OsString> {
        words(line).into_iter().map(OsString::from).collect()
    }

    /// Each `jira-arriba` invocation a skill shows, from its code blocks and its tables.
    fn invocations(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        // A backslash continues a command on the next line.
        for line in text.replace("\\\n", "").lines() {
            let spans: Vec<&str> = if line.starts_with("jira-arriba ") {
                // A trailing comment or a heredoc is not part of the command.
                let end = line.find("  #").or(line.find(" <<")).unwrap_or(line.len());
                vec![line[..end].trim_end()]
            } else if line.starts_with('|') {
                line.split('`').skip(1).step_by(2).collect()
            } else {
                Vec::new()
            };
            for span in spans {
                if let Some(at) = span.find("jira-arriba ") {
                    found.push(span[at..].to_string());
                }
            }
        }
        found
    }

    #[test]
    fn the_skills_show_only_commands_that_parse() {
        let mut total = 0;
        for skill in skill::SKILLS {
            let shown = invocations(skill.text);
            assert!(!shown.is_empty(), "{} shows no command", skill.id);
            total += shown.len();
            for line in shown {
                match parse(argv(&line)) {
                    Ok(Asked::Command(_)) => {}
                    // A request must also name a skill that exists.
                    Ok(Asked::Skill(request, json)) => {
                        if let Err(e) = skill::render(&request, json) {
                            panic!("{line}\n{e}");
                        }
                    }
                    Err(e) => panic!("{line}\n{e}"),
                }
            }
        }
        // Every code block and the table of skills contributes.
        assert!(total > 30, "found only {total}");
    }

    #[test]
    fn a_continued_command_is_one_invocation() {
        let text =
            "jira-arriba issue create --project PROJ \\\n  --type Bug\nacli jira auth status\n";
        assert_eq!(
            invocations(text),
            ["jira-arriba issue create --project PROJ   --type Bug"]
        );
    }

    #[test]
    fn a_comment_or_a_heredoc_ends_an_invocation() {
        let text = "jira-arriba issue view A-1 --all      # every field\n\
                    jira-arriba issue comment add A-1 <<'MD'\nFixed.\nMD\n";
        assert_eq!(
            invocations(text),
            [
                "jira-arriba issue view A-1 --all",
                "jira-arriba issue comment add A-1"
            ]
        );
    }

    #[test]
    fn skill_stands_in_for_the_command() {
        let asked = |line: &str| parse(argv(line));
        let request = |line: &str| match asked(line) {
            Ok(Asked::Skill(request, json)) => (request.join(" "), json),
            Ok(Asked::Command(_)) => panic!("{line} parsed as a command"),
            Err(e) => panic!("{line}\n{e}"),
        };
        assert_eq!(request("jira-arriba --skill"), (String::new(), false));
        assert_eq!(request("jira-arriba --skill list"), ("list".into(), false));
        assert_eq!(
            request("jira-arriba --skill list --json"),
            ("list".into(), true)
        );
        assert_eq!(
            request("jira-arriba --json --skill list"),
            ("list".into(), true)
        );
        assert_eq!(
            request("jira-arriba --skill export jira-arriba"),
            ("export jira-arriba".into(), false)
        );

        let kind = |line: &str| asked(line).err().map(|e| e.kind());
        // Without --skill a command is still required.
        assert_eq!(
            kind("jira-arriba --json"),
            Some(ErrorKind::MissingSubcommand)
        );
        assert_eq!(
            kind("jira-arriba --skill show jira-arriba issue view A-1"),
            Some(ErrorKind::ArgumentConflict)
        );
        assert!(matches!(
            asked("jira-arriba issue view A-1"),
            Ok(Asked::Command(_))
        ));
    }

    #[test]
    fn words_keep_quoted_text_together() {
        assert_eq!(
            words(r#"issue search --jql 'text ~ "crash on start"' --status "In Progress" ''"#),
            [
                "issue",
                "search",
                "--jql",
                r#"text ~ "crash on start""#,
                "--status",
                "In Progress",
                ""
            ]
        );
    }
}
