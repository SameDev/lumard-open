use std::path::Path;
use std::sync::OnceLock;

use lumard_brain::dataset::Head;
use lumard_brain::model::IntentModel;
use rusqlite::{params, Connection};

use crate::util::{new_id, now};

const MAX_TEXT_CHARS: usize = 1_000;
/// Only a confident "public" lets a message be treated as public; anything
/// less counts as sensitive, because the costly mistake is the leak.
const PUBLIC_THRESHOLD: f64 = 0.95;

struct ShadowModels {
    intent: IntentModel,
    tier: Option<IntentModel>,
    sensitivity: Option<IntentModel>,
    version: String,
}

static MODELS: OnceLock<Option<ShadowModels>> = OnceLock::new();

fn modified_secs(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Loads the models once at startup from `dir`. The intent model is required;
/// tier and sensitivity are optional. A missing intent model just leaves
/// shadow mode off; nothing else in the Core depends on it.
pub fn init(dir: &Path) {
    let intent_path = dir.join(Head::Intent.file_name());
    let loaded = IntentModel::load(&intent_path).ok().map(|intent| {
        let optional = |head: Head| IntentModel::load(&dir.join(head.file_name())).ok();
        let stamp = [Head::Intent, Head::Tier, Head::Sensitivity]
            .iter()
            .map(|head| modified_secs(&dir.join(head.file_name())).to_string())
            .collect::<Vec<_>>()
            .join("-");
        ShadowModels {
            intent,
            tier: optional(Head::Tier),
            sensitivity: optional(Head::Sensitivity),
            version: format!("heads@{stamp}"),
        }
    });
    match &loaded {
        Some(models) => tracing::info!(
            version = %models.version,
            tier = models.tier.is_some(),
            sensitivity = models.sensitivity.is_some(),
            "modo sombra de intenção ativo"
        ),
        None => {
            tracing::info!(path = %dir.display(), "modo sombra de intenção desligado (modelo não encontrado)")
        }
    }
    let _ = MODELS.set(loaded);
}

fn skipped(text: &str) -> bool {
    let text = text.trim();
    text.is_empty()
        || text.chars().count() > MAX_TEXT_CHARS
        || text.starts_with("Leia a saída do terminal ")
        || text.starts_with("Read the output of terminal ")
}

/// Shadow mode: predicts the intent of a user message and stores the guess in
/// `intent_samples` for later review. It never changes what the assistant does.
pub fn record_user_message(conn: &Connection, message_id: &str, session_id: &str, text: &str) {
    let Some(Some(models)) = MODELS.get() else {
        return;
    };
    if skipped(text) {
        return;
    }
    let channel: Option<String> = conn
        .query_row(
            "SELECT channel FROM sessions WHERE id=?1",
            params![session_id],
            |row| row.get(0),
        )
        .ok();
    let Some(channel) = channel.filter(|channel| channel != "system") else {
        return;
    };
    let intent = models.intent.predict(text);
    let tier = models.tier.as_ref().map(|model| model.predict(text));
    let public_probability = models.sensitivity.as_ref().and_then(|model| {
        model
            .predict(text)
            .probabilities
            .into_iter()
            .find(|(label, _)| label == "public")
            .map(|(_, probability)| f64::from(probability))
    });
    let predicted_sensitivity = public_probability.map(|probability| {
        if probability >= PUBLIC_THRESHOLD {
            "public"
        } else {
            "sensitive"
        }
    });
    let _ = conn.execute(
        "INSERT OR IGNORE INTO intent_samples (id, message_id, session_id, channel, text, label, label_source, predicted_label, predicted_confidence, model_version, review_status, created_at, predicted_tier, predicted_tier_confidence, predicted_sensitivity, public_probability) VALUES (?1,?2,?3,?4,?5,NULL,'unlabeled',?6,?7,?8,'pending',?9,?10,?11,?12,?13)",
        params![
            new_id(),
            message_id,
            session_id,
            channel,
            text.trim(),
            intent.label,
            f64::from(intent.confidence),
            models.version,
            now(),
            tier.as_ref().map(|prediction| prediction.label.clone()),
            tier.as_ref().map(|prediction| f64::from(prediction.confidence)),
            predicted_sensitivity,
            public_probability
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_blank_long_and_synthetic_messages() {
        assert!(skipped("   "));
        assert!(skipped(&"a".repeat(MAX_TEXT_CHARS + 1)));
        assert!(skipped("Leia a saída do terminal abc e resuma"));
        assert!(!skipped("toca back in black"));
    }

    #[test]
    fn records_a_prediction_without_touching_anything_else() {
        use lumard_brain::dataset::Sample;
        use lumard_brain::train::{train, TrainConfig};

        let samples = vec![
            Sample {
                text: "toca back in black".into(),
                label: "play_track".into(),
            },
            Sample {
                text: "bota pink floyd".into(),
                label: "play_track".into(),
            },
            Sample {
                text: "abre o discord".into(),
                label: "open_app".into(),
            },
            Sample {
                text: "abre o firefox".into(),
                label: "open_app".into(),
            },
        ];
        let model = train(
            &samples,
            vec!["open_app".into(), "play_track".into()],
            &TrainConfig::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        model.save(&dir.path().join("intent.model.json")).unwrap();
        let tier_samples = vec![
            Sample {
                text: "toca back in black".into(),
                label: "direct".into(),
            },
            Sample {
                text: "bota pink floyd".into(),
                label: "direct".into(),
            },
            Sample {
                text: "abre o discord".into(),
                label: "direct".into(),
            },
            Sample {
                text: "explica a fundo a arquitetura".into(),
                label: "reasoning".into(),
            },
            Sample {
                text: "analisa os prós e contras".into(),
                label: "reasoning".into(),
            },
        ];
        train(
            &tier_samples,
            vec!["direct".into(), "reasoning".into()],
            &TrainConfig::default(),
        )
        .save(&dir.path().join("tier.model.json"))
        .unwrap();
        init(dir.path());

        let conn = crate::db::open(&dir.path().join("test.db")).unwrap();
        conn.execute(
            "INSERT INTO sessions (id,title,channel,project_id,status,started_at,created_at,updated_at) VALUES ('s1','t','voice',NULL,'active','x','x','x')",
            [],
        )
        .unwrap();
        record_user_message(&conn, "m1", "s1", "toca queen");
        record_user_message(&conn, "m1", "s1", "toca queen");
        record_user_message(&conn, "m2", "s1", "   ");

        let rows: Vec<(String, String, String, String)> = conn
            .prepare(
                "SELECT channel, predicted_label, label_source, review_status FROM intent_samples",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            vec![(
                "voice".into(),
                "play_track".into(),
                "unlabeled".into(),
                "pending".into()
            )]
        );
    }
}
