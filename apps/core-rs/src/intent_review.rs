use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::util::now;

const TIERS: [&str; 3] = ["direct", "fast", "reasoning"];
const SENSITIVITIES: [&str; 2] = ["public", "sensitive"];
const MAX_LABEL_CHARS: usize = 40;

pub enum Action {
    Approve,
    Reject,
}

pub struct Review {
    pub action: Action,
    pub label: Option<String>,
    pub tier: Option<String>,
    pub sensitivity: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReviewError {
    NotFound,
    InvalidLabel,
    InvalidTier,
    InvalidSensitivity,
    NoLabel,
}

fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.chars().count() <= MAX_LABEL_CHARS
        && label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Least confident first: those are the samples where the user's answer
/// teaches the model the most.
pub fn pending(conn: &Connection, limit: usize) -> rusqlite::Result<Value> {
    let mut statement = conn.prepare(
        "SELECT id, text, channel, predicted_label, predicted_confidence, predicted_tier, predicted_tier_confidence, predicted_sensitivity, public_probability, created_at FROM intent_samples WHERE review_status = 'pending' ORDER BY COALESCE(predicted_confidence, 0) ASC, created_at DESC LIMIT ?1",
    )?;
    let samples = statement
        .query_map(params![limit as i64], |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "text": row.get::<_, String>(1)?,
                "channel": row.get::<_, String>(2)?,
                "predictedLabel": row.get::<_, Option<String>>(3)?,
                "predictedConfidence": row.get::<_, Option<f64>>(4)?,
                "predictedTier": row.get::<_, Option<String>>(5)?,
                "predictedTierConfidence": row.get::<_, Option<f64>>(6)?,
                "predictedSensitivity": row.get::<_, Option<String>>(7)?,
                "publicProbability": row.get::<_, Option<f64>>(8)?,
                "createdAt": row.get::<_, String>(9)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({
        "samples": samples,
        "counts": counts(conn)?,
        "labels": labels(conn)?,
        "tiers": TIERS,
        "sensitivities": SENSITIVITIES,
    }))
}

fn counts(conn: &Connection) -> rusqlite::Result<Value> {
    let mut statement =
        conn.prepare("SELECT review_status, COUNT(*) FROM intent_samples GROUP BY review_status")?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let count = |status: &str| {
        rows.iter()
            .find(|(name, _)| name == status)
            .map_or(0, |(_, total)| *total)
    };
    Ok(json!({
        "pending": count("pending"),
        "approved": count("approved"),
        "rejected": count("rejected"),
    }))
}

fn labels(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare(
        "SELECT label FROM (SELECT predicted_label AS label FROM intent_samples UNION SELECT label FROM intent_samples) WHERE label IS NOT NULL AND label != '' ORDER BY label",
    )?;
    let labels = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(labels)
}

pub fn review(conn: &Connection, id: &str, review: Review) -> Result<(), ReviewError> {
    let stored = conn
        .query_row(
            "SELECT predicted_label, predicted_tier, predicted_sensitivity FROM intent_samples WHERE id = ?1",
            params![id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|_| ReviewError::NotFound)?
        .ok_or(ReviewError::NotFound)?;
    let reviewed_at = now();
    if let Action::Reject = review.action {
        conn.execute(
            "UPDATE intent_samples SET review_status = 'rejected', reviewed_at = ?2 WHERE id = ?1",
            params![id, reviewed_at],
        )
        .map_err(|_| ReviewError::NotFound)?;
        return Ok(());
    }
    if review
        .label
        .as_deref()
        .is_some_and(|label| !valid_label(label))
    {
        return Err(ReviewError::InvalidLabel);
    }
    if review
        .tier
        .as_deref()
        .is_some_and(|tier| !TIERS.contains(&tier))
    {
        return Err(ReviewError::InvalidTier);
    }
    if review
        .sensitivity
        .as_deref()
        .is_some_and(|value| !SENSITIVITIES.contains(&value))
    {
        return Err(ReviewError::InvalidSensitivity);
    }
    let label = review.label.or(stored.0).ok_or(ReviewError::NoLabel)?;
    let tier = review.tier.or(stored.1);
    let sensitivity = review.sensitivity.or(stored.2);
    conn.execute(
        "UPDATE intent_samples SET label = ?2, reviewed_tier = ?3, reviewed_sensitivity = ?4, label_source = 'review', review_status = 'approved', reviewed_at = ?5 WHERE id = ?1",
        params![id, label, tier, sensitivity, reviewed_at],
    )
    .map_err(|_| ReviewError::NotFound)?;
    Ok(())
}

/// JSONL in the shape `lumard_brain::dataset::load` reads.
pub fn export_approved(conn: &Connection) -> rusqlite::Result<String> {
    let mut statement = conn.prepare(
        "SELECT text, label, reviewed_tier, reviewed_sensitivity FROM intent_samples WHERE review_status = 'approved' AND label IS NOT NULL ORDER BY reviewed_at, id",
    )?;
    let lines = statement
        .query_map([], |row| {
            let mut line = json!({
                "text": row.get::<_, String>(0)?,
                "label": row.get::<_, String>(1)?,
                "labelSource": "review",
                "reviewStatus": "approved",
            });
            if let Some(tier) = row.get::<_, Option<String>>(2)? {
                line["tier"] = json!(tier);
            }
            if let Some(sensitivity) = row.get::<_, Option<String>>(3)? {
                line["sensitivity"] = json!(sensitivity);
            }
            Ok(line.to_string())
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(lines.iter().map(|line| format!("{line}\n")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&dir.path().join("lumard.db")).unwrap();
        std::mem::forget(dir);
        conn
    }

    fn insert(conn: &Connection, id: &str, text: &str, label: &str, confidence: f64) {
        conn.execute(
            "INSERT INTO intent_samples (id, channel, text, label_source, predicted_label, predicted_confidence, predicted_tier, predicted_sensitivity, review_status, created_at) VALUES (?1,'chat',?2,'unlabeled',?3,?4,'fast','sensitive','pending','2026-10-16T10:00:00Z')",
            params![id, text, label, confidence],
        )
        .unwrap();
    }

    fn approve(label: Option<&str>, tier: Option<&str>, sensitivity: Option<&str>) -> Review {
        Review {
            action: Action::Approve,
            label: label.map(String::from),
            tier: tier.map(String::from),
            sensitivity: sensitivity.map(String::from),
        }
    }

    #[test]
    fn lists_the_least_confident_sample_first() {
        let conn = conn();
        insert(&conn, "a", "toca algo", "play_track", 0.9);
        insert(&conn, "b", "faz aquilo", "chat", 0.3);
        let listed = pending(&conn, 10).unwrap();
        assert_eq!(listed["samples"][0]["id"], "b");
        assert_eq!(listed["counts"]["pending"], 2);
        assert_eq!(listed["labels"], json!(["chat", "play_track"]));
    }

    #[test]
    fn approving_without_changes_keeps_the_prediction() {
        let conn = conn();
        insert(&conn, "a", "toca algo", "play_track", 0.9);
        review(&conn, "a", approve(None, None, None)).unwrap();
        let exported = export_approved(&conn).unwrap();
        let line: Value = serde_json::from_str(exported.trim()).unwrap();
        assert_eq!(line["label"], "play_track");
        assert_eq!(line["tier"], "fast");
        assert_eq!(line["sensitivity"], "sensitive");
        assert_eq!(line["reviewStatus"], "approved");
        assert_eq!(pending(&conn, 10).unwrap()["samples"], json!([]));
    }

    #[test]
    fn a_correction_replaces_the_label_but_keeps_what_the_model_predicted() {
        let conn = conn();
        insert(&conn, "a", "abre o terminal", "chat", 0.4);
        review(
            &conn,
            "a",
            approve(Some("agent"), Some("reasoning"), Some("public")),
        )
        .unwrap();
        let (label, predicted, tier): (String, String, String) = conn
            .query_row(
                "SELECT label, predicted_label, reviewed_tier FROM intent_samples WHERE id = 'a'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (label.as_str(), predicted.as_str(), tier.as_str()),
            ("agent", "chat", "reasoning")
        );
    }

    #[test]
    fn a_rejected_sample_never_reaches_the_export() {
        let conn = conn();
        insert(&conn, "a", "bla", "chat", 0.4);
        review(
            &conn,
            "a",
            Review {
                action: Action::Reject,
                label: None,
                tier: None,
                sensitivity: None,
            },
        )
        .unwrap();
        assert_eq!(export_approved(&conn).unwrap(), "");
        assert_eq!(pending(&conn, 10).unwrap()["counts"]["rejected"], 1);
    }

    #[test]
    fn refuses_invalid_values_and_unknown_samples() {
        let conn = conn();
        insert(&conn, "a", "bla", "chat", 0.4);
        assert_eq!(
            review(&conn, "a", approve(Some("Not Valid"), None, None)),
            Err(ReviewError::InvalidLabel)
        );
        assert_eq!(
            review(&conn, "a", approve(None, Some("huge"), None)),
            Err(ReviewError::InvalidTier)
        );
        assert_eq!(
            review(&conn, "a", approve(None, None, Some("secret"))),
            Err(ReviewError::InvalidSensitivity)
        );
        assert_eq!(
            review(&conn, "zzz", approve(None, None, None)),
            Err(ReviewError::NotFound)
        );
        assert_eq!(pending(&conn, 10).unwrap()["counts"]["pending"], 1);
    }
}
