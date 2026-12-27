use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub text: String,
    pub label: String,
}

/// What a model is trained to answer: which intent the phrase carries, which
/// tier of model it needs, or whether it may leave the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head {
    Intent,
    Tier,
    Sensitivity,
}

impl Head {
    pub fn parse(name: &str) -> Option<Head> {
        match name {
            "intent" => Some(Head::Intent),
            "tier" => Some(Head::Tier),
            "sensitivity" => Some(Head::Sensitivity),
            _ => None,
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            Head::Intent => "intent.model.json",
            Head::Tier => "tier.model.json",
            Head::Sensitivity => "sensitivity.model.json",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    text: String,
    label: String,
    tier: Option<String>,
    sensitivity: Option<String>,
    review_status: Option<String>,
}

/// JSONL with `text`, `label` (intent) and optional `tier`/`sensitivity`. Rows carrying a `reviewStatus` other than
/// `approved` are skipped unless `include_unreviewed`: unreviewed labels come
/// from whatever the assistant happened to do, mistakes included.
pub fn load(path: &Path, include_unreviewed: bool, head: Head) -> std::io::Result<Vec<Sample>> {
    let mut samples = Vec::new();
    for line in std::fs::read_to_string(path)?.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let row: Row = serde_json::from_str(line).map_err(std::io::Error::other)?;
        let reviewed = row
            .review_status
            .as_deref()
            .is_none_or(|status| status == "approved");
        let label = match head {
            Head::Intent => Some(row.label),
            Head::Tier => row.tier,
            Head::Sensitivity => row.sensitivity,
        };
        if let (true, Some(label)) = (reviewed || include_unreviewed, label) {
            samples.push(Sample {
                text: row.text,
                label,
            });
        }
    }
    Ok(samples)
}

pub fn labels_of(samples: &[Sample]) -> Vec<String> {
    let mut labels: Vec<String> = samples.iter().map(|sample| sample.label.clone()).collect();
    labels.sort();
    labels.dedup();
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_unreviewed_rows_by_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rows.jsonl");
        std::fs::write(
            &path,
            "{\"text\":\"a\",\"label\":\"x\"}\n{\"text\":\"b\",\"label\":\"y\",\"reviewStatus\":\"pending\"}\n{\"text\":\"c\",\"label\":\"y\",\"reviewStatus\":\"approved\"}\n",
        )
        .unwrap();
        assert_eq!(load(&path, false, Head::Intent).unwrap().len(), 2);
        assert_eq!(load(&path, true, Head::Intent).unwrap().len(), 3);
    }
}
