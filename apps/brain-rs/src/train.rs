use crate::dataset::{labels_of, Sample};
use crate::features::{extract, DIM};
use crate::model::{softmax, IntentModel};

#[derive(Debug, Clone)]
pub struct TrainConfig {
    pub epochs: usize,
    pub learning_rate: f32,
    pub l2: f32,
    pub seed: u64,
}

impl Default for TrainConfig {
    fn default() -> Self {
        TrainConfig {
            epochs: 120,
            learning_rate: 0.8,
            l2: 1e-5,
            seed: 7,
        }
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn shuffle<T>(items: &mut [T], rng: &mut Rng) {
    for index in (1..items.len()).rev() {
        items.swap(index, (rng.next() % (index as u64 + 1)) as usize);
    }
}

/// SGD on softmax cross-entropy, class-weighted so the long tail of rare
/// intents isn't drowned by "chat".
pub fn train(samples: &[Sample], labels: Vec<String>, config: &TrainConfig) -> IntentModel {
    let mut model = IntentModel::new(labels);
    let index_of = |label: &str| model.labels.iter().position(|candidate| candidate == label);
    let encoded: Vec<(Vec<(u32, f32)>, usize)> = samples
        .iter()
        .filter_map(|sample| Some((extract(&sample.text), index_of(&sample.label)?)))
        .collect();
    let classes = model.labels.len();
    let mut counts = vec![0usize; classes];
    for (_, label) in &encoded {
        counts[*label] += 1;
    }
    let class_weight: Vec<f32> = counts
        .iter()
        .map(|count| encoded.len() as f32 / (classes as f32 * (*count).max(1) as f32))
        .collect();
    let mut order: Vec<usize> = (0..encoded.len()).collect();
    let mut rng = Rng(config.seed.max(1));
    for epoch in 0..config.epochs {
        shuffle(&mut order, &mut rng);
        let rate = config.learning_rate / (1.0 + epoch as f32 * 0.04);
        for &position in &order {
            let (features, gold) = &encoded[position];
            let probabilities = softmax(&model.logits(features));
            for (label, probability) in probabilities.iter().enumerate() {
                let target = if label == *gold { 1.0 } else { 0.0 };
                let gradient = (probability - target) * class_weight[*gold];
                let row = &mut model.weights[label * DIM..(label + 1) * DIM];
                for (index, value) in features {
                    let weight = &mut row[*index as usize];
                    *weight -= rate * (gradient * value + config.l2 * *weight);
                }
                model.bias[label] -= rate * gradient;
            }
        }
    }
    model
}

/// Out-of-fold logits from stratified k-fold: honest estimates of how the
/// model behaves on phrases it hasn't seen, used both to report accuracy and
/// to fit the confidence temperature.
pub fn out_of_fold(
    samples: &[Sample],
    labels: &[String],
    folds: usize,
    config: &TrainConfig,
) -> Vec<(usize, Vec<f32>)> {
    let mut by_label: Vec<Vec<usize>> = vec![vec![]; labels.len()];
    for (position, sample) in samples.iter().enumerate() {
        if let Some(label) = labels
            .iter()
            .position(|candidate| *candidate == sample.label)
        {
            by_label[label].push(position);
        }
    }
    let mut fold_of = vec![0usize; samples.len()];
    for positions in &by_label {
        for (turn, position) in positions.iter().enumerate() {
            fold_of[*position] = turn % folds;
        }
    }
    let mut results = Vec::new();
    for fold in 0..folds {
        let training: Vec<Sample> = samples
            .iter()
            .enumerate()
            .filter(|(position, _)| fold_of[*position] != fold)
            .map(|(_, sample)| sample.clone())
            .collect();
        let model = train(&training, labels.to_vec(), config);
        for (position, sample) in samples.iter().enumerate() {
            if fold_of[position] == fold {
                if let Some(gold) = labels
                    .iter()
                    .position(|candidate| *candidate == sample.label)
                {
                    results.push((gold, model.logits(&extract(&sample.text))));
                }
            }
        }
    }
    results
}

/// Picks the temperature that minimises negative log-likelihood on held-out
/// logits, so a reported 0.9 means roughly 90% right.
pub fn fit_temperature(held_out: &[(usize, Vec<f32>)]) -> f32 {
    let mut best = (f32::INFINITY, 1.0);
    let mut temperature = 0.2;
    while temperature <= 6.0 {
        let loss: f32 = held_out
            .iter()
            .map(|(gold, logits)| {
                let scaled: Vec<f32> = logits.iter().map(|logit| logit / temperature).collect();
                -softmax(&scaled)[*gold].max(1e-9).ln()
            })
            .sum::<f32>()
            / held_out.len().max(1) as f32;
        if loss < best.0 {
            best = (loss, temperature);
        }
        temperature += 0.05;
    }
    best.1
}

pub fn train_calibrated(samples: &[Sample], config: &TrainConfig) -> IntentModel {
    let labels = labels_of(samples);
    let folds = 5.min(samples.len().max(1));
    let held_out = out_of_fold(samples, &labels, folds, config);
    let mut model = train(samples, labels, config);
    model.temperature = fit_temperature(&held_out);
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(text: &str, label: &str) -> Sample {
        Sample {
            text: text.into(),
            label: label.into(),
        }
    }

    fn tiny() -> Vec<Sample> {
        vec![
            sample("toca back in black", "music"),
            sample("bota pink floyd", "music"),
            sample("toque hotel california", "music"),
            sample("abre o discord", "app"),
            sample("abre o firefox", "app"),
            sample("inicia o obsidian", "app"),
        ]
    }

    #[test]
    fn learns_a_trivially_separable_set_and_generalises_slightly() {
        let samples = tiny();
        let model = train(&samples, labels_of(&samples), &TrainConfig::default());
        assert_eq!(model.predict("toca queen").label, "music");
        assert_eq!(model.predict("abre o chrome").label, "app");
    }

    #[test]
    fn training_is_deterministic() {
        let samples = tiny();
        let a = train(&samples, labels_of(&samples), &TrainConfig::default());
        let b = train(&samples, labels_of(&samples), &TrainConfig::default());
        assert_eq!(a.weights, b.weights);
    }

    #[test]
    fn save_and_load_round_trip_predictions() {
        let samples = tiny();
        let model = train_calibrated(&samples, &TrainConfig::default());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.model.json");
        model.save(&path).unwrap();
        let loaded = IntentModel::load(&path).unwrap();
        let before = model.predict("abre o discord");
        let after = loaded.predict("abre o discord");
        assert_eq!(before.label, after.label);
        assert!((before.confidence - after.confidence).abs() < 1e-4);
    }
}
