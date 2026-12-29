use lumard_language::tr;
use std::collections::HashSet;

use rusqlite::params;
use serde_json::{json, Value};

use crate::security::redaction::redact_sensitive_text;

pub(super) const MEMORY_LIMIT: usize = 12;
pub(super) const MEMORY_QUERY_MAX_TERMS: usize = 12;
/// The latest user message plus the one before it: a follow-up like "e qual
/// era a data?" carries none of the subject's words on its own.
pub(super) const MEMORY_QUERY_USER_MESSAGES: usize = 2;
/// Common PT-BR and English inflection endings, each listed before any shorter ending
/// it contains ("ões" before "s"). Stripping one and
/// searching the stem as an FTS5 prefix lets "contratos" find "contrato"
/// and "programar" find "programador" without a real stemmer.
pub(super) const MEMORY_QUERY_SUFFIXES: &[&str] = &[
    "amentos", "imentos", "amento", "imento", "adoras", "adores", "mente", "adora", "ações",
    "acoes", "ador", "ação", "acao", "ões", "oes", "ão", "ao", "ando", "endo", "indo", "aram",
    "ments", "ings", "ment", "ing", "eram", "iram", "avam", "ados", "adas", "idos", "idas", "ava",
    "ado", "ada", "ido", "ida", "ar", "er", "ir", "ly", "ed", "as", "es", "os", "a", "e", "o", "s",
];
/// A stem shorter than this is too broad as a prefix ("cas*" would match
/// "casamento" for "casa"), so the whole word is searched exactly instead.
pub(super) const MEMORY_QUERY_MIN_STEM_CHARS: usize = 4;
/// Words of 3+ letters too common in PT-BR or English to say anything about which
/// memory is relevant: OR'd into the FTS query they match nearly every row
/// and drown out the one term that matters.
pub(super) const MEMORY_QUERY_STOPWORDS: &[&str] = &[
    "que", "para", "pra", "pro", "com", "uma", "umas", "uns", "por", "pelo", "pela", "pelos",
    "pelas", "das", "dos", "nas", "nos", "num", "numa", "mais", "mas", "como", "foi", "ser", "ter",
    "tem", "tenho", "sou", "era", "não", "nao", "sim", "meu", "meus", "minha", "minhas", "seu",
    "seus", "sua", "suas", "esse", "essa", "esses", "essas", "isso", "este", "esta", "estes",
    "estas", "isto", "aquele", "aquela", "aquilo", "aqui", "ali", "ele", "ela", "eles", "elas",
    "você", "voce", "vocês", "voces", "nós", "lhe", "também", "tambem", "está", "estou", "estão",
    "estao", "são", "sao", "sobre", "quando", "onde", "qual", "quais", "quem", "porque", "pois",
    "então", "entao", "muito", "muita", "até", "ate", "depois", "antes", "ainda", "agora", "hoje",
    "aí", "lumard", "favor", "pode", "poderia", "quero", "queria", "preciso", "the", "and", "for",
    "that", "this", "with", "what", "when", "where", "which", "who", "why", "how", "are", "was",
    "were", "have", "has", "had", "you", "your", "mine", "can", "could", "would", "should", "will",
    "about", "from", "they", "them", "their", "there", "then", "than", "but", "all", "any", "some",
    "more", "very", "just", "now", "today", "please", "want", "need", "does", "did", "its", "his",
    "our", "out", "into", "also", "been", "being",
];

/// Up to `MEMORY_LIMIT` memories matching what the user said in the last
/// `MEMORY_QUERY_USER_MESSAGES` turns of this session, ranked by
/// `memories_fts` (SQLite FTS5 over `memories`, migration
/// `0007_memories_fts.sql`). No recency fallback: topping up with the
/// latest-saved memories put unrelated context in front of the model on
/// every "oi", so a message with no match simply carries no memories.
/// Each memory is redacted and carries its dates and origin, so the model
/// can prefer the newer of two conflicting ones.
pub(super) fn relevant_memories(conn: &rusqlite::Connection, session_id: &str) -> Vec<Value> {
    let recent_user_messages = conn
        .prepare(
            "SELECT content FROM messages WHERE session_id=?1 AND role='user' \
             ORDER BY created_at DESC LIMIT ?2",
        )
        .and_then(|mut statement| {
            statement
                .query_map(
                    params![session_id, MEMORY_QUERY_USER_MESSAGES as i64],
                    |row| row.get::<_, String>(0),
                )?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default();
    let Some(query) = build_fts_query(&recent_user_messages.join("\n")) else {
        return Vec::new();
    };
    conn.prepare(
        "SELECT m.category, m.title, m.content, m.source_session_id, s.channel, m.created_at, m.updated_at, m.id, m.basis \
         FROM memories_fts \
         JOIN memories m ON m.rowid = memories_fts.rowid \
         LEFT JOIN sessions s ON s.id = m.source_session_id \
         WHERE memories_fts MATCH ?1 \
         ORDER BY bm25(memories_fts, 1.0, 5.0, 2.0) LIMIT ?2",
    )
    .and_then(|mut statement| {
        statement
            .query_map(params![query, MEMORY_LIMIT as i64], |row| {
                let source_session_id: Option<String> = row.get(3)?;
                let channel: Option<String> = row.get(4)?;
                let origin = match (channel, source_session_id) {
                    (Some(channel), _) => channel,
                    (None, None) => "manual".to_string(),
                    (None, Some(_)) => tr("desconhecida", "unknown").to_string(),
                };
                // The user's own entries outrank anything Lumard proposed;
                // an inference he confirmed is still an inference.
                let basis = match row.get::<_, Option<String>>(8)?.as_deref() {
                    Some("explicit") => tr("proposta do Lumard a partir das palavras do usuário", "proposed by Lumard from the user's words"),
                    Some("inferred") => tr("inferência do Lumard confirmada pelo usuário", "inferred by Lumard, confirmed by the user"),
                    _ => tr("escrita pelo usuário", "written by the user"),
                };
                Ok(json!({
                    "id": row.get::<_, String>(7)?,
                    "category": row.get::<_, String>(0)?,
                    "title": redact_sensitive_text(&row.get::<_, String>(1)?),
                    "content": redact_sensitive_text(&row.get::<_, String>(2)?),
                    "origin": origin,
                    "basis": basis,
                    "createdAt": local_date_label(&row.get::<_, String>(5)?),
                    "updatedAt": local_date_label(&row.get::<_, String>(6)?),
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
    })
    .unwrap_or_default()
}

/// Searches the approved memory store using delegation context rather than a chat session.
pub(crate) fn relevant_memories_for_text(conn: &rusqlite::Connection, text: &str) -> Vec<Value> {
    let Some(query) = build_fts_query(text) else {
        return Vec::new();
    };
    conn.prepare(
        "SELECT m.category, m.title, m.content, m.basis, m.updated_at \
         FROM memories_fts JOIN memories m ON m.rowid = memories_fts.rowid \
         WHERE memories_fts MATCH ?1 ORDER BY bm25(memories_fts, 1.0, 5.0, 2.0) LIMIT ?2",
    )
    .and_then(|mut statement| {
        statement.query_map(params![query, 6_i64], |row| {
            Ok(json!({
                "category": row.get::<_, String>(0)?,
                "title": redact_sensitive_text(&row.get::<_, String>(1)?),
                "content": redact_sensitive_text(&row.get::<_, String>(2)?),
                "basis": row.get::<_, Option<String>>(3)?.unwrap_or_else(|| "written_by_user".to_string()),
                "updatedAt": local_date_label(&row.get::<_, String>(4)?),
            }))
        })?.collect::<rusqlite::Result<Vec<_>>>()
    }).unwrap_or_default()
}

pub(super) fn local_date_label(timestamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .map(|at| {
            at.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_else(|_| timestamp.chars().take(10).collect())
}

/// Turns free-form user text into a safe FTS5 `MATCH` query: each candidate
/// term (len >= 3 and not in `MEMORY_QUERY_STOPWORDS`) becomes its own
/// escaped double-quoted string — a PT-BR stem searched as a prefix when
/// `pt_br_stem` finds one, the exact word otherwise — OR'd together, so
/// anything the user typed (FTS5 operators like `NOT`/`AND`, column filters,
/// stray quotes) is always a literal search term rather than query syntax.
/// Returns `None` when nothing searchable is left (an empty message, or only
/// stopwords/punctuation).
pub(super) fn build_fts_query(message: &str) -> Option<String> {
    let mut terms = Vec::new();
    let mut seen = HashSet::new();
    for word in message.split(|c: char| !c.is_alphanumeric()) {
        if word.chars().count() < 3 {
            continue;
        }
        // Lowercased before dedup/escaping: unicode61 (FTS5's default
        // tokenizer) already folds case at match time, so "Tarefa" and
        // "TAREFA" would hit the same postings list anyway — keeping both
        // as separate OR terms would just be dead weight in the query.
        let normalized = word.to_lowercase();
        if MEMORY_QUERY_STOPWORDS.contains(&normalized.as_str()) {
            continue;
        }
        let term = match pt_br_stem(&normalized) {
            Some(stem) => format!("\"{}\"*", stem.replace('"', "\"\"")),
            None => format!("\"{}\"", normalized.replace('"', "\"\"")),
        };
        if !seen.insert(term.clone()) {
            continue;
        }
        terms.push(term);
        if terms.len() >= MEMORY_QUERY_MAX_TERMS {
            break;
        }
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" OR "))
    }
}

/// Strips the first `MEMORY_QUERY_SUFFIXES` ending that leaves at
/// least `MEMORY_QUERY_MIN_STEM_CHARS` characters. `None` means no suffix
/// fits, and the word should be matched exactly.
pub(super) fn pt_br_stem(word: &str) -> Option<String> {
    let length = word.chars().count();
    MEMORY_QUERY_SUFFIXES.iter().find_map(|suffix| {
        let stem = word.strip_suffix(suffix)?;
        (length - suffix.chars().count() >= MEMORY_QUERY_MIN_STEM_CHARS).then(|| stem.to_string())
    })
}

#[cfg(test)]
mod memory_search_tests {
    use super::{build_fts_query, pt_br_stem, relevant_memories};
    use rusqlite::params;

    fn test_conn() -> rusqlite::Connection {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = crate::db::open(&dir.path().join("lumard.db")).expect("open db");
        // leak the tempdir so its file outlives this connection
        std::mem::forget(dir);
        conn
    }

    fn insert_memory(
        conn: &rusqlite::Connection,
        id: &str,
        category: &str,
        title: &str,
        content: &str,
    ) {
        conn.execute(
            "INSERT INTO memories (id, category, title, content, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, '2026-01-01T12:00:00Z', ?5)",
            params![id, category, title, content, format!("2026-01-0{id}T12:00:00Z", id = id)],
        )
        .expect("insert memory");
    }

    fn insert_user_message(
        conn: &rusqlite::Connection,
        session_id: &str,
        content: &str,
        created_at: &str,
    ) {
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at) VALUES (?1, ?2, 'user', ?3, ?4)",
            params![crate::util::new_id(), session_id, content, created_at],
        )
        .expect("insert message");
    }

    fn titles(memories: &[serde_json::Value]) -> Vec<&str> {
        memories
            .iter()
            .filter_map(|memory| memory["title"].as_str())
            .collect()
    }

    #[test]
    fn ranks_the_memory_matching_the_latest_user_message_first() {
        let conn = test_conn();
        insert_memory(
            &conn,
            "1",
            "pets",
            "Nome do cachorro",
            "O cachorro da Ana se chama Rex",
        );
        insert_memory(
            &conn,
            "2",
            "trabalho",
            "Reunião semanal",
            "Toda segunda às 9h com o time",
        );
        insert_user_message(
            &conn,
            "session-1",
            "como está o Rex hoje?",
            "2026-01-01T00:00:00Z",
        );

        let memories = relevant_memories(&conn, "session-1");

        assert_eq!(titles(&memories), vec!["Nome do cachorro"]);
    }

    #[test]
    fn brings_no_memories_when_the_message_has_no_match() {
        let conn = test_conn();
        insert_memory(
            &conn,
            "1",
            "pets",
            "Nome do cachorro",
            "O cachorro da Ana se chama Rex",
        );
        insert_user_message(&conn, "session-1", "oi", "2026-01-01T00:00:00Z");

        assert!(relevant_memories(&conn, "session-1").is_empty());
    }

    #[test]
    fn brings_no_memories_with_no_messages_at_all() {
        let conn = test_conn();
        insert_memory(
            &conn,
            "1",
            "pets",
            "Nome do cachorro",
            "O cachorro da Ana se chama Rex",
        );

        assert!(relevant_memories(&conn, "session-without-messages").is_empty());
    }

    #[test]
    fn matches_portuguese_inflections_of_the_same_stem() {
        let conn = test_conn();
        insert_memory(
            &conn,
            "1",
            "identity",
            "Profissão",
            "O usuário trabalha como programador",
        );
        insert_memory(
            &conn,
            "2",
            "project",
            "Contrato Acerto",
            "O contrato com a Acerto vence em março",
        );
        insert_memory(&conn, "3", "pets", "Cachorro", "O Rex gosta de passear");
        insert_user_message(
            &conn,
            "session-1",
            "quero voltar a programar e revisar os contratos",
            "2026-01-01T00:00:00Z",
        );

        let memories = relevant_memories(&conn, "session-1");

        let found = titles(&memories);
        assert!(found.contains(&"Profissão"), "{found:?}");
        assert!(found.contains(&"Contrato Acerto"), "{found:?}");
        assert!(!found.contains(&"Cachorro"), "{found:?}");
    }

    #[test]
    fn a_follow_up_question_still_finds_the_subject_of_the_previous_turn() {
        let conn = test_conn();
        insert_memory(
            &conn,
            "1",
            "project",
            "Contrato Acerto",
            "Entrega combinada para 15 de março",
        );
        insert_memory(&conn, "2", "pets", "Cachorro", "O Rex gosta de passear");
        insert_user_message(
            &conn,
            "session-1",
            "sobre o contrato da Acerto",
            "2026-01-01T00:00:00Z",
        );
        insert_user_message(
            &conn,
            "session-1",
            "qual era a data?",
            "2026-01-01T00:01:00Z",
        );

        let memories = relevant_memories(&conn, "session-1");

        assert_eq!(titles(&memories), vec!["Contrato Acerto"]);
    }

    #[test]
    fn ignores_user_messages_older_than_the_last_two() {
        let conn = test_conn();
        insert_memory(&conn, "1", "pets", "Cachorro", "O Rex gosta de passear");
        insert_user_message(
            &conn,
            "session-1",
            "como está o Rex?",
            "2026-01-01T00:00:00Z",
        );
        insert_user_message(&conn, "session-1", "bom dia", "2026-01-01T00:01:00Z");
        insert_user_message(&conn, "session-1", "tudo certo", "2026-01-01T00:02:00Z");

        assert!(relevant_memories(&conn, "session-1").is_empty());
    }

    #[test]
    fn redacts_credentials_and_carries_dates_and_origin() {
        let conn = test_conn();
        conn.execute(
            "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES ('voice-1', 'Voz', 'voice', 'active', '2026-01-01T12:00:00Z', '2026-01-01T12:00:00Z', '2026-01-01T12:00:00Z')",
            [],
        )
        .expect("insert session");
        conn.execute(
            "INSERT INTO memories (id, category, title, content, source_session_id, created_at, updated_at) VALUES ('1', 'procedure', 'Chave do staging', 'A chave do staging é sk-ant-api03-abcdefghijklmnopqrstuvwxyz', 'voice-1', '2026-01-02T12:00:00Z', '2026-01-05T12:00:00Z')",
            [],
        )
        .expect("insert memory");
        insert_memory(
            &conn,
            "2",
            "procedure",
            "Deploy do staging",
            "Rodar o script de deploy",
        );
        insert_user_message(
            &conn,
            "session-1",
            "qual a chave do staging?",
            "2026-01-01T00:00:00Z",
        );

        let memories = relevant_memories(&conn, "session-1");

        let key = memories
            .iter()
            .find(|memory| memory["title"] == "Chave do staging")
            .expect("key memory");
        assert_eq!(key["content"], "A chave do staging é [REDACTED_KEY]");
        assert_eq!(key["origin"], "voice");
        assert_eq!(key["createdAt"], "2026-01-02");
        assert_eq!(key["updatedAt"], "2026-01-05");
        let deploy = memories
            .iter()
            .find(|memory| memory["title"] == "Deploy do staging")
            .expect("deploy memory");
        assert_eq!(deploy["origin"], "manual");
    }

    #[test]
    fn tells_the_model_who_formulated_each_memory() {
        let conn = test_conn();
        insert_memory(&conn, "1", "pets", "Cachorro Rex", "O Rex gosta de passear");
        insert_memory(
            &conn,
            "2",
            "pets",
            "Ração do Rex",
            "O Rex come ração sem frango",
        );
        conn.execute("UPDATE memories SET basis = 'inferred' WHERE id = '2'", [])
            .expect("mark inferred");
        insert_user_message(&conn, "session-1", "e o Rex?", "2026-01-01T00:00:00Z");

        let memories = relevant_memories(&conn, "session-1");

        let basis_of = |id: &str| {
            memories
                .iter()
                .find(|memory| memory["id"] == id)
                .map(|memory| memory["basis"].clone())
                .expect("memory present")
        };
        assert_eq!(basis_of("1"), "escrita pelo usuário");
        assert_eq!(
            basis_of("2"),
            "inferência do Lumard confirmada pelo usuário"
        );
    }

    #[test]
    fn builds_an_or_query_of_stems_and_exact_words() {
        let query =
            build_fts_query("Lembra que minha esposa se chama Ana?").expect("expected terms");
        assert_eq!(query, "\"lembr\"* OR \"espos\"* OR \"cham\"* OR \"ana\"");
    }

    #[test]
    fn stems_common_portuguese_endings_but_never_below_four_letters() {
        assert_eq!(pt_br_stem("contratos").as_deref(), Some("contrat"));
        assert_eq!(pt_br_stem("reuniões").as_deref(), Some("reuni"));
        assert_eq!(pt_br_stem("reunião").as_deref(), Some("reuni"));
        assert_eq!(pt_br_stem("pagamentos").as_deref(), Some("pagament"));
        assert_eq!(pt_br_stem("programar").as_deref(), Some("program"));
        assert_eq!(pt_br_stem("casa"), None);
        assert_eq!(pt_br_stem("rex"), None);
    }

    #[test]
    fn drops_short_stopwords_and_punctuation() {
        let query = build_fts_query("e a o de um Rex?").expect("expected at least one term");
        assert_eq!(query, "\"rex\"");
    }

    #[test]
    fn drops_common_portuguese_words_of_three_letters_or_more() {
        let query = build_fts_query("Você pode ver para mim como está a reunião com o Pedro?")
            .expect("expected terms");
        assert_eq!(query, "\"ver\" OR \"mim\" OR \"reuni\"* OR \"pedr\"*");
        assert_eq!(build_fts_query("que isso, não é para hoje"), None);
    }

    #[test]
    fn returns_none_for_unsearchable_input() {
        assert_eq!(build_fts_query(""), None);
        assert_eq!(build_fts_query("a e o"), None);
    }

    #[test]
    fn neutralizes_fts5_operators_and_quotes_as_literal_terms() {
        let query = build_fts_query("NOT \"malicious\" OR title:secret").expect("expected terms");
        // Every term stays double-quoted (a literal FTS5 string), including
        // "NOT" itself and the embedded quote around "malicious" — none of
        // it is interpreted as FTS5 query syntax. ("OR" is 2 characters, so
        // the length filter drops it before it ever becomes a term.)
        assert_eq!(query, "\"not\" OR \"maliciou\"* OR \"titl\"* OR \"secret\"");
    }

    #[test]
    fn deduplicates_repeated_terms_and_shared_stems() {
        let query = build_fts_query("tarefa tarefa TAREFA tarefas").expect("expected terms");
        assert_eq!(query, "\"taref\"*");
    }

    #[test]
    fn hostile_queries_do_not_break_the_search() {
        let conn = test_conn();
        insert_memory(&conn, "1", "pets", "Cachorro", "O Rex gosta de passear");
        insert_user_message(
            &conn,
            "session-1",
            "NOT \"Rex\" OR title:* AND (cachorros)",
            "2026-01-01T00:00:00Z",
        );

        assert_eq!(
            titles(&relevant_memories(&conn, "session-1")),
            vec!["Cachorro"]
        );
    }
}
