mod alerts;
mod audio;
mod calibrate;
mod config;
mod core;
mod ear;
mod greeting;
mod model_train;
mod negatives;
mod presence;
mod segmenter;
mod speech_chunks;
mod train;
mod vad_stats;
mod wake;

use config::{relevant_env, EarConfig};

const USAGE: &str = "uso: lumard-ear [run | train [amostras] | train add [amostras] | rebuild | calibrate [falas] [segundos] | negatives [segundos] [rótulo] | train-model [épocas]]\n  run    ouve \"Lumard\" e conversa por voz (padrão)\n  train  grava sua voz dizendo \"Lumard\" e cria a wake word (padrão: 6 amostras)\n  train add  acrescenta gravações às já salvas (outro lugar, com música…) e refaz a wake word\n  rebuild refaz a wake word a partir das gravações já salvas\n  calibrate mede acertos (padrão: 50 falas) e falsos alarmes (padrão: 300 s de ambiente) em vários limiares e sugere EAR_WAKE_THRESHOLD\n  negatives grava sons que NÃO devem chamar o Lumard (música, palmas, conversa…); rótulo: musica, palmas, conversa, ambiente\n  train-model treina o modelo neural com suas gravações + os negativos e passa a usá-lo no lugar da referência";

#[tokio::main]
async fn main() {
    let values = relevant_env();
    let filter = values
        .get("EAR_LOG_LEVEL")
        .cloned()
        .unwrap_or_else(|| "info".to_string());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();
    let config = EarConfig::from_values(&values);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None | Some("run") => ear::Ear::run(config).await,
        Some("rebuild") => train::rebuild(&config),
        Some("vad-stats") => vad_stats::run(&config),
        Some("negatives") => {
            let seconds = args
                .get(1)
                .and_then(|value| value.parse().ok())
                .unwrap_or(120)
                .clamp(10, 1800);
            negatives::run(
                &config,
                seconds,
                args.get(2).map_or("ambiente", String::as_str),
            )
            .await
        }
        Some("train-model") => {
            let epochs = args
                .get(1)
                .and_then(|value| value.parse().ok())
                .unwrap_or(300)
                .clamp(20, 5000);
            model_train::run(&config, epochs)
        }
        Some("calibrate") => {
            let trials = args
                .get(1)
                .and_then(|value| value.parse().ok())
                .unwrap_or(50)
                .clamp(5, 200);
            let ambient_seconds = args
                .get(2)
                .and_then(|value| value.parse().ok())
                .unwrap_or(300)
                .clamp(30, 3600);
            calibrate::run(&config, trials, ambient_seconds).await
        }
        Some("train") => {
            let append = args.get(1).map(String::as_str) == Some("add");
            let count = args
                .get(if append { 2 } else { 1 })
                .and_then(|value| value.parse().ok())
                .unwrap_or(if append { 5 } else { 6 })
                .clamp(3, 12);
            train::run(&config, count, append).await
        }
        _ => {
            println!("{USAGE}");
            return;
        }
    };
    if let Err(error) = result {
        eprintln!("lumard-ear: {error}");
        std::process::exit(1);
    }
}
