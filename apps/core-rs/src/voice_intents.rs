/// Spoken commands simple enough to run without the LLM: a local 4B model
/// needs ~15 s per call, while "toca Back in Black" maps 1:1 onto a tool.
/// Anything not matched exactly falls through to the normal agent turn.
#[derive(Debug, PartialEq)]
pub enum VoiceIntent {
    PlayTrack(String),
    PlayPlaylist(String),
    OpenApp(&'static str),
    /// "foca no Discord": brings an already-open window forward, by app or title.
    FocusWindow(String),
    /// "pesquisa lofi no youtube" / "abre o github": opens a known site, or its
    /// search results, in the default browser.
    OpenSite {
        site: &'static str,
        query: Option<String>,
    },
    /// "vai pro workspace 2": switches the KDE virtual desktop.
    Workspace(u32),
    /// `pause`, `resume`, `next` or `previous`, as `media.control` takes it.
    Media(&'static str),
    /// A read-only recap of a registered project, resolved by name or recency.
    ResumeProject(Option<String>),
    /// "pausa o foco", "retoma o foco", "quanto falta": the tool name of the
    /// focus-session command. Starting and finishing one are not here — they
    /// carry a goal or a result and stay with the agent.
    Focus(&'static str),
    /// Accept or refuse the latest pending confirmation.
    Confirm(bool),
    /// "lembra que…" saves a memory, as if the user typed it in the app;
    /// `pending` is true for "me lembra de…" (a to-do, not a fact).
    Remember {
        content: String,
        pending: bool,
    },
    /// "me lembra às 15h de…": a timed reminder, delivered by voice and
    /// Telegram when it falls due.
    Reminder {
        text: String,
        due: chrono::DateTime<chrono::Local>,
        when: String,
    },
    /// J.A.R.V.I.S.-style tactical situation report (git, system, docker).
    Sitrep,
    /// Summarize today's spoken requests together with a fresh screen capture.
    ScreenToday,
    /// Inspect a fresh screen capture when the user explicitly asks to see or test it.
    ScreenNow,
    /// Preset workspace and environment protocol (focus, end of day).
    Protocol {
        kind: String,
        project: Option<String>,
    },
    /// A protocol the user defined himself (`custom_protocols`); never produced
    /// by `parse` — the route looks the phrase up in the database.
    CustomProtocol {
        id: String,
    },
}

const NOTE_PHRASES: &[&str] = &[
    "anota pra mim",
    "anota para mim",
    "anote pra mim",
    "anote para mim",
    "anota isso",
    "anote isso",
    "guarda pra mim",
    "guarda isso",
    "salva pra mim",
    "salva isso",
];

const REMEMBER_FACT: &[&str] = &[
    "lembra que ",
    "lembre que ",
    "anota que ",
    "anote que ",
    "guarda que ",
    "salva que ",
    "grava que ",
];
const REMEMBER_TODO: &[&str] = &["me lembra de ", "me lembre de ", "lembra de ", "lembre de "];

fn remember(text: &str) -> Option<VoiceIntent> {
    let trimmed = text.trim();
    let candidate = match trimmed.split_once(char::is_whitespace) {
        Some((first, rest)) if ["lumard", "lumar"].contains(&bare(first).as_str()) => {
            rest.trim_start()
        }
        _ => trimmed,
    };
    let lower = candidate.to_lowercase();
    if let Some(phrase) = NOTE_PHRASES
        .iter()
        .find(|phrase| lower.starts_with(**phrase))
    {
        let content = candidate
            .get(phrase.len()..)?
            .trim_start_matches([':', ',', ' ', '\n'])
            .trim();
        return (content.chars().count() >= 3).then(|| VoiceIntent::Remember {
            content: content.to_string(),
            pending: false,
        });
    }
    let (prefix, pending) = REMEMBER_TODO
        .iter()
        .map(|prefix| (prefix, true))
        .chain(REMEMBER_FACT.iter().map(|prefix| (prefix, false)))
        .find(|(prefix, _)| lower.starts_with(**prefix))?;
    let content = candidate
        .get(prefix.len()..)?
        .trim()
        .trim_end_matches(['.', '!'])
        .to_string();
    (content.chars().count() >= 3).then_some(VoiceIntent::Remember { content, pending })
}

const CONFIRM_PHRASES: &[&str] = &[
    "confirma",
    "confirmar",
    "confirmo",
    "pode confirmar",
    "sim confirma",
    "sim pode",
    "confirmado",
];
const REJECT_PHRASES: &[&str] = &[
    "cancela",
    "cancelar",
    "nao",
    "rejeita",
    "deixa pra la",
    "nao precisa",
    "nao confirma",
];

const MEDIA_PHRASES: &[(&str, &[&str])] = &[
    (
        "pause",
        &[
            "pausa",
            "pause",
            "pausar",
            "pausa a musica",
            "pausa o spotify",
            "para a musica",
            "parar a musica",
            "para de tocar",
            "para o som",
        ],
    ),
    (
        "resume",
        &[
            "continua",
            "continuar",
            "continua a musica",
            "despausa",
            "volta a tocar",
            "retoma",
            "retoma a musica",
            "solta o som",
        ],
    ),
    (
        "next",
        &[
            "proxima",
            "proxima musica",
            "proxima faixa",
            "pula",
            "pula essa",
            "pula a musica",
            "pula essa musica",
            "passa",
            "passa essa",
            "passa a musica",
        ],
    ),
    (
        "previous",
        &[
            "anterior",
            "musica anterior",
            "faixa anterior",
            "volta a musica",
            "volta uma",
            "volta a anterior",
        ],
    ),
];

const FOCUS_PHRASES: &[(&str, &[&str])] = &[
    (
        "focus.pause",
        &[
            "pausa o foco",
            "pausar o foco",
            "pausa meu foco",
            "pausar meu foco",
            "pausa a sessao de foco",
            "pausar a sessao de foco",
        ],
    ),
    (
        "focus.resume",
        &[
            "retoma o foco",
            "retomar o foco",
            "retoma meu foco",
            "retomar meu foco",
            "continua o foco",
            "retoma a sessao de foco",
            "retomar a sessao de foco",
        ],
    ),
    (
        "focus.status",
        &[
            "quanto falta",
            "quanto tempo falta",
            "quanto falta pro foco",
            "quanto falta pra acabar o foco",
            "qual e o objetivo atual",
            "qual o objetivo atual",
            "qual e o objetivo do foco",
        ],
    ),
];

const SITREP_PHRASES: &[&str] = &[
    "situacao",
    "situacao atual",
    "como estamos",
    "sitrep",
    "relatorio do dia",
    "status geral",
    "o que temos pra hoje",
    "o que temos para hoje",
    "resumo do dia",
    "ponto de situacao",
    "briefing",
    "me da um briefing",
    "me da o briefing",
    "status do sistema",
];

const PROTOCOL_PHRASES: &[(&str, &str)] = &[
    ("protocolo foco", "foco"),
    ("modo foco", "foco"),
    ("protocolo de foco", "foco"),
    ("protocolo fim de expediente", "fim_de_expediente"),
    ("protocolo fim do dia", "fim_de_expediente"),
    ("encerrar o dia", "fim_de_expediente"),
    ("encerrar expediente", "fim_de_expediente"),
];

const PROJECT_CONNECTORS: &[&str] = &[
    "no projeto ",
    "do projeto ",
    "para o projeto ",
    "pro projeto ",
    "projeto ",
    "no ",
    "na ",
];

fn protocol_project(rest: &str) -> Option<String> {
    let name = PROJECT_CONNECTORS
        .iter()
        .find_map(|connector| rest.strip_prefix(connector))?
        .trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Lowercase, accents folded, punctuation dropped, and the wake word and
/// politeness padding trimmed from both ends: "Lumard, pausa aí!" → "pausa".
pub(crate) fn phrase(text: &str) -> String {
    trimmed_phrase(text, false)
}

/// `keep_trailing_name` leaves a final "lumard" in place so a project that
/// carries the wake word's name survives: "foco no projeto Lumard".
fn trimmed_phrase(text: &str, keep_trailing_name: bool) -> String {
    let folded: String = text
        .to_lowercase()
        .chars()
        .map(|character| match character {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            other if other.is_alphanumeric() => other,
            _ => ' ',
        })
        .collect();
    let words: Vec<&str> = folded.split_whitespace().collect();
    let padding = [
        "lumard", "lumar", "ei", "hey", "oi", "ai", "por", "favor", "pra", "mim", "agora", "please",
    ];
    let start = words
        .iter()
        .position(|word| !padding.contains(word))
        .unwrap_or(words.len());
    let end = words
        .iter()
        .rposition(|word| {
            !padding.contains(word) || (keep_trailing_name && matches!(*word, "lumard" | "lumar"))
        })
        .map_or(start, |index| index + 1);
    words[start..end.max(start)].join(" ")
}

const LEADING_FILLERS: &[&str] = &[
    "lumard", "lumar", "ei", "hey", "oi", "por", "favor", "ai", "aí",
];
const PLAY_VERBS: &[&str] = &[
    "toca",
    "toque",
    "toquei",
    "tocar",
    "coloca",
    "coloque",
    "colocar",
    "bota",
    "bote",
    "botar",
    "põe",
    "poe",
    "ponha",
    "play",
    "reproduz",
    "reproduza",
];
const OPEN_VERBS: &[&str] = &[
    "abre", "abra", "abrir", "inicia", "inicie", "executa", "execute",
];
const AFTER_VERB_FILLERS: &[&str] = &[
    "aí",
    "ai",
    "pra",
    "mim",
    "para",
    "a",
    "o",
    "música",
    "musica",
    "faixa",
    "som",
    "app",
    "aplicativo",
    "programa",
];
const TRAILING_FILLERS: &[&str] = &["aí", "ai", "pra", "mim", "por", "favor", "agora"];
/// "…no Spotify" only ends a play request; for "abre o Spotify" it is the app.
const TRAILING_PLAY_FILLERS: &[&str] = &["no", "spotify"];

const PLAYLIST_CONNECTORS: &[&str] = &[
    "de", "do", "da", "dos", "das", "o", "a", "os", "as", "chamada", "chamado", "que", "é", "e",
];

/// Whisper hears "playlist" as "perliste", "pleilist"…: a p-word that ends
/// like "list(a/e)" and has an "li" inside.
pub(crate) fn is_playlist_word(word: &str) -> bool {
    let word = bare(word);
    let word = word.strip_suffix('s').unwrap_or(&word);
    let stem = word
        .strip_suffix("iste")
        .or_else(|| word.strip_suffix("ista"))
        .or_else(|| word.strip_suffix("ist"));
    word.chars().count() >= 6 && word.starts_with('p') && stem.is_some_and(|s| s.contains('l'))
}

fn playlist_name(words: &[&str]) -> String {
    let mut words = words;
    while let Some(first) = words.first() {
        if PLAYLIST_CONNECTORS.contains(&bare(first).as_str()) {
            words = &words[1..];
        } else {
            break;
        }
    }
    trim_trailing(words, &[TRAILING_FILLERS, TRAILING_PLAY_FILLERS].concat())
        .iter()
        .map(|word| bare(word))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn bare(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

const SEARCH_VERBS: &[&str] = &[
    "pesquisa",
    "pesquise",
    "pesquisar",
    "busca",
    "busque",
    "buscar",
    "procura",
    "procure",
    "procurar",
];
const SEARCH_CONNECTORS: &[&str] = &["no", "na", "em"];
const SEARCH_NOISE: &[&str] = &["por", "sobre", "pelo", "pela", "o", "a", "isso"];

pub(crate) fn site_name(word: &str) -> Option<&'static str> {
    match word {
        "youtube" | "yt" => Some("youtube"),
        "google" | "gugou" => Some("google"),
        "github" => Some("github"),
        "maps" | "mapas" => Some("maps"),
        "wikipedia" | "wikipédia" => Some("wikipedia"),
        _ => None,
    }
}

/// Site commands, kept narrow like `window_intent`: the site must be named, and
/// a plain "pesquisa X" (no site) stays with the agent and its web search.
fn site_intent(words: &[&str]) -> Option<VoiceIntent> {
    let bares: Vec<String> = words.iter().map(|word| bare(word)).collect();
    let first = bares.first()?.as_str();
    let mut body: Vec<&str> = bares[1..].iter().map(String::as_str).collect();
    if OPEN_VERBS.contains(&first) {
        while body
            .first()
            .is_some_and(|word| AFTER_VERB_FILLERS.contains(word))
        {
            body.remove(0);
        }
        let site = site_name(body.first()?)?;
        let rest = &body[1..];
        if rest.is_empty() {
            return Some(VoiceIntent::OpenSite { site, query: None });
        }
        let (connector, query) = rest.split_first()?;
        let searches = *connector == "e"
            && query
                .first()
                .is_some_and(|word| SEARCH_VERBS.contains(word));
        let query: Vec<&str> = query[1..]
            .iter()
            .copied()
            .filter(|word| !SEARCH_NOISE.contains(word))
            .collect();
        return (searches && !query.is_empty() && query.len() <= 12).then(|| {
            VoiceIntent::OpenSite {
                site,
                query: Some(query.join(" ")),
            }
        });
    }
    if !SEARCH_VERBS.contains(&first) {
        return None;
    }
    // "pesquisa no youtube lofi" / "pesquisa lofi no youtube"
    if body
        .first()
        .is_some_and(|word| SEARCH_CONNECTORS.contains(word))
    {
        let site = site_name(body.get(1)?)?;
        let query: Vec<&str> = body[2..]
            .iter()
            .copied()
            .filter(|word| !SEARCH_NOISE.contains(word))
            .collect();
        return (!query.is_empty() && query.len() <= 12).then(|| VoiceIntent::OpenSite {
            site,
            query: Some(query.join(" ")),
        });
    }
    let split = body.len().checked_sub(2)?;
    if !SEARCH_CONNECTORS.contains(&body[split]) {
        return None;
    }
    let site = site_name(body[split + 1])?;
    let query: Vec<&str> = body[..split]
        .iter()
        .copied()
        .filter(|word| !SEARCH_NOISE.contains(word))
        .collect();
    (!query.is_empty() && query.len() <= 12).then(|| VoiceIntent::OpenSite {
        site,
        query: Some(query.join(" ")),
    })
}

const FOCUS_VERBS: &[&str] = &["foca", "foque", "focar"];
const FOCUS_NOISE: &[&str] = &[
    "no", "na", "nos", "nas", "em", "o", "a", "do", "da", "janela", "pro", "pra", "para",
];
const WORKSPACE_LEAD: &[&str] = &[
    "vai", "va", "vá", "ir", "muda", "mude", "troca", "troque", "pro", "pra", "para", "o", "no",
    "a", "na", "pra",
];

fn spoken_number(word: &str) -> Option<u32> {
    match word {
        "um" | "uma" => Some(1),
        "dois" | "duas" => Some(2),
        "tres" | "três" => Some(3),
        "quatro" => Some(4),
        "cinco" => Some(5),
        "seis" => Some(6),
        "sete" => Some(7),
        "oito" => Some(8),
        "nove" => Some(9),
        "dez" => Some(10),
        digits => digits.parse().ok(),
    }
    .filter(|number| (1..=20).contains(number))
}

/// Window and workspace commands. Deliberately narrow ("foca…", "…workspace N"):
/// a phrase that only resembles one must fall through to the agent, because a
/// wrong fast-path match answers "janela não encontrada" instead of helping.
fn window_intent(words: &[&str]) -> Option<VoiceIntent> {
    let bares: Vec<String> = words.iter().map(|word| bare(word)).collect();
    if bares.len() <= 6 {
        if let Some(position) = bares
            .iter()
            .position(|word| word == "workspace" || word == "desktop")
        {
            let lead_ok = bares[..position]
                .iter()
                .all(|word| WORKSPACE_LEAD.contains(&word.as_str()));
            let number = bares.get(position + 1).and_then(|word| spoken_number(word));
            let tail_ok = bares
                .get(position + 2..)
                .unwrap_or(&[])
                .iter()
                .all(|word| TRAILING_FILLERS.contains(&word.as_str()));
            if let (true, Some(number), true) = (lead_ok, number, tail_ok) {
                return Some(VoiceIntent::Workspace(number));
            }
        }
    }
    if !FOCUS_VERBS.contains(&bares.first()?.as_str()) {
        return None;
    }
    let mut target: Vec<&str> = bares[1..].iter().map(String::as_str).collect();
    while target
        .first()
        .is_some_and(|word| FOCUS_NOISE.contains(word))
    {
        target.remove(0);
    }
    while target
        .last()
        .is_some_and(|word| TRAILING_FILLERS.contains(word))
    {
        target.pop();
    }
    (!target.is_empty() && target.len() <= 4).then(|| VoiceIntent::FocusWindow(target.join(" ")))
}

pub(crate) fn app_name(words: &[&str]) -> Option<&'static str> {
    match words
        .iter()
        .map(|word| bare(word))
        .collect::<Vec<_>>()
        .join(" ")
        .as_str()
    {
        "spotify" => Some("spotify"),
        "obsidian" => Some("obsidian"),
        "discord" => Some("discord"),
        "firefox" => Some("firefox"),
        "chrome" | "google chrome" => Some("chrome"),
        "code" | "vscode" | "vs code" | "visual studio code" => Some("code"),
        _ => None,
    }
}

fn trim_trailing<'a>(mut words: &'a [&'a str], fillers: &[&str]) -> &'a [&'a str] {
    while let Some(last) = words.last() {
        if fillers.contains(&bare(last).as_str()) {
            words = &words[..words.len() - 1];
        } else {
            break;
        }
    }
    words
}

/// Tries the transcript as-is, then without its first word when that word
/// ends in a comma — the wake word itself, which Whisper often mangles
/// ("Plummerge, toca…") because the request audio starts with it.
pub fn parse(text: &str) -> Option<VoiceIntent> {
    parse_at(text, chrono::Local::now())
}

pub fn parse_at(text: &str, now: chrono::DateTime<chrono::Local>) -> Option<VoiceIntent> {
    parse_text(text, now).or_else(|| {
        let (first, rest) = text.trim_start().split_once(char::is_whitespace)?;
        let ordinary = [
            "não", "nao", "sim", "ok", "então", "entao", "olha", "bom", "cara", "tipo", "no",
            "yes", "well", "so", "look",
        ];
        (first.ends_with(',') && !ordinary.contains(&bare(first).as_str()))
            .then(|| parse_text(rest, now))
            .flatten()
    })
}

/// Both grammars always work; the app's language only decides which goes first.
fn parse_text(text: &str, now: chrono::DateTime<chrono::Local>) -> Option<VoiceIntent> {
    if lumard_language::is_english() {
        crate::voice_intents_en::parse(text, now).or_else(|| parse_portuguese(text, now))
    } else {
        parse_portuguese(text, now).or_else(|| crate::voice_intents_en::parse(text, now))
    }
}

fn parse_portuguese(text: &str, now: chrono::DateTime<chrono::Local>) -> Option<VoiceIntent> {
    if let Some(reminder) = crate::reminders::parse_reminder(text, now) {
        return Some(VoiceIntent::Reminder {
            text: reminder.text,
            due: reminder.due,
            when: reminder.when,
        });
    }
    if let Some(intent) = remember(text) {
        return Some(intent);
    }
    let spoken = phrase(text);
    if [
        "o que estou fazendo",
        "o que eu estou fazendo",
        "o que que estou fazendo",
        "o que que eu estou fazendo",
        "o que estou fazendo hoje",
        "o que eu estou fazendo hoje",
        "o que que estou fazendo hoje",
        "o que que eu estou fazendo hoje",
    ]
    .contains(&spoken.as_str())
    {
        return Some(VoiceIntent::ScreenToday);
    }
    if [
        "tira um print da minha tela",
        "tira print da minha tela",
        "tira um print da tela",
        "tira print da tela",
        "captura minha tela",
        "captura a minha tela",
        "captura a tela",
        "olha minha tela",
        "olha a minha tela",
        "ve minha tela",
        "ve a minha tela",
        "o que tem na minha tela",
        "o que tem na tela",
    ]
    .contains(&spoken.as_str())
        || ((spoken.contains("tirar print") || spoken.contains("tirar um print"))
            && (spoken.contains("testa") || spoken.contains("consegue")))
    {
        return Some(VoiceIntent::ScreenNow);
    }
    if [
        "onde parei",
        "onde eu parei",
        "de onde parei",
        "retomar projeto",
    ]
    .contains(&spoken.as_str())
    {
        return Some(VoiceIntent::ResumeProject(None));
    }
    let with_project_name = trimmed_phrase(text, true);
    for prefix in [
        "onde parei no projeto ",
        "onde eu parei no projeto ",
        "retomar projeto ",
    ] {
        if let Some(name) = with_project_name
            .strip_prefix(prefix)
            .filter(|name| !name.is_empty())
        {
            return Some(VoiceIntent::ResumeProject(Some(name.to_string())));
        }
    }
    if let Some((action, _)) = MEDIA_PHRASES
        .iter()
        .find(|(_, phrases)| phrases.contains(&spoken.as_str()))
    {
        return Some(VoiceIntent::Media(action));
    }
    if let Some((tool, _)) = FOCUS_PHRASES
        .iter()
        .find(|(_, phrases)| phrases.contains(&spoken.as_str()))
    {
        return Some(VoiceIntent::Focus(tool));
    }
    if SITREP_PHRASES.contains(&spoken.as_str()) {
        return Some(VoiceIntent::Sitrep);
    }
    if let Some((phrase, proto)) = PROTOCOL_PHRASES
        .iter()
        .find(|(phrase, _)| spoken == *phrase || spoken.starts_with(&format!("{phrase} ")))
    {
        let project = (*proto == "foco")
            .then(|| {
                let full = trimmed_phrase(text, true);
                protocol_project(full.strip_prefix(phrase).unwrap_or("").trim())
            })
            .flatten();
        return Some(VoiceIntent::Protocol {
            kind: proto.to_string(),
            project,
        });
    }
    if CONFIRM_PHRASES.contains(&spoken.as_str()) {
        return Some(VoiceIntent::Confirm(true));
    }
    if REJECT_PHRASES.contains(&spoken.as_str()) {
        return Some(VoiceIntent::Confirm(false));
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut start = 0;
    while start < words.len() && LEADING_FILLERS.contains(&bare(words[start]).as_str()) {
        start += 1;
    }
    if let Some(intent) = window_intent(&words[start..]).or_else(|| site_intent(&words[start..])) {
        return Some(intent);
    }
    // "Abre o Spotify e toca X": playing opens Spotify anyway.
    if OPEN_VERBS.contains(&bare(words.get(start)?).as_str()) {
        if let Some(and) = words[start..].iter().position(|word| bare(word) == "e") {
            let opened = &words[start + 1..start + and];
            if opened.iter().any(|word| bare(word) == "spotify")
                && PLAY_VERBS.contains(&bare(words.get(start + and + 1)?).as_str())
            {
                start += and + 1;
            }
        }
    }
    let verb = bare(words.get(start)?);
    let mut rest = &words[start + 1..];
    while let Some(first) = rest.first() {
        if AFTER_VERB_FILLERS.contains(&bare(first).as_str()) {
            rest = &rest[1..];
        } else {
            break;
        }
    }
    rest = trim_trailing(rest, TRAILING_FILLERS);
    if rest.is_empty() {
        return None;
    }
    if OPEN_VERBS.contains(&verb.as_str()) {
        return app_name(rest).map(VoiceIntent::OpenApp);
    }
    if PLAY_VERBS.contains(&verb.as_str()) {
        if let Some(position) = rest.iter().take(3).position(|word| is_playlist_word(word)) {
            let name = playlist_name(&rest[position + 1..]);
            return (name.chars().count() >= 2).then_some(VoiceIntent::PlayPlaylist(name));
        }
        let query = trim_trailing(rest, &[TRAILING_FILLERS, TRAILING_PLAY_FILLERS].concat())
            .join(" ")
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_string();
        return (query.chars().count() >= 2).then_some(VoiceIntent::PlayTrack(query));
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognizes_today_with_screen_without_matching_broader_questions() {
        assert_eq!(
            parse("Lumard, o que estou fazendo agora?"),
            Some(VoiceIntent::ScreenToday)
        );
        assert_eq!(
            parse("o que eu estou fazendo hoje?"),
            Some(VoiceIntent::ScreenToday)
        );
        assert_eq!(
            parse("Lumard, o que que eu estou fazendo agora?"),
            Some(VoiceIntent::ScreenToday)
        );
        assert_eq!(
            parse("Lumard, testa para ver se consegue tirar print"),
            Some(VoiceIntent::ScreenNow)
        );
        assert_eq!(
            parse("Foi o teu núcleo, eu acabei de subir ele novo com essa implementação de tu poder tirar print, testa ela para ver se consegue."),
            Some(VoiceIntent::ScreenNow)
        );
        assert_eq!(
            parse("Tira um print da minha tela"),
            Some(VoiceIntent::ScreenNow)
        );
        assert_eq!(parse("o que estou fazendo no projeto?"), None);
    }

    #[test]
    fn window_commands_are_narrow_and_everything_else_falls_through() {
        use super::*;
        assert_eq!(
            parse("Lumard, foca no Discord"),
            Some(VoiceIntent::FocusWindow("discord".into()))
        );
        assert_eq!(
            parse("foca na janela do navegador por favor"),
            Some(VoiceIntent::FocusWindow("navegador".into()))
        );
        assert_eq!(
            parse("vai pro workspace 2"),
            Some(VoiceIntent::Workspace(2))
        );
        assert_eq!(parse("workspace três"), Some(VoiceIntent::Workspace(3)));
        assert_eq!(
            parse("muda pro desktop 4 agora"),
            Some(VoiceIntent::Workspace(4))
        );
        assert_eq!(parse("foca"), None);
        assert_eq!(parse("quero focar em terminar o relatório hoje"), None);
        assert_eq!(parse("o workspace do projeto está cheio"), None);
        assert_eq!(parse("workspace 99"), None);
    }

    #[test]
    fn site_commands_need_a_named_site_and_everything_else_falls_through() {
        use super::*;
        let site = |site, query: Option<&str>| {
            Some(VoiceIntent::OpenSite {
                site,
                query: query.map(str::to_string),
            })
        };
        assert_eq!(parse("abre o youtube"), site("youtube", None));
        assert_eq!(
            parse("Lumard, abre o youtube e pesquisa lofi hip hop"),
            site("youtube", Some("lofi hip hop"))
        );
        assert_eq!(
            parse("pesquisa receita de bolo no google"),
            site("google", Some("receita de bolo"))
        );
        assert_eq!(
            parse("pesquisa no youtube por tutorial de rust"),
            site("youtube", Some("tutorial de rust"))
        );
        assert_eq!(parse("abre o github"), site("github", None));
        assert_eq!(parse("pesquisa receita de bolo"), None);
        assert_eq!(parse("abre o youtube e fecha o discord"), None);
        assert_eq!(parse("pesquisa no youtube"), None);
        assert_eq!(
            parse("abre o spotify"),
            Some(VoiceIntent::OpenApp("spotify"))
        );
    }

    use super::*;

    fn play(query: &str) -> Option<VoiceIntent> {
        Some(VoiceIntent::PlayTrack(query.to_string()))
    }

    #[test]
    fn recognizes_spoken_playlist_requests() {
        let playlist = |name: &str| Some(VoiceIntent::PlayPlaylist(name.to_string()));
        assert_eq!(
            parse("Toque para mim é perliste de focos"),
            playlist("focos")
        );
        assert_eq!(
            parse("Toque, para mim, a perliste, focos."),
            playlist("focos")
        );
        assert_eq!(
            parse("toca a playlist Focus Zone no Spotify"),
            playlist("focus zone")
        );
        assert_eq!(parse("toca playlist"), None);
    }

    #[test]
    fn recognizes_spoken_play_requests() {
        assert_eq!(parse("toca aí Back in Black"), play("Back in Black"));
        assert_eq!(
            parse("Lumard, toque Back in Black do AC/DC."),
            play("Back in Black do AC/DC")
        );
        assert_eq!(
            parse("coloca a música Wish You Were Here no Spotify"),
            play("Wish You Were Here")
        );
        assert_eq!(parse("bota Pink Floyd pra mim"), play("Pink Floyd"));
    }

    #[test]
    fn recognizes_opening_an_allowed_app() {
        assert_eq!(
            parse("abre o Obsidian"),
            Some(VoiceIntent::OpenApp("obsidian"))
        );
        assert_eq!(
            parse("Lumard abre o VS Code"),
            Some(VoiceIntent::OpenApp("code"))
        );
        assert_eq!(
            parse("abra o spotify por favor"),
            Some(VoiceIntent::OpenApp("spotify"))
        );
    }

    #[test]
    fn recognizes_media_controls() {
        assert_eq!(
            parse("Lumard, pausa aí!"),
            Some(VoiceIntent::Media("pause"))
        );
        assert_eq!(parse("para a música"), Some(VoiceIntent::Media("pause")));
        assert_eq!(parse("próxima"), Some(VoiceIntent::Media("next")));
        assert_eq!(parse("pula essa música"), Some(VoiceIntent::Media("next")));
        assert_eq!(
            parse("volta a música"),
            Some(VoiceIntent::Media("previous"))
        );
        assert_eq!(parse("continua"), Some(VoiceIntent::Media("resume")));
    }

    #[test]
    fn recognizes_project_resume_only_for_direct_requests() {
        assert_eq!(
            parse("Lumard, onde eu parei?"),
            Some(VoiceIntent::ResumeProject(None))
        );
        assert_eq!(
            parse("onde parei no projeto Lumard?"),
            Some(VoiceIntent::ResumeProject(Some("lumard".to_string())))
        );
        assert_eq!(parse("me explica onde parei no projeto"), None);
    }

    #[test]
    fn recognizes_focus_session_controls_without_shadowing_music_or_protocols() {
        assert_eq!(
            parse("pausa o foco"),
            Some(VoiceIntent::Focus("focus.pause"))
        );
        assert_eq!(
            parse("Lumard, pausar meu foco."),
            Some(VoiceIntent::Focus("focus.pause"))
        );
        assert_eq!(
            parse("retoma o foco"),
            Some(VoiceIntent::Focus("focus.resume"))
        );
        assert_eq!(
            parse("quanto falta?"),
            Some(VoiceIntent::Focus("focus.status"))
        );
        assert_eq!(
            parse("qual é o objetivo atual?"),
            Some(VoiceIntent::Focus("focus.status"))
        );
        assert_eq!(parse("pausa"), Some(VoiceIntent::Media("pause")));
        assert!(matches!(
            parse("modo foco"),
            Some(VoiceIntent::Protocol { .. })
        ));
        assert_eq!(parse("inicia foco no projeto Alfa por 3 ciclos"), None);
    }

    #[test]
    fn tolerates_what_whisper_actually_returns() {
        assert_eq!(parse("Toquei Back in Black."), play("Back in Black"));
        assert_eq!(
            parse("Plummerge, toca Back in Black"),
            play("Back in Black")
        );
        assert_eq!(
            parse("Abre Spotify e toque Black in Black."),
            play("Black in Black")
        );
        assert_eq!(parse("Lumar, pausa."), Some(VoiceIntent::Media("pause")));
        assert_eq!(parse("não, toca nada"), None);
    }

    #[test]
    fn recognizes_confirming_and_refusing() {
        assert_eq!(parse("Lumard, confirma."), Some(VoiceIntent::Confirm(true)));
        assert_eq!(parse("pode confirmar"), Some(VoiceIntent::Confirm(true)));
        assert_eq!(parse("não, cancela"), None);
        assert_eq!(parse("cancela"), Some(VoiceIntent::Confirm(false)));
        assert_eq!(parse("Não."), Some(VoiceIntent::Confirm(false)));
    }

    #[test]
    fn saves_what_the_user_asks_to_remember() {
        assert_eq!(
            parse("Lumard, lembra que a reunião com a equipe é quinta às 14h."),
            Some(VoiceIntent::Remember {
                content: "a reunião com a equipe é quinta às 14h".to_string(),
                pending: false
            })
        );
        assert_eq!(
            parse("me lembra de revisar o PR do Lumard"),
            Some(VoiceIntent::Remember {
                content: "revisar o PR do Lumard".to_string(),
                pending: true
            })
        );
        assert_eq!(parse("você lembra que dia é hoje?"), None);
    }

    #[test]
    fn recognizes_sitrep_and_protocol_intents() {
        assert_eq!(parse("Lumard, situação atual"), Some(VoiceIntent::Sitrep));
        assert_eq!(parse("como estamos"), Some(VoiceIntent::Sitrep));
        assert_eq!(parse("sitrep"), Some(VoiceIntent::Sitrep));
        assert_eq!(parse("relatório do dia"), Some(VoiceIntent::Sitrep));
        assert_eq!(parse("briefing"), Some(VoiceIntent::Sitrep));

        assert_eq!(
            parse("Lumard, protocolo foco"),
            Some(VoiceIntent::Protocol {
                kind: "foco".to_string(),
                project: None
            })
        );
        assert_eq!(
            parse("modo foco"),
            Some(VoiceIntent::Protocol {
                kind: "foco".to_string(),
                project: None
            })
        );
        assert_eq!(
            parse("protocolo fim de expediente"),
            Some(VoiceIntent::Protocol {
                kind: "fim_de_expediente".to_string(),
                project: None
            })
        );
        assert_eq!(
            parse("encerrar o dia"),
            Some(VoiceIntent::Protocol {
                kind: "fim_de_expediente".to_string(),
                project: None
            })
        );
    }

    #[test]
    fn focus_protocol_carries_the_named_project() {
        let focus = |project: &str| {
            Some(VoiceIntent::Protocol {
                kind: "foco".to_string(),
                project: Some(project.to_string()),
            })
        };
        assert_eq!(
            parse("Lumard, protocolo foco no projeto lumard"),
            focus("lumard")
        );
        assert_eq!(parse("modo foco no loja"), focus("loja"));
        assert_eq!(
            parse("protocolo foco total"),
            Some(VoiceIntent::Protocol {
                kind: "foco".to_string(),
                project: None
            })
        );
        assert_eq!(
            parse("encerrar o dia no projeto lumard"),
            Some(VoiceIntent::Protocol {
                kind: "fim_de_expediente".to_string(),
                project: None
            })
        );
    }

    #[test]
    fn leaves_everything_else_to_the_agent() {
        assert_eq!(parse("que horas são?"), None);
        assert_eq!(parse("como eu toco violão?"), None);
        assert_eq!(parse("toca música"), None);
        assert_eq!(parse("abre o arquivo de notas do projeto"), None);
        assert_eq!(parse("próxima reunião é quando?"), None);
    }
}
