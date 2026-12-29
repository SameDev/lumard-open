use lumard_language::{tr, trf};
use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rusqlite::params;

use crate::infra::{InfraSnapshot, InfraSource};
use crate::server::SharedState;

const DISK_ALERT_PERCENT: f64 = 90.0;
const TEMPERATURE_ALERT_CELSIUS: f64 = 80.0;
const CPU_ALERT_PERCENT: f64 = 95.0;
const CPU_ALERT_TICKS: u32 = 10;
const OFFLINE_ALERT_TICKS: u32 = 3;
const MANUAL_ACTION_GRACE_MINUTES: i64 = 3;
const LOOP_WINDOW_TICKS: usize = 10;
const LOOP_SHORT_TICKS: usize = 3;
const LOOP_DROP_WINDOW: u64 = 30;
const LOOP_DROPS: usize = 3;
const FRESH_UPTIME_SECONDS: u64 = 30;
const STABLE_UPTIME_SECONDS: u64 = 600;
const TREND_MIN_PERCENT: f64 = 75.0;
const TREND_MIN_SPAN_HOURS: i64 = 2;
const TREND_MIN_SAMPLES: usize = 30;
const TREND_KEEP_HOURS: i64 = 24;
const TREND_ALERT_HOURS: f64 = 48.0;

pub struct InfraAlert {
    pub key: String,
    pub title: &'static str,
    pub message: String,
    /// True when it can wait for the daily digest instead of interrupting.
    pub digest: bool,
}

/// What the infra watcher remembers between ticks, so an alert fires on a
/// change (a container that was running and is not) or on a sustained
/// condition, never on the steady state it found at startup.
#[derive(Default)]
pub struct InfraWatch {
    running: HashMap<String, bool>,
    cpu_high_ticks: HashMap<String, u32>,
    offline_ticks: HashMap<String, u32>,
    fresh_ticks: HashMap<String, VecDeque<bool>>,
    drop_ticks: HashMap<String, Vec<u64>>,
    looping: HashSet<String>,
    disk_samples: HashMap<u64, VecDeque<(DateTime<Utc>, u64)>>,
    tick: u64,
    primed: bool,
}

/// Seconds of uptime in Docker's "Up 3 seconds" / "Up About a minute" /
/// "Up 2 hours (healthy)" status text.
pub fn uptime_seconds(status: &str) -> Option<u64> {
    let mut words = status.strip_prefix("Up ")?.split_whitespace();
    let amount = match words.next()? {
        "About" => {
            words
                .next()
                .filter(|article| matches!(*article, "a" | "an"))?;
            1
        }
        "Less" => return Some(1),
        number => number.parse::<u64>().ok()?,
    };
    let factor = match words.next()?.trim_end_matches('s') {
        "second" => 1,
        "minute" => 60,
        "hour" => 3_600,
        "day" => 86_400,
        "week" => 604_800,
        "month" => 2_592_000,
        _ => return None,
    };
    Some(amount * factor)
}

fn gigabytes(bytes: u64) -> f64 {
    bytes as f64 / 1_073_741_824.0
}

fn disk_percent(source: &InfraSource) -> Option<(f64, u64, u64)> {
    let host = source.host.as_ref()?;
    let (used, total) = (host.disk_used_bytes?, host.disk_total_bytes?);
    (total > 0).then_some((used as f64 / total as f64 * 100.0, used, total))
}

/// Hours until the disk is full if the last samples keep their pace
/// (least-squares slope), or `None` while the history is too short or the
/// disk is not growing.
fn hours_until_full(samples: &VecDeque<(DateTime<Utc>, u64)>, total: u64) -> Option<f64> {
    let (first, last) = (samples.front()?, samples.back()?);
    if samples.len() < TREND_MIN_SAMPLES
        || last.0 - first.0 < ChronoDuration::hours(TREND_MIN_SPAN_HOURS)
    {
        return None;
    }
    let count = samples.len() as f64;
    let seconds = |at: &DateTime<Utc>| (*at - first.0).num_seconds() as f64;
    let mean_x = samples.iter().map(|(at, _)| seconds(at)).sum::<f64>() / count;
    let mean_y = samples.iter().map(|(_, used)| *used as f64).sum::<f64>() / count;
    let (mut covariance, mut variance) = (0.0, 0.0);
    for (at, used) in samples {
        let dx = seconds(at) - mean_x;
        covariance += dx * (*used as f64 - mean_y);
        variance += dx * dx;
    }
    if variance == 0.0 {
        return None;
    }
    let bytes_per_second = covariance / variance;
    (bytes_per_second > 0.0)
        .then(|| total.saturating_sub(last.1) as f64 / bytes_per_second / 3_600.0)
}

fn trend_message(hours: f64, percent: f64) -> String {
    if hours < 24.0 {
        trf!(
            "No ritmo atual o disco enche em cerca de {:.0} horas; está em {:.0} por cento.",
            "At this pace the disk fills up in about {:.0} hours; it is at {:.0} percent.",
            hours.max(1.0),
            percent
        )
    } else {
        trf!(
            "No ritmo atual o disco enche em cerca de {:.0} dias; está em {:.0} por cento.",
            "At this pace the disk fills up in about {:.0} days; it is at {:.0} percent.",
            hours / 24.0,
            percent
        )
    }
}

impl InfraWatch {
    fn disk_trend(
        &mut self,
        total: u64,
        used: u64,
        percent: f64,
        now: DateTime<Utc>,
    ) -> Option<String> {
        let samples = self.disk_samples.entry(total).or_default();
        samples.push_back((now, used));
        while samples
            .front()
            .is_some_and(|(at, _)| now - *at > ChronoDuration::hours(TREND_KEEP_HOURS))
        {
            samples.pop_front();
        }
        if !(TREND_MIN_PERCENT..DISK_ALERT_PERCENT).contains(&percent) {
            return None;
        }
        let hours = hours_until_full(samples, total)?;
        (hours <= TREND_ALERT_HOURS).then(|| trend_message(hours, percent))
    }

    /// `day` and `hour` are bucket labels (`2026-10-08`, `2026-10-08-21`)
    /// that make an alert repeat at most once per bucket; `manual` tells
    /// whether the user himself just acted on a container name.
    pub fn evaluate(
        &mut self,
        snapshot: &InfraSnapshot,
        day: &str,
        hour: &str,
        manual: &dyn Fn(&str) -> bool,
    ) -> Vec<InfraAlert> {
        let mut alerts = Vec::new();
        self.tick += 1;
        let mut seen_disks: HashSet<u64> = HashSet::new();
        let mut seen_now: HashSet<String> = HashSet::new();

        for source in &snapshot.sources {
            let offline = self.offline_ticks.entry(source.id.clone()).or_default();
            if source.online {
                *offline = 0;
            } else {
                *offline += 1;
                if source.id == "casaos" && *offline == OFFLINE_ALERT_TICKS {
                    alerts.push(InfraAlert {
                        key: format!("source-offline:{}:{day}", source.id),
                        title: tr("Alerta de infraestrutura", "Infrastructure alert"),
                        message: trf!(
                            "O {} não está respondendo há alguns minutos.",
                            "{} has not been answering for a few minutes.",
                            source.label
                        ),
                        digest: false,
                    });
                }
                continue;
            }

            if source.id.starts_with("docker") {
                for container in &source.containers {
                    let key = format!("{}:{}", source.id, container.id);
                    let running = container.state == "running";
                    seen_now.insert(key.clone());
                    let was_running = self.running.insert(key.clone(), running);
                    let uptime = running.then(|| uptime_seconds(&container.status)).flatten();
                    let fresh = self.fresh_ticks.entry(key.clone()).or_default();
                    fresh.push_back(uptime.is_some_and(|seconds| seconds <= FRESH_UPTIME_SECONDS));
                    if fresh.len() > LOOP_WINDOW_TICKS {
                        fresh.pop_front();
                    }
                    let fresh_count = fresh.iter().filter(|fresh| **fresh).count();
                    let drops = self.drop_ticks.entry(key.clone()).or_default();
                    if self.primed
                        && was_running == Some(true)
                        && !running
                        && !manual(&container.name)
                    {
                        drops.push(self.tick);
                    }
                    let tick = self.tick;
                    drops.retain(|dropped| tick - dropped < LOOP_DROP_WINDOW);
                    let flapping = fresh_count >= LOOP_SHORT_TICKS || drops.len() >= LOOP_DROPS;
                    if flapping {
                        if self.looping.insert(key.clone()) {
                            alerts.push(InfraAlert {
                                key: format!("container-loop:{key}:{day}"),
                                title: tr("Alerta Docker", "Docker alert"),
                                message: trf!("O container {} está reiniciando em loop. Vale conferir os logs dele.", "The container {} is restarting in a loop. It is worth checking its logs.",
                                    container.name
                                ),
                                digest: false,
                            });
                        }
                        continue;
                    }
                    if uptime.is_some_and(|seconds| seconds >= STABLE_UPTIME_SECONDS) {
                        self.looping.remove(&key);
                    }
                    if self.primed
                        && was_running == Some(true)
                        && !running
                        && !manual(&container.name)
                        && !self.looping.contains(&key)
                    {
                        alerts.push(InfraAlert {
                            key: format!("container-down:{key}:{hour}"),
                            title: tr("Alerta Docker", "Docker alert"),
                            message: trf!(
                                "O container {} parou ou foi finalizado.",
                                "The container {} stopped or was ended.",
                                container.name
                            ),
                            digest: true,
                        });
                    }
                }
            }

            let Some(host) = &source.host else { continue };
            if let Some((percent, used, total)) = disk_percent(source) {
                if let Some(message) = self.disk_trend(total, used, percent, Utc::now()) {
                    if seen_disks.insert(total) {
                        alerts.push(InfraAlert {
                            key: format!("disk-trend:{total}:{day}"),
                            title: tr("Alerta de infraestrutura", "Infrastructure alert"),
                            message,
                            digest: false,
                        });
                    }
                }
                if percent >= DISK_ALERT_PERCENT && seen_disks.insert(total) {
                    alerts.push(InfraAlert {
                        key: format!("disk:{total}:{day}"),
                        title: tr("Alerta de infraestrutura", "Infrastructure alert"),
                        message: trf!(
                            "O disco está em {:.0} por cento: restam {:.0} gigabytes.",
                            "The disk is at {:.0} percent: {:.0} gigabytes left.",
                            percent,
                            gigabytes(total.saturating_sub(used))
                        ),
                        digest: false,
                    });
                }
            }
            if let Some(temperature) = host.temperature_celsius {
                if temperature >= TEMPERATURE_ALERT_CELSIUS {
                    alerts.push(InfraAlert {
                        key: format!("temperature:{}:{hour}", source.id),
                        title: tr("Alerta de infraestrutura", "Infrastructure alert"),
                        message: trf!(
                            "A temperatura do {} chegou a {:.0} graus.",
                            "The temperature of {} reached {:.0} degrees.",
                            source.label,
                            temperature
                        ),
                        digest: false,
                    });
                }
            }
            if source.id == "casaos" {
                let ticks = self.cpu_high_ticks.entry(source.id.clone()).or_default();
                if host.cpu_percent.is_some_and(|cpu| cpu >= CPU_ALERT_PERCENT) {
                    *ticks += 1;
                    if *ticks == CPU_ALERT_TICKS {
                        alerts.push(InfraAlert {
                            key: format!("cpu:{}:{hour}", source.id),
                            title: tr("Alerta de infraestrutura", "Infrastructure alert"),
                            message: trf!(
                                "A CPU do {} está no limite há vários minutos.",
                                "The CPU of {} has been at its limit for several minutes.",
                                source.label
                            ),
                            digest: false,
                        });
                    }
                } else {
                    *ticks = 0;
                }
            }
        }

        self.running.retain(|key, _| seen_now.contains(key));
        self.fresh_ticks.retain(|key, _| seen_now.contains(key));
        self.drop_ticks.retain(|key, _| seen_now.contains(key));
        self.looping.retain(|key| seen_now.contains(key));
        self.primed = true;
        alerts
    }
}

/// True when the user asked for a start/stop/restart of this container in the
/// last few minutes: a stop he confirmed is not an incident.
pub fn recently_acted_on(state: &SharedState, container_name: &str) -> bool {
    let cutoff = (Utc::now() - ChronoDuration::minutes(MANUAL_ACTION_GRACE_MINUTES)).to_rfc3339();
    let Ok(conn) = state.db.lock() else {
        return false;
    };
    conn.query_row(
        "SELECT COUNT(*) FROM tool_calls WHERE tool_name = 'infra.container_action' AND started_at >= ?1 AND instr(input_redacted_json, ?2) > 0",
        params![cutoff, container_name],
        |row| row.get::<_, i64>(0),
    )
    .is_ok_and(|count| count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::{InfraContainer, InfraHost};

    fn container(id: &str, name: &str, state: &str) -> InfraContainer {
        InfraContainer {
            id: id.to_string(),
            name: name.to_string(),
            image: String::new(),
            state: state.to_string(),
            status: String::new(),
            cpu_percent: None,
            memory_bytes: None,
            ports: Vec::new(),
            controllable: true,
        }
    }

    fn source(
        id: &str,
        online: bool,
        containers: Vec<InfraContainer>,
        host: Option<InfraHost>,
    ) -> InfraSource {
        InfraSource {
            id: id.to_string(),
            label: id.to_string(),
            online,
            error: (!online).then(|| "fora".to_string()),
            host,
            containers,
        }
    }

    fn snapshot(sources: Vec<InfraSource>) -> InfraSnapshot {
        InfraSnapshot {
            sources,
            generated_at: String::new(),
        }
    }

    fn host(disk: Option<(u64, u64)>, temperature: Option<f64>, cpu: Option<f64>) -> InfraHost {
        InfraHost {
            cpu_percent: cpu,
            temperature_celsius: temperature,
            disk_used_bytes: disk.map(|(used, _)| used),
            disk_total_bytes: disk.map(|(_, total)| total),
            ..InfraHost::default()
        }
    }

    fn never(_: &str) -> bool {
        false
    }

    #[test]
    fn alerts_when_a_running_container_stops_but_not_on_the_first_look() {
        let mut watch = InfraWatch::default();
        let up = snapshot(vec![source(
            "docker",
            true,
            vec![container("a", "db", "running")],
            None,
        )]);
        let down = snapshot(vec![source(
            "docker",
            true,
            vec![container("a", "db", "stopped")],
            None,
        )]);
        assert!(watch.evaluate(&down, "d", "h", &never).is_empty());
        let mut watch = InfraWatch::default();
        assert!(watch.evaluate(&up, "d", "h", &never).is_empty());
        let alerts = watch.evaluate(&down, "d", "h", &never);
        assert_eq!(alerts.len(), 1);
        assert!(alerts[0].message.contains("db"));
        assert!(alerts[0].digest);
        assert!(watch.evaluate(&down, "d", "h", &never).is_empty());
    }

    #[test]
    fn stays_quiet_about_a_stop_the_user_asked_for() {
        let mut watch = InfraWatch::default();
        let up = snapshot(vec![source(
            "docker-system",
            true,
            vec![container("a", "db", "running")],
            None,
        )]);
        let down = snapshot(vec![source(
            "docker-system",
            true,
            vec![container("a", "db", "stopped")],
            None,
        )]);
        watch.evaluate(&up, "d", "h", &never);
        assert!(watch
            .evaluate(&down, "d", "h", &|name| name == "db")
            .is_empty());
    }

    #[test]
    fn warns_about_a_full_disk_once_even_when_two_sources_see_the_same_one() {
        let mut watch = InfraWatch::default();
        let full = Some((95, 100));
        let both = snapshot(vec![
            source("docker", true, vec![], Some(host(full, None, None))),
            source("docker-system", true, vec![], Some(host(full, None, None))),
        ]);
        let alerts = watch.evaluate(&both, "d", "h", &never);
        assert_eq!(
            alerts
                .iter()
                .filter(|alert| alert.key.starts_with("disk:"))
                .count(),
            1
        );
        let fine = snapshot(vec![source(
            "docker",
            true,
            vec![],
            Some(host(Some((50, 100)), None, None)),
        )]);
        assert!(watch.evaluate(&fine, "d", "h", &never).is_empty());
    }

    #[test]
    fn warns_about_heat_and_sustained_casaos_cpu() {
        let mut watch = InfraWatch::default();
        let hot = snapshot(vec![source(
            "casaos",
            true,
            vec![],
            Some(host(None, Some(85.0), Some(99.0))),
        )]);
        let first = watch.evaluate(&hot, "d", "h", &never);
        assert!(first
            .iter()
            .any(|alert| alert.key.starts_with("temperature:")));
        let mut cpu_alerts = 0;
        for _ in 0..12 {
            cpu_alerts += watch
                .evaluate(&hot, "d", "h", &never)
                .iter()
                .filter(|alert| alert.key.starts_with("cpu:"))
                .count();
        }
        assert_eq!(cpu_alerts, 1);
    }

    #[test]
    fn reports_casaos_offline_after_a_few_ticks_only() {
        let mut watch = InfraWatch::default();
        let down = snapshot(vec![source("casaos", false, vec![], None)]);
        assert!(watch.evaluate(&down, "d", "h", &never).is_empty());
        assert!(watch.evaluate(&down, "d", "h", &never).is_empty());
        assert_eq!(watch.evaluate(&down, "d", "h", &never).len(), 1);
        assert!(watch.evaluate(&down, "d", "h", &never).is_empty());
        let docker_off = snapshot(vec![source("docker", false, vec![], None)]);
        for _ in 0..5 {
            assert!(watch.evaluate(&docker_off, "d", "h", &never).is_empty());
        }
    }

    fn with_status(id: &str, name: &str, state: &str, status: &str) -> InfraContainer {
        InfraContainer {
            status: status.to_string(),
            ..container(id, name, state)
        }
    }

    #[test]
    fn reads_docker_uptime_text() {
        assert_eq!(uptime_seconds("Up 1 second"), Some(1));
        assert_eq!(uptime_seconds("Up 45 seconds"), Some(45));
        assert_eq!(uptime_seconds("Up About a minute"), Some(60));
        assert_eq!(uptime_seconds("Up 5 minutes"), Some(300));
        assert_eq!(uptime_seconds("Up 2 hours (healthy)"), Some(7_200));
        assert_eq!(uptime_seconds("Exited (0) 2 days ago"), None);
    }

    #[test]
    fn flags_a_crash_loop_once_a_day_and_stops_the_hourly_stop_alerts() {
        let mut watch = InfraWatch::default();
        let fresh = snapshot(vec![source(
            "docker-system",
            true,
            vec![with_status("t", "tailscale", "running", "Up 2 seconds")],
            None,
        )]);
        let mut loops = 0;
        for _ in 0..8 {
            loops += watch
                .evaluate(&fresh, "d", "h", &never)
                .iter()
                .filter(|alert| alert.key.starts_with("container-loop:"))
                .count();
        }
        assert_eq!(loops, 1);
        let down = snapshot(vec![source(
            "docker-system",
            true,
            vec![with_status(
                "t",
                "tailscale",
                "stopped",
                "Exited (0) 1 second ago",
            )],
            None,
        )]);
        assert!(watch.evaluate(&down, "d", "h", &never).is_empty());
    }

    #[test]
    fn recovers_from_the_loop_flag_after_ten_stable_minutes() {
        let mut watch = InfraWatch::default();
        let fresh = snapshot(vec![source(
            "docker",
            true,
            vec![with_status("t", "t", "running", "Up 1 second")],
            None,
        )]);
        for _ in 0..4 {
            watch.evaluate(&fresh, "d", "h", &never);
        }
        let stable = snapshot(vec![source(
            "docker",
            true,
            vec![with_status("t", "t", "running", "Up 20 minutes")],
            None,
        )]);
        for _ in 0..LOOP_WINDOW_TICKS {
            watch.evaluate(&stable, "d", "h", &never);
        }
        let down = snapshot(vec![source(
            "docker",
            true,
            vec![with_status("t", "t", "stopped", "Exited (1) now")],
            None,
        )]);
        assert_eq!(watch.evaluate(&down, "d", "h", &never).len(), 1);
    }

    #[test]
    fn counts_repeated_drops_as_a_loop_even_without_short_uptimes() {
        let mut watch = InfraWatch::default();
        let up = snapshot(vec![source(
            "docker",
            true,
            vec![with_status("a", "api", "running", "Up 3 minutes")],
            None,
        )]);
        let down = snapshot(vec![source(
            "docker",
            true,
            vec![with_status("a", "api", "stopped", "Exited (1) now")],
            None,
        )]);
        watch.evaluate(&up, "d", "h", &never);
        let mut alerts = Vec::new();
        for _ in 0..3 {
            alerts.extend(watch.evaluate(&down, "d", "h", &never));
            alerts.extend(watch.evaluate(&up, "d", "h", &never));
        }
        assert!(alerts
            .iter()
            .any(|alert| alert.key.starts_with("container-loop:")));
    }

    #[test]
    fn predicts_a_full_disk_from_a_steady_climb() {
        let mut watch = InfraWatch::default();
        let start = Utc::now();
        let total = 1_000_u64 * 1_073_741_824;
        let mut message = None;
        for minute in 0..=180_i64 {
            let used = 800 * 1_073_741_824 + minute as u64 * 1_073_741_824 / 6;
            let at = start + ChronoDuration::minutes(minute);
            message = watch.disk_trend(total, used, used as f64 / total as f64 * 100.0, at);
        }
        assert!(message.is_some_and(|text| text.contains("enche em cerca de")));
    }

    #[test]
    fn a_flat_or_short_history_predicts_nothing() {
        let total = 1_000_u64 * 1_073_741_824;
        let used = 800 * 1_073_741_824;
        let start = Utc::now();
        let mut flat = InfraWatch::default();
        let mut last = None;
        for minute in 0..=180_i64 {
            last = flat.disk_trend(total, used, 80.0, start + ChronoDuration::minutes(minute));
        }
        assert!(last.is_none());
        let mut short = InfraWatch::default();
        for minute in 0..=20_i64 {
            let used = used + minute as u64 * 10 * 1_073_741_824;
            last = short.disk_trend(total, used, 85.0, start + ChronoDuration::minutes(minute));
        }
        assert!(last.is_none());
    }
}
