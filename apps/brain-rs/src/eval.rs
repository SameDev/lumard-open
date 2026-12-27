use std::collections::BTreeMap;

use crate::dataset::Sample;
use crate::model::{softmax, IntentModel};

pub struct Report {
    pub total: usize,
    pub correct: usize,
    pub per_label: BTreeMap<String, (usize, usize)>,
    pub mistakes: Vec<(String, String, String, f32)>,
    pub gated: Vec<(f32, usize, usize)>,
}

const THRESHOLDS: [f32; 4] = [0.5, 0.7, 0.8, 0.9];

fn build(rows: Vec<(String, String, String, f32)>) -> Report {
    let mut per_label: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut mistakes = Vec::new();
    let mut correct = 0;
    for (text, gold, predicted, confidence) in &rows {
        let entry = per_label.entry(gold.clone()).or_insert((0, 0));
        entry.1 += 1;
        if gold == predicted {
            entry.0 += 1;
            correct += 1;
        } else {
            mistakes.push((text.clone(), gold.clone(), predicted.clone(), *confidence));
        }
    }
    let gated = THRESHOLDS
        .iter()
        .map(|threshold| {
            let answered: Vec<_> = rows.iter().filter(|row| row.3 >= *threshold).collect();
            let right = answered.iter().filter(|row| row.1 == row.2).count();
            (*threshold, answered.len(), right)
        })
        .collect();
    Report {
        total: rows.len(),
        correct,
        per_label,
        mistakes,
        gated,
    }
}

pub fn on_test_set(model: &IntentModel, samples: &[Sample]) -> Report {
    build(
        samples
            .iter()
            .map(|sample| {
                let prediction = model.predict(&sample.text);
                (
                    sample.text.clone(),
                    sample.label.clone(),
                    prediction.label,
                    prediction.confidence,
                )
            })
            .collect(),
    )
}

pub fn on_out_of_fold(
    samples: &[Sample],
    labels: &[String],
    held_out: &[(usize, Vec<f32>)],
    temperature: f32,
) -> Report {
    let known: Vec<&Sample> = samples
        .iter()
        .filter(|sample| labels.contains(&sample.label))
        .collect();
    let mut by_gold: BTreeMap<usize, Vec<&Sample>> = BTreeMap::new();
    for sample in known {
        let gold = labels
            .iter()
            .position(|label| *label == sample.label)
            .unwrap_or(0);
        by_gold.entry(gold).or_default().push(sample);
    }
    // out_of_fold emits rows fold by fold, so texts can't be zipped back; the
    // aggregate numbers are what matters here.
    let rows = held_out
        .iter()
        .map(|(gold, logits)| {
            let scaled: Vec<f32> = logits.iter().map(|logit| logit / temperature).collect();
            let probabilities = softmax(&scaled);
            let (best, confidence) = probabilities
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(index, value)| (index, *value))
                .unwrap_or((0, 0.0));
            (
                String::new(),
                labels[*gold].clone(),
                labels[best].clone(),
                confidence,
            )
        })
        .collect();
    build(rows)
}

pub fn print(title: &str, report: &Report, show_mistakes: bool) {
    println!(
        "\n== {title}: {}/{} = {:.1}%",
        report.correct,
        report.total,
        100.0 * report.correct as f32 / report.total.max(1) as f32
    );
    for (label, (right, total)) in &report.per_label {
        println!("  {label:<14} {right}/{total}");
    }
    println!("  confiança mínima -> responde / acerta:");
    for (threshold, answered, right) in &report.gated {
        println!(
            "    >= {threshold:.1}: cobre {answered}/{} ({:.0}%), acerta {right}/{answered}",
            report.total,
            100.0 * *answered as f32 / report.total.max(1) as f32
        );
    }
    if show_mistakes {
        for (text, gold, predicted, confidence) in &report.mistakes {
            println!("  MISS conf={confidence:.2} gold={gold} pred={predicted} | {text}");
        }
    }
}

/// For a two-way sensitive/public head the two mistakes aren't equal: calling
/// something sensitive "public" lets it leave the machine. This reports, per
/// threshold on P(public), how many sensitive phrases would be wrongly let
/// through and how many public ones would be needlessly kept local.
pub fn public_gate(
    labels: &[String],
    held_out: &[(usize, Vec<f32>)],
    temperature: f32,
) -> Vec<(f32, usize, usize, usize, usize)> {
    let Some(public) = labels.iter().position(|label| label == "public") else {
        return vec![];
    };
    let rows: Vec<(bool, f32)> = held_out
        .iter()
        .map(|(gold, logits)| {
            let scaled: Vec<f32> = logits.iter().map(|logit| logit / temperature).collect();
            (*gold == public, softmax(&scaled)[public])
        })
        .collect();
    let truly_sensitive = rows.iter().filter(|(is_public, _)| !is_public).count();
    let truly_public = rows.len() - truly_sensitive;
    [0.5f32, 0.7, 0.8, 0.9, 0.95, 0.98]
        .iter()
        .map(|threshold| {
            let allowed: Vec<&(bool, f32)> = rows.iter().filter(|(_, p)| p >= threshold).collect();
            let leaks = allowed.iter().filter(|(is_public, _)| !is_public).count();
            let public_allowed = allowed.len() - leaks;
            (
                *threshold,
                leaks,
                truly_sensitive,
                public_allowed,
                truly_public,
            )
        })
        .collect()
}
