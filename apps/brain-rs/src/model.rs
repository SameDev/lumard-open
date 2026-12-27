use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::features::{extract, DIM};

#[derive(Debug, Clone)]
pub struct Prediction {
    pub label: String,
    pub confidence: f32,
    pub probabilities: Vec<(String, f32)>,
}

/// Multinomial logistic regression over hashed text features.
#[derive(Debug, Clone)]
pub struct IntentModel {
    pub labels: Vec<String>,
    pub weights: Vec<f32>,
    pub bias: Vec<f32>,
    pub temperature: f32,
}

#[derive(Serialize, Deserialize)]
struct SavedModel {
    labels: Vec<String>,
    dim: usize,
    temperature: f32,
    bias: Vec<f32>,
    sparse_weights: Vec<Vec<(u32, f32)>>,
}

pub fn softmax(logits: &[f32]) -> Vec<f32> {
    let max = logits.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = logits.iter().map(|logit| (logit - max).exp()).collect();
    let total: f32 = exps.iter().sum();
    exps.into_iter().map(|value| value / total).collect()
}

impl IntentModel {
    pub fn new(labels: Vec<String>) -> Self {
        let count = labels.len();
        IntentModel {
            labels,
            weights: vec![0.0; count * DIM],
            bias: vec![0.0; count],
            temperature: 1.0,
        }
    }

    pub fn logits(&self, features: &[(u32, f32)]) -> Vec<f32> {
        (0..self.labels.len())
            .map(|label| {
                let row = &self.weights[label * DIM..(label + 1) * DIM];
                self.bias[label]
                    + features
                        .iter()
                        .map(|(index, value)| row[*index as usize] * value)
                        .sum::<f32>()
            })
            .collect()
    }

    pub fn probabilities(&self, features: &[(u32, f32)]) -> Vec<f32> {
        let scaled: Vec<f32> = self
            .logits(features)
            .into_iter()
            .map(|logit| logit / self.temperature)
            .collect();
        softmax(&scaled)
    }

    pub fn predict(&self, text: &str) -> Prediction {
        let probabilities = self.probabilities(&extract(text));
        let (best, confidence) = probabilities
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(index, value)| (index, *value))
            .unwrap_or((0, 0.0));
        let mut ranked: Vec<(String, f32)> =
            self.labels.iter().cloned().zip(probabilities).collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        Prediction {
            label: self.labels[best].clone(),
            confidence,
            probabilities: ranked,
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let sparse_weights = (0..self.labels.len())
            .map(|label| {
                self.weights[label * DIM..(label + 1) * DIM]
                    .iter()
                    .enumerate()
                    .filter(|(_, weight)| weight.abs() > 1e-6)
                    .map(|(index, weight)| (index as u32, *weight))
                    .collect()
            })
            .collect();
        let saved = SavedModel {
            labels: self.labels.clone(),
            dim: DIM,
            temperature: self.temperature,
            bias: self.bias.clone(),
            sparse_weights,
        };
        std::fs::write(
            path,
            serde_json::to_vec(&saved).map_err(std::io::Error::other)?,
        )
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        let saved: SavedModel =
            serde_json::from_slice(&std::fs::read(path)?).map_err(std::io::Error::other)?;
        if saved.dim != DIM {
            return Err(std::io::Error::other(
                "modelo treinado com outra dimensão de features",
            ));
        }
        let mut model = IntentModel::new(saved.labels);
        model.bias = saved.bias;
        model.temperature = saved.temperature;
        for (label, row) in saved.sparse_weights.into_iter().enumerate() {
            for (index, weight) in row {
                model.weights[label * DIM + index as usize] = weight;
            }
        }
        Ok(model)
    }
}
