use lumard_language::tr;
use std::path::PathBuf;

const PHRASES: [&str; 7] = [
    "{saudacao}{nome}. Seja bem-vindo de volta. O que você gostaria de criar hoje?",
    "{saudacao}{nome}. Sistemas no ar. Por onde começamos?",
    "Bem-vindo de volta{nome}. O que vamos construir hoje?",
    "{saudacao}{nome}. Tudo pronto por aqui. Qual é o plano de hoje?",
    "{saudacao}{nome}. Estou ouvindo. É só dizer Lumard.",
    "De volta ao trabalho{nome}? Me diga no que posso ajudar.",
    "{saudacao}{nome}. Núcleo online e ouvidos atentos. O que vem primeiro?",
];

const PHRASES_EN: [&str; 7] = [
    "{saudacao}{nome}. Welcome back. What would you like to create today?",
    "{saudacao}{nome}. Systems up. Where do we start?",
    "Welcome back{nome}. What are we going to build today?",
    "{saudacao}{nome}. Everything is ready here. What is the plan for today?",
    "{saudacao}{nome}. I am listening. Just say Lumard.",
    "Back to work{nome}? Tell me how I can help.",
    "{saudacao}{nome}. Core online and listening. What comes first?",
];

fn salutation(hour: u32) -> &'static str {
    match hour {
        5..=11 => tr("Bom dia", "Good morning"),
        12..=17 => tr("Boa tarde", "Good afternoon"),
        _ => tr("Boa noite", "Good evening"),
    }
}

pub fn phrase(hour: u32, seed: u64, name: Option<&str>) -> String {
    let phrases = tr(PHRASES, PHRASES_EN);
    let template = phrases[(seed % phrases.len() as u64) as usize];
    let name = name.map(|name| format!(", {name}")).unwrap_or_default();
    template
        .replace("{saudacao}", salutation(hour))
        .replace("{nome}", &name)
}

fn marker_path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|dir| PathBuf::from(dir).join("lumard-ear-greeted"))
}

fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|id| id.trim().to_string())
        .unwrap_or_default()
}

/// True once per boot: the marker lives in the runtime dir (wiped on
/// logout/reboot) and carries the boot id, so a systemd restart of the
/// ear mid-day doesn't greet the user again.
pub fn claim_greeting() -> bool {
    let Some(path) = marker_path() else {
        return false;
    };
    let current = boot_id();
    if std::fs::read_to_string(&path).is_ok_and(|saved| saved.trim() == current) {
        return false;
    }
    std::fs::write(&path, &current).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_by_time_of_day() {
        assert_eq!(
            phrase(8, 0, Some("Ana")),
            "Bom dia, Ana. Seja bem-vindo de volta. O que você gostaria de criar hoje?"
        );
        assert!(phrase(14, 1, None).starts_with("Boa tarde"));
        assert!(phrase(22, 3, None).starts_with("Boa noite"));
    }

    #[test]
    fn rotates_through_every_phrase() {
        let distinct: std::collections::HashSet<String> = (0..PHRASES.len() as u64)
            .map(|seed| phrase(9, seed, None))
            .collect();
        assert_eq!(distinct.len(), PHRASES.len());
    }
}
