use super::REPORT_END;
use crate::security::redaction::redact_sensitive_text;

const PROMPT_SCAN_LINES: usize = 14;

/// Lines each CLI prints when it stops to ask the user. Lowercase; matched
/// against the last lines of the screen.
const PROMPT_MARKERS: [&str; 22] = [
    "(y/n)",
    "[y/n]",
    "[y/n/",
    "yes/no",
    "press enter to continue",
    "esc to cancel",
    "enter to confirm",
    "do you want to",
    "❯ 1. yes",
    "yes, and don't ask again",
    "no, and tell claude",
    "would you like to run the following command",
    "yes, proceed",
    "no, and tell codex",
    "allow command",
    "permission required",
    "allow once",
    "allow always",
    "allow this",
    "approve this",
    "do you trust the files",
    "trust this folder",
];

pub(super) const EXCERPT_LINES: usize = 12;
pub(super) const EXCERPT_CHARS: usize = 1_200;

/// What the dialog on screen says, for the user to read before answering it:
/// the last lines, credentials hidden.
pub fn prompt_excerpt(screen: &str) -> String {
    let lines: Vec<&str> = screen
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(EXCERPT_LINES)..].join("\n");
    let skip = tail.chars().count().saturating_sub(EXCERPT_CHARS);
    redact_sensitive_text(&tail.chars().skip(skip).collect::<String>())
}

const DESTRUCTIVE_MARKERS: [&str; 18] = [
    "rm -rf",
    "rm -fr",
    "rm -r ",
    "sudo ",
    "push --force",
    "push -f",
    "--force-with-lease",
    "reset --hard",
    "git clean -f",
    "drop table",
    "drop database",
    "truncate table",
    "delete from",
    "mkfs",
    "dd if=",
    "chmod 777",
    "--amend",
    "| sh",
];

/// A request that could delete or overwrite things beyond the project; its
/// approval asks for a typed word instead of one click.
pub fn looks_destructive(excerpt: &str) -> bool {
    let lower = excerpt.to_lowercase();
    DESTRUCTIVE_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
        || lower.contains("| bash")
        || lower.contains("> /dev/")
}

/// Detect only a visible `git commit` command in an agent permission prompt.
/// The watcher uses this to honor a run-scoped commit approval; push and
/// destructive commit variants remain subject to a fresh decision.
pub fn is_commit_request(excerpt: &str) -> bool {
    let lower = excerpt.to_lowercase();
    (lower.contains("git commit") || lower.contains("git-commit"))
        && !lower.contains("git push")
        && !lower.contains("--amend")
        && !looks_destructive(excerpt)
}

const AUTO_BLOCK_MARKERS: [&str; 9] = [
    "git commit",
    "git push",
    "git merge",
    "gh pr create",
    "gh pr merge",
    "npm publish",
    "docker push",
    "vercel --prod",
    "deploy ",
];

/// What the auto-continue loop must never approve: anything destructive,
/// plus commit, push, merge, publish and deploy.
pub fn blocks_auto_approval(text: &str) -> bool {
    let lower = text.to_lowercase();
    looks_destructive(text)
        || AUTO_BLOCK_MARKERS
            .iter()
            .any(|marker| lower.contains(marker))
}

const NEXT_STEP_MARKERS: [&str; 12] = [
    "próximos passos",
    "proximos passos",
    "next steps",
    "com sua autorização",
    "se você autorizar",
    "se voce autorizar",
    "quer que eu",
    "posso fazer isso",
    "want me to",
    "would you like me to",
    "should i proceed",
    "with your approval",
];

const NEXT_STEP_SCAN_LINES: usize = 25;

/// An agent that stopped on its own, proposing work it wants approval for,
/// and has not printed its final report yet.
pub fn proposes_next_steps(screen: &str) -> bool {
    let lines: Vec<&str> = screen
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(NEXT_STEP_SCAN_LINES)..]
        .join("\n")
        .to_lowercase();
    !tail.contains(&REPORT_END.to_lowercase())
        && NEXT_STEP_MARKERS.iter().any(|marker| tail.contains(marker))
}

/// The keys that answer a prompt the way the dialog expects: a typed y/n for
/// line prompts, Enter (the highlighted "yes") or Escape for menu dialogs.
pub fn answer_keys(screen: &str, approve: bool) -> Vec<&'static str> {
    let lower = screen.to_lowercase();
    let line_prompt = ["(y/n)", "[y/n]", "yes/no"]
        .iter()
        .any(|marker| lower.contains(marker));
    match (line_prompt, approve) {
        (true, true) => vec!["y", "Enter"],
        (true, false) => vec!["n", "Enter"],
        (false, true) => vec!["Enter"],
        (false, false) => vec!["Escape"],
    }
}

/// Whether the tail of a screen shows an approval or choice prompt. Only the
/// last lines count: the same words further up are old output.
pub fn screen_has_prompt(screen: &str) -> bool {
    let lines: Vec<&str> = screen
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let tail = &lines[lines.len().saturating_sub(PROMPT_SCAN_LINES)..];
    tail.iter().any(|line| {
        let lower = line.to_lowercase();
        PROMPT_MARKERS.iter().any(|marker| lower.contains(marker))
    })
}

/// Stable end-of-quota notices printed by supported agent CLIs. Keep these
/// markers narrow: generic mentions of a token or rate limit are not enough.
pub fn screen_has_usage_limit(screen: &str, agent: &str) -> bool {
    let lower = screen.to_lowercase();
    let markers: &[&str] = match agent {
        "claude" => &[
            "you've hit your limit",
            "you have hit your limit",
            "you've reached your usage limit",
            "you have reached your usage limit",
            "out of extra usage",
        ],
        "codex" => &[
            "you've hit your usage limit",
            "you have hit your usage limit",
            "usage limit reached",
            "monthly limit reached",
            "reached the usage limit",
        ],
        "opencode" | "agy" => &[
            "usage limit reached",
            "you've hit your usage limit",
            "you have hit your usage limit",
            "quota exceeded",
        ],
        _ => return false,
    };
    markers.iter().any(|marker| lower.contains(marker))
}
