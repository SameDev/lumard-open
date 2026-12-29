//! English grammar for `voice_intents`: same intents, same rule. Only a phrase
//! that maps 1:1 onto a tool matches; everything else goes to the agent.

use crate::voice_intents::{app_name, bare, is_playlist_word, site_name, VoiceIntent};

const PADDING: &[&str] = &["lumard", "lumar", "hey", "ok", "okay", "please", "now"];

const NOTE_PHRASES: &[&str] = &[
    "note this",
    "write this down",
    "write down",
    "note down",
    "save this",
    "take a note",
    "make a note",
];
const REMEMBER_FACT: &[&str] = &[
    "remember that ",
    "make a note that ",
    "take a note that ",
    "write down that ",
];
const REMEMBER_TODO: &[&str] = &["remind me to ", "remind me about ", "remember to "];

const CONFIRM_PHRASES: &[&str] = &[
    "confirm",
    "confirm it",
    "confirmed",
    "i confirm",
    "yes confirm",
    "you can confirm",
];
const REJECT_PHRASES: &[&str] = &[
    "cancel",
    "cancel it",
    "no",
    "reject",
    "reject it",
    "never mind",
    "nevermind",
    "no need",
    "dont confirm",
    "do not confirm",
];

const MEDIA_PHRASES: &[(&str, &[&str])] = &[
    (
        "pause",
        &[
            "pause",
            "pause it",
            "pause music",
            "pause the music",
            "pause the song",
            "pause spotify",
            "stop music",
            "stop the music",
            "stop playing",
        ],
    ),
    (
        "resume",
        &[
            "continue",
            "resume",
            "unpause",
            "keep playing",
            "resume music",
            "resume the music",
            "continue the music",
        ],
    ),
    (
        "next",
        &[
            "next",
            "next song",
            "next track",
            "play the next song",
            "skip",
            "skip it",
            "skip this",
            "skip this one",
            "skip song",
            "skip this song",
            "skip the song",
        ],
    ),
    (
        "previous",
        &[
            "previous",
            "previous song",
            "previous track",
            "play the previous song",
            "go back one song",
        ],
    ),
];

const FOCUS_PHRASES: &[(&str, &[&str])] = &[
    (
        "focus.pause",
        &[
            "pause focus",
            "pause the focus",
            "pause my focus",
            "pause focus session",
            "pause the focus session",
            "pause my focus session",
        ],
    ),
    (
        "focus.resume",
        &[
            "resume focus",
            "resume the focus",
            "resume my focus",
            "continue the focus",
            "resume focus session",
            "resume the focus session",
            "resume my focus session",
        ],
    ),
    (
        "focus.status",
        &[
            "how much is left",
            "how much time left",
            "how much time is left",
            "how much time is left in the focus session",
            "how long is left",
            "how much longer",
            "what is the current goal",
            "whats the current goal",
            "what is the focus goal",
            "whats the focus goal",
        ],
    ),
];

const SITREP_PHRASES: &[&str] = &[
    "sitrep",
    "situation report",
    "status report",
    "overall status",
    "system status",
    "how are we doing",
    "daily report",
    "daily briefing",
    "briefing",
    "give me a briefing",
    "give me the briefing",
    "summary of the day",
    "what do we have today",
    "what do we have for today",
];

const FOCUS_PROTOCOL: &[&str] = &["focus mode", "focus protocol"];
const END_OF_DAY_PROTOCOL: &[&str] = &[
    "end of day protocol",
    "end the day",
    "end my day",
    "wrap up the day",
];
const PROJECT_CONNECTORS: &[&str] = &[
    "on the project ",
    "in the project ",
    "for the project ",
    "on project ",
    "in project ",
    "for project ",
    "project ",
];

const SCREEN_TODAY_PHRASES: &[&str] = &[
    "what am i doing",
    "what am i doing today",
    "what have i been doing today",
];
const SCREEN_NOW_PHRASES: &[&str] = &[
    "take a screenshot",
    "take a screenshot of my screen",
    "can you take a screenshot",
    "capture my screen",
    "capture the screen",
    "look at my screen",
    "look at the screen",
    "see my screen",
    "can you see my screen",
    "whats on my screen",
    "what is on my screen",
    "whats on the screen",
    "what is on the screen",
];
const RESUME_PHRASES: &[&str] = &[
    "where did i leave off",
    "where did i stop",
    "where was i",
    "resume project",
    "resume the project",
];
const RESUME_PREFIXES: &[&str] = &[
    "where did i leave off on the project ",
    "where did i leave off in the project ",
    "where did i leave off on project ",
    "where did i stop on the project ",
    "where was i on the project ",
    "resume the project ",
    "resume project ",
];

const LEADING_FILLERS: &[&str] = &[
    "lumard", "lumar", "hey", "ok", "okay", "please", "can", "could", "would", "you",
];
const TRAILING_FILLERS: &[&str] = &["please", "now", "for", "me"];
const OPEN_VERBS: &[&str] = &["open", "launch", "start"];
const PLAY_LEAD: &[&str] = &["the", "song", "track", "music", "some", "me"];
/// "play around with the config" is not a request for music.
const PLAY_REFUSED: &[&str] = &["around", "with", "along"];
const SEARCH_NOISE: &[&str] = &["for", "the", "a", "an", "about"];
const SEARCH_CONNECTORS: &[&str] = &["on", "in"];
const WORKSPACE_LEAD: &[&str] = &["go", "to", "switch", "change", "move", "the", "my"];

/// Lowercase, apostrophes dropped ("what's" → "whats"), other punctuation as
/// spaces, and the wake word and politeness trimmed from both ends.
fn phrase(text: &str, keep_trailing_name: bool) -> String {
    let folded: String = text
        .to_lowercase()
        .chars()
        .filter(|character| !matches!(character, '\'' | '’'))
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect();
    let words: Vec<&str> = folded.split_whitespace().collect();
    let start = words
        .iter()
        .position(|word| !PADDING.contains(word))
        .unwrap_or(words.len());
    let end = words
        .iter()
        .rposition(|word| {
            !PADDING.contains(word) || (keep_trailing_name && matches!(*word, "lumard" | "lumar"))
        })
        .map_or(start, |index| index + 1);
    words[start..end.max(start)].join(" ")
}

fn remember(text: &str) -> Option<VoiceIntent> {
    let trimmed = text.trim();
    let candidate = match trimmed.split_once(char::is_whitespace) {
        Some((first, rest)) if ["lumard", "lumar"].contains(&bare(first).as_str()) => {
            rest.trim_start()
        }
        _ => trimmed,
    };
    let lower = candidate.to_lowercase();
    let note = NOTE_PHRASES.iter().find_map(|phrase| {
        lower.starts_with(phrase).then_some(())?;
        // "save this file" is a request, "save this: …" is a note.
        candidate
            .get(phrase.len()..)?
            .strip_prefix([':', ',', '\n'])
    });
    let (content, pending) = match note {
        Some(content) => (content.trim(), false),
        None => {
            let (prefix, pending) = REMEMBER_TODO
                .iter()
                .map(|prefix| (prefix, true))
                .chain(REMEMBER_FACT.iter().map(|prefix| (prefix, false)))
                .find(|(prefix, _)| lower.starts_with(**prefix))?;
            (
                candidate
                    .get(prefix.len()..)?
                    .trim()
                    .trim_end_matches(['.', '!']),
                pending,
            )
        }
    };
    (content.chars().count() >= 3).then(|| VoiceIntent::Remember {
        content: content.to_string(),
        pending,
    })
}

fn protocol(spoken: &str, with_name: &str) -> Option<VoiceIntent> {
    if END_OF_DAY_PROTOCOL.contains(&spoken) {
        return Some(VoiceIntent::Protocol {
            kind: "fim_de_expediente".to_string(),
            project: None,
        });
    }
    let rest = FOCUS_PROTOCOL
        .iter()
        .find_map(|phrase| with_name.strip_prefix(phrase))?;
    let project = if rest.is_empty() {
        None
    } else {
        let name = PROJECT_CONNECTORS
            .iter()
            .find_map(|connector| rest.strip_prefix(' ')?.strip_prefix(connector))?;
        Some(name.to_string())
    };
    Some(VoiceIntent::Protocol {
        kind: "foco".to_string(),
        project,
    })
}

fn spoken_number(word: &str) -> Option<u32> {
    match word {
        "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        "eight" => Some(8),
        "nine" => Some(9),
        "ten" => Some(10),
        digits => digits.parse().ok(),
    }
    .filter(|number| (1..=20).contains(number))
}

fn workspace(words: &[&str]) -> Option<VoiceIntent> {
    let position = words
        .iter()
        .position(|word| matches!(*word, "workspace" | "desktop"))?;
    let tail = match words[position + 1..].split_first()? {
        (&"number", rest) => rest,
        _ => &words[position + 1..],
    };
    let lead_ok = words[..position]
        .iter()
        .all(|word| WORKSPACE_LEAD.contains(word));
    match tail {
        [number] if lead_ok => spoken_number(number).map(VoiceIntent::Workspace),
        _ => None,
    }
}

/// "switch to English" or "focus on the report" are not window names, so
/// without the word "window" only a known app counts.
fn window(words: &[&str]) -> Option<VoiceIntent> {
    let mut target = match words {
        ["focus", "on", rest @ ..] | ["switch", "to", rest @ ..] | ["focus", rest @ ..] => rest,
        _ => return None,
    };
    if let ["the", rest @ ..] = target {
        target = rest;
    }
    match target {
        [name @ .., "window"] if !name.is_empty() && name.len() <= 4 => {
            Some(VoiceIntent::FocusWindow(name.join(" ")))
        }
        _ => app_name(target).map(|_| VoiceIntent::FocusWindow(target.join(" "))),
    }
}

/// The site at the start of `words` and how many words name it.
fn leading_site(words: &[&str]) -> Option<(&'static str, usize)> {
    if words.starts_with(&["google", "maps"]) {
        return Some(("maps", 2));
    }
    site_name(words.first()?).map(|site| (site, 1))
}

fn search_query(words: &[&str]) -> Option<String> {
    let first = words
        .iter()
        .position(|word| !SEARCH_NOISE.contains(word))
        .unwrap_or(words.len());
    let query = &words[first..];
    (!query.is_empty() && query.len() <= 12).then(|| query.join(" "))
}

fn after_search_verb<'a>(words: &'a [&'a str]) -> Option<&'a [&'a str]> {
    match words {
        ["look", "up", rest @ ..] | ["search" | "find", rest @ ..] => Some(rest),
        _ => None,
    }
}

fn site(words: &[&str]) -> Option<VoiceIntent> {
    if let Some(body) = after_search_verb(words) {
        // "search youtube for lofi" / "search on youtube for lofi"
        let named = match body {
            ["on" | "in", rest @ ..] => rest,
            _ => body,
        };
        if let Some((site, size)) = leading_site(named) {
            if let ["for", query @ ..] = &named[size..] {
                return search_query(query).map(|query| VoiceIntent::OpenSite {
                    site,
                    query: Some(query),
                });
            }
        }
        // "search for lofi on youtube"
        let split = body
            .iter()
            .rposition(|word| SEARCH_CONNECTORS.contains(word))?;
        let (site, size) = leading_site(&body[split + 1..])?;
        return (split + 1 + size == body.len())
            .then(|| search_query(&body[..split]))
            .flatten()
            .map(|query| VoiceIntent::OpenSite {
                site,
                query: Some(query),
            });
    }
    let (verb, body) = words.split_first()?;
    if !OPEN_VERBS.contains(verb) {
        return None;
    }
    let (site, size) = leading_site(body)?;
    match &body[size..] {
        [] => Some(VoiceIntent::OpenSite { site, query: None }),
        ["and", rest @ ..] => {
            search_query(after_search_verb(rest)?).map(|query| VoiceIntent::OpenSite {
                site,
                query: Some(query),
            })
        }
        _ => None,
    }
}

fn play(words: &[&str], original: &[&str]) -> Option<VoiceIntent> {
    let skipped = match words {
        ["play", ..] => 1,
        ["put", "on", ..] => 2,
        _ => return None,
    };
    let mut words = &words[skipped..];
    let mut original = &original[skipped..];
    if PLAY_REFUSED.contains(words.first()?) {
        return None;
    }
    while let [rest @ .., "on", "spotify"] = words {
        words = rest;
        original = &original[..rest.len()];
    }
    if let [name @ .., last] = words {
        if is_playlist_word(last) {
            let name = match name {
                ["my" | "the", rest @ ..] => rest,
                _ => name,
            };
            return (!name.is_empty()).then(|| VoiceIntent::PlayPlaylist(name.join(" ")));
        }
    }
    if let Some(position) = words.iter().take(3).position(|word| is_playlist_word(word)) {
        let name = match &words[position + 1..] {
            ["called" | "named" | "of", rest @ ..] => rest,
            rest => rest,
        };
        let name = name.join(" ");
        return (name.chars().count() >= 2).then_some(VoiceIntent::PlayPlaylist(name));
    }
    let lead = words
        .iter()
        .position(|word| !PLAY_LEAD.contains(word))
        .unwrap_or(words.len());
    let query = original[lead..]
        .join(" ")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string();
    (query.chars().count() >= 2).then_some(VoiceIntent::PlayTrack(query))
}

fn command(text: &str) -> Option<VoiceIntent> {
    let original: Vec<&str> = text.split_whitespace().collect();
    let bares: Vec<String> = original.iter().map(|word| bare(word)).collect();
    let words: Vec<&str> = bares.iter().map(String::as_str).collect();
    let start = words
        .iter()
        .position(|word| !LEADING_FILLERS.contains(word))?;
    let end = words
        .iter()
        .rposition(|word| !TRAILING_FILLERS.contains(word))?
        + 1;
    let mut words = words.get(start..end)?;
    let mut original = original.get(start..end)?;
    if let Some(intent) = workspace(words)
        .or_else(|| window(words))
        .or_else(|| site(words))
    {
        return Some(intent);
    }
    // "open Spotify and play X": playing opens Spotify anyway.
    if let ["open" | "launch" | "start", "spotify", "and", rest @ ..] = words {
        words = rest;
        original = &original[3..];
    }
    if let Some(intent) = play(words, original) {
        return Some(intent);
    }
    let (verb, mut target) = words.split_first()?;
    if !OPEN_VERBS.contains(verb) {
        return None;
    }
    if let ["the", rest @ ..] = target {
        target = rest;
    }
    if let [rest @ .., "app"] = target {
        target = rest;
    }
    app_name(target).map(VoiceIntent::OpenApp)
}

pub(crate) fn parse(text: &str, now: chrono::DateTime<chrono::Local>) -> Option<VoiceIntent> {
    if let Some(reminder) = crate::reminders::parse_english(text, now) {
        return Some(VoiceIntent::Reminder {
            text: reminder.text,
            due: reminder.due,
            when: reminder.when,
        });
    }
    if let Some(intent) = remember(text) {
        return Some(intent);
    }
    let spoken = phrase(text, false);
    let with_name = phrase(text, true);
    let spoken = spoken.as_str();
    if SCREEN_TODAY_PHRASES.contains(&spoken) {
        return Some(VoiceIntent::ScreenToday);
    }
    if SCREEN_NOW_PHRASES.contains(&spoken) {
        return Some(VoiceIntent::ScreenNow);
    }
    if RESUME_PHRASES.contains(&spoken) {
        return Some(VoiceIntent::ResumeProject(None));
    }
    if let Some(name) = RESUME_PREFIXES
        .iter()
        .find_map(|prefix| with_name.strip_prefix(prefix))
    {
        return Some(VoiceIntent::ResumeProject(Some(name.to_string())));
    }
    if let Some((action, _)) = MEDIA_PHRASES
        .iter()
        .find(|(_, phrases)| phrases.contains(&spoken))
    {
        return Some(VoiceIntent::Media(action));
    }
    if let Some((tool, _)) = FOCUS_PHRASES
        .iter()
        .find(|(_, phrases)| phrases.contains(&spoken))
    {
        return Some(VoiceIntent::Focus(tool));
    }
    if SITREP_PHRASES.contains(&spoken) {
        return Some(VoiceIntent::Sitrep);
    }
    if let Some(intent) = protocol(spoken, &with_name) {
        return Some(intent);
    }
    if CONFIRM_PHRASES.contains(&spoken) {
        return Some(VoiceIntent::Confirm(true));
    }
    if REJECT_PHRASES.contains(&spoken) {
        return Some(VoiceIntent::Confirm(false));
    }
    command(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Option<VoiceIntent> {
        parse(text, chrono::Local::now())
    }

    fn search(site: &'static str, query: &str) -> Option<VoiceIntent> {
        Some(VoiceIntent::OpenSite {
            site,
            query: Some(query.to_string()),
        })
    }

    #[test]
    fn plays_tracks_and_playlists() {
        let track = |name: &str| Some(VoiceIntent::PlayTrack(name.to_string()));
        let playlist = |name: &str| Some(VoiceIntent::PlayPlaylist(name.to_string()));
        assert_eq!(
            parsed("Lumard, play Back in Black by AC/DC on Spotify."),
            track("Back in Black by AC/DC")
        );
        assert_eq!(
            parsed("open Spotify and play Comfortably Numb, please"),
            track("Comfortably Numb")
        );
        assert_eq!(
            parsed("play the playlist called deep work"),
            playlist("deep work")
        );
        assert_eq!(parsed("play my gym playlist"), playlist("gym"));
        assert_eq!(parsed("play around with the config"), None);
        assert_eq!(parsed("play some music"), None);
    }

    #[test]
    fn opens_apps_sites_and_windows() {
        assert_eq!(
            parsed("Can you open VS Code?"),
            Some(VoiceIntent::OpenApp("code"))
        );
        assert_eq!(
            parsed("open Google Chrome"),
            Some(VoiceIntent::OpenApp("chrome"))
        );
        assert_eq!(
            parsed("open YouTube"),
            Some(VoiceIntent::OpenSite {
                site: "youtube",
                query: None
            })
        );
        assert_eq!(
            parsed("search for lofi on YouTube"),
            search("youtube", "lofi")
        );
        assert_eq!(
            parsed("search YouTube for lofi beats"),
            search("youtube", "lofi beats")
        );
        assert_eq!(
            parsed("open YouTube and search for lofi"),
            search("youtube", "lofi")
        );
        assert_eq!(
            parsed("look up bakeries on Google Maps"),
            search("maps", "bakeries")
        );
        assert_eq!(parsed("search for the bug in the parser"), None);
        assert_eq!(
            parsed("switch to Discord"),
            Some(VoiceIntent::FocusWindow("discord".to_string()))
        );
        assert_eq!(
            parsed("focus on the terminal window"),
            Some(VoiceIntent::FocusWindow("terminal".to_string()))
        );
        assert_eq!(parsed("switch to English"), None);
        assert_eq!(parsed("focus on the report"), None);
        assert_eq!(
            parsed("go to workspace two"),
            Some(VoiceIntent::Workspace(2))
        );
        assert_eq!(parsed("open the file"), None);
    }

    #[test]
    fn matches_the_exact_phrases() {
        assert_eq!(parsed("Lumard, confirm."), Some(VoiceIntent::Confirm(true)));
        assert_eq!(parsed("don't confirm"), Some(VoiceIntent::Confirm(false)));
        assert_eq!(parsed("go ahead"), None);
        assert_eq!(parsed("skip this song"), Some(VoiceIntent::Media("next")));
        assert_eq!(
            parsed("pause the focus"),
            Some(VoiceIntent::Focus("focus.pause"))
        );
        assert_eq!(
            parsed("How much time is left?"),
            Some(VoiceIntent::Focus("focus.status"))
        );
        assert_eq!(parsed("What's on my screen?"), Some(VoiceIntent::ScreenNow));
        assert_eq!(
            parsed("what am I doing now?"),
            Some(VoiceIntent::ScreenToday)
        );
        assert_eq!(parsed("give me a briefing"), Some(VoiceIntent::Sitrep));
    }

    #[test]
    fn keeps_project_names_and_ignores_loose_mentions() {
        assert_eq!(
            parsed("where did I leave off on the project Lumard?"),
            Some(VoiceIntent::ResumeProject(Some("lumard".to_string())))
        );
        let focus = |project: Option<&str>| {
            Some(VoiceIntent::Protocol {
                kind: "foco".to_string(),
                project: project.map(str::to_string),
            })
        };
        assert_eq!(parsed("focus mode"), focus(None));
        assert_eq!(
            parsed("focus mode on project Lumard"),
            focus(Some("lumard"))
        );
        assert_eq!(parsed("focus mode on my phone is broken"), None);
    }

    #[test]
    fn saves_notes_facts_and_to_dos_in_the_users_words() {
        let note = |content: &str, pending: bool| {
            Some(VoiceIntent::Remember {
                content: content.to_string(),
                pending,
            })
        };
        assert_eq!(
            parsed("Lumard, remember that the API runs on port 8080."),
            note("the API runs on port 8080", false)
        );
        assert_eq!(parsed("remind me to call Ana"), note("call Ana", true));
        assert_eq!(
            parsed("save this: Wi-Fi is upstairs"),
            note("Wi-Fi is upstairs", false)
        );
        assert_eq!(parsed("save this file to disk"), None);
    }
}
