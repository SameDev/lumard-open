use std::path::PathBuf;

use lumard_brain::dataset::{labels_of, load, Head, Sample};
use lumard_brain::eval::{on_out_of_fold, on_test_set, print, public_gate};
use lumard_brain::features::normalize;
use lumard_brain::model::IntentModel;
use lumard_brain::train::{fit_temperature, out_of_fold, train, train_calibrated, TrainConfig};

fn usage() -> ! {
    eprintln!(
        "uso:\n  lumard-brain train --data F [--data F…] [--include-unreviewed] [--exclude F] [--head intent|tier|sensitivity] --out MODELO\n  lumard-brain eval --data F [--data F…] --test F [--include-unreviewed]\n  lumard-brain predict --model MODELO \"frase\""
    );
    std::process::exit(2)
}

struct Args {
    data: Vec<PathBuf>,
    test: Option<PathBuf>,
    out: Option<PathBuf>,
    exclude: Option<PathBuf>,
    model: Option<PathBuf>,
    head: Head,
    include_unreviewed: bool,
    rest: Vec<String>,
}

fn parse(args: &[String]) -> Args {
    let mut parsed = Args {
        data: vec![],
        test: None,
        out: None,
        exclude: None,
        model: None,
        head: Head::Intent,
        include_unreviewed: false,
        rest: vec![],
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--data" => parsed
                .data
                .push(iter.next().unwrap_or_else(|| usage()).into()),
            "--test" => parsed.test = Some(iter.next().unwrap_or_else(|| usage()).into()),
            "--out" => parsed.out = Some(iter.next().unwrap_or_else(|| usage()).into()),
            "--exclude" => parsed.exclude = Some(iter.next().unwrap_or_else(|| usage()).into()),
            "--model" => parsed.model = Some(iter.next().unwrap_or_else(|| usage()).into()),
            "--head" => {
                parsed.head =
                    Head::parse(iter.next().unwrap_or_else(|| usage())).unwrap_or_else(|| usage())
            }
            "--include-unreviewed" => parsed.include_unreviewed = true,
            other => parsed.rest.push(other.to_string()),
        }
    }
    parsed
}

fn load_all(args: &Args) -> std::io::Result<Vec<Sample>> {
    let mut samples = Vec::new();
    for path in &args.data {
        samples.extend(load(path, args.include_unreviewed, args.head)?);
    }
    if let Some(exclude) = &args.exclude {
        let held_out: Vec<String> = load(exclude, true, Head::Intent)?
            .into_iter()
            .map(|sample| normalize(&sample.text))
            .collect();
        samples.retain(|sample| !held_out.contains(&normalize(&sample.text)));
    }
    Ok(samples)
}

fn main() -> std::io::Result<()> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = raw.split_first() else {
        usage()
    };
    let args = parse(rest);
    let config = TrainConfig::default();
    match command.as_str() {
        "train" => {
            let samples = load_all(&args)?;
            let out = args.out.clone().unwrap_or_else(|| usage());
            let model = train_calibrated(&samples, &config);
            model.save(&out)?;
            println!(
                "{} frases, {} rótulos, temperatura {:.2} -> {}",
                samples.len(),
                model.labels.len(),
                model.temperature,
                out.display()
            );
        }
        "eval" => {
            let samples = load_all(&args)?;
            let labels = labels_of(&samples);
            let held_out = out_of_fold(&samples, &labels, 5, &config);
            let temperature = fit_temperature(&held_out);
            print(
                "validação cruzada (5 folds)",
                &on_out_of_fold(&samples, &labels, &held_out, temperature),
                false,
            );
            if args.head == Head::Sensitivity {
                println!("\n  portão de liberação (só vira pública se P(pública) >= limiar):");
                for (threshold, leaks, sensitive, allowed, public) in
                    public_gate(&labels, &held_out, temperature)
                {
                    println!(
                        "    >= {threshold:.2}: vazam {leaks}/{sensitive} sensíveis; libera {allowed}/{public} públicas"
                    );
                }
            }
            if let Some(test) = &args.test {
                let mut model = train(&samples, labels, &config);
                model.temperature = temperature;
                let test_samples = load(test, true, args.head)?;
                print(
                    "conjunto de teste",
                    &on_test_set(&model, &test_samples),
                    true,
                );
            }
        }
        "predict" => {
            let model = IntentModel::load(&args.model.clone().unwrap_or_else(|| usage()))?;
            let text = args.rest.join(" ");
            let prediction = model.predict(&text);
            println!("{} ({:.2})", prediction.label, prediction.confidence);
            for (label, probability) in prediction.probabilities.iter().take(3) {
                println!("  {label:<14} {probability:.3}");
            }
        }
        _ => usage(),
    }
    Ok(())
}
