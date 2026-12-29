use lumard_language::{tr, trf};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Local, NaiveTime, TimeZone};
use serde_json::{json, Value};
use tokio::process::Command;
use tokio::task::JoinHandle;

use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

use super::local::local_gate;

const DEFAULT_DELAY_SECONDS: u64 = 20;
const MIN_DELAY_SECONDS: u64 = 5;
const MAX_DELAY_SECONDS: u64 = 300;
const RTC_WAKEALARM: &str = "/sys/class/rtc/rtc0/wakealarm";
const WOL_PORT: u16 = 9;

type Enabled = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone, Default)]
pub struct PendingPower {
    task: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl PendingPower {
    fn replace(&self, task: JoinHandle<()>) {
        if let Some(previous) = self
            .task
            .lock()
            .expect("power mutex poisoned")
            .replace(task)
        {
            previous.abort();
        }
    }

    fn cancel(&self) -> bool {
        match self.task.lock().expect("power mutex poisoned").take() {
            Some(task) if !task.is_finished() => {
                task.abort();
                true
            }
            _ => false,
        }
    }
}

pub struct PowerActionTool {
    pub enabled: Enabled,
    pub pending: PendingPower,
}

pub struct PowerCancelTool {
    pub enabled: Enabled,
    pub pending: PendingPower,
}

pub struct WakeDeviceTool {
    pub enabled: Enabled,
    pub devices: Vec<(String, [u8; 6])>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerKind {
    Poweroff,
    Reboot,
    Suspend,
}

impl PowerKind {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "poweroff" => Some(Self::Poweroff),
            "reboot" => Some(Self::Reboot),
            "suspend" => Some(Self::Suspend),
            _ => None,
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Poweroff => "poweroff",
            Self::Reboot => "reboot",
            Self::Suspend => "suspend",
        }
    }

    fn can_method(self) -> &'static str {
        match self {
            Self::Poweroff => "CanPowerOff",
            Self::Reboot => "CanReboot",
            Self::Suspend => "CanSuspend",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Poweroff => tr("Desligando", "Shutting down"),
            Self::Reboot => tr("Reiniciando", "Restarting"),
            Self::Suspend => tr("Suspendendo", "Suspending"),
        }
    }
}

async fn logind_allows(kind: PowerKind) -> bool {
    Command::new("busctl")
        .args([
            "call",
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            kind.can_method(),
        ])
        .output()
        .await
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).trim() == "s \"yes\"")
}

pub(crate) fn clamp_delay(requested: Option<u64>) -> u64 {
    requested
        .unwrap_or(DEFAULT_DELAY_SECONDS)
        .clamp(MIN_DELAY_SECONDS, MAX_DELAY_SECONDS)
}

/// "HH:MM" means the next time the wall clock shows it, today or tomorrow.
pub(crate) fn next_occurrence(value: &str, now: DateTime<Local>) -> Option<DateTime<Local>> {
    let time = NaiveTime::parse_from_str(value.trim(), "%H:%M").ok()?;
    let today = Local
        .from_local_datetime(&now.date_naive().and_time(time))
        .earliest()?;
    if today > now + chrono::Duration::seconds(60) {
        return Some(today);
    }
    Local
        .from_local_datetime(&(now.date_naive() + chrono::Days::new(1)).and_time(time))
        .earliest()
}

fn set_wake_alarm(at: DateTime<Local>) -> Result<(), String> {
    let denied = || {
        trf!("Sem permissão para programar o religamento ({RTC_WAKEALARM} só aceita escrita do root). Instale a regra em infra/udev/99-lumard-rtc-wake.rules.", "No permission to schedule the power-on ({RTC_WAKEALARM} only accepts writes from root). Install the rule in infra/udev/99-lumard-rtc-wake.rules."
        )
    };
    std::fs::write(RTC_WAKEALARM, "0").map_err(|_| denied())?;
    std::fs::write(RTC_WAKEALARM, at.timestamp().to_string()).map_err(|_| denied())
}

fn spawn_power(kind: PowerKind, delay: u64) -> JoinHandle<()> {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(delay)).await;
        let result = Command::new("systemctl").arg(kind.verb()).status().await;
        if !result.is_ok_and(|status| status.success()) {
            tracing::error!(action = kind.verb(), "power: systemctl falhou");
        }
    })
}

#[async_trait]
impl LumardTool for PowerActionTool {
    fn name(&self) -> &'static str {
        "power.action"
    }

    fn description(&self) -> &'static str {
        tr("Desliga, reinicia ou suspende este computador quando o usuário pedir diretamente, com alguns segundos de atraso para ele poder cancelar com power.cancel. Para desligar ou suspender e religar sozinho em um horário, informe wakeAt (HH:MM, hora local).", "Powers off, restarts or suspends this computer when the user asks directly, with a few seconds of delay so they can cancel with power.cancel. To power off or suspend and turn back on by itself at a time, give wakeAt (HH:MM, local time).")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        10_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["poweroff", "reboot", "suspend"] },
                "delaySeconds": { "type": "integer", "minimum": MIN_DELAY_SECONDS, "maximum": MAX_DELAY_SECONDS },
                "wakeAt": { "type": "string", "description": tr("HH:MM, hora local; programa o religamento pela BIOS", "HH:MM, local time; schedules the power-on through the BIOS") }
            },
            "required": ["action"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let Some(kind) = input
            .get("action")
            .and_then(Value::as_str)
            .and_then(PowerKind::parse)
        else {
            return ToolOutcome::err(
                "POWER_ACTION_INVALID",
                tr(
                    "action deve ser poweroff, reboot ou suspend.",
                    "action must be poweroff, reboot or suspend.",
                ),
                tr("Ação de energia inválida", "Invalid power action"),
            );
        };
        let wake_at = match input.get("wakeAt").and_then(Value::as_str) {
            Some(value) if kind != PowerKind::Reboot => {
                match next_occurrence(value, Local::now()) {
                    Some(at) => Some(at),
                    None => {
                        return ToolOutcome::err(
                            "POWER_WAKE_TIME_INVALID",
                            tr(
                                "wakeAt deve ser HH:MM (hora local).",
                                "wakeAt must be HH:MM (local time).",
                            ),
                            tr("Horário de religamento inválido", "Invalid power-on time"),
                        )
                    }
                }
            }
            _ => None,
        };
        if !logind_allows(kind).await {
            return ToolOutcome::err(
                "POWER_NOT_ALLOWED",
                tr(
                    "O sistema não autoriza essa ação para este usuário (logind).",
                    "The system does not authorize that action for this user (logind).",
                ),
                tr("Ação de energia não permitida", "Power action not allowed"),
            );
        }
        if let Some(at) = wake_at {
            if let Err(message) = set_wake_alarm(at) {
                return ToolOutcome::err(
                    "POWER_WAKE_DENIED",
                    message,
                    tr(
                        "Sem permissão para religar",
                        "No permission to turn back on",
                    ),
                );
            }
        }
        let delay = clamp_delay(input.get("delaySeconds").and_then(Value::as_u64));
        self.pending.replace(spawn_power(kind, delay));
        let wake_note = wake_at
            .map(|at| {
                trf!(
                    " Religa às {}.",
                    " Turns back on at {}.",
                    at.format("%H:%M")
                )
            })
            .unwrap_or_default();
        ToolOutcome::ok(
            json!({ "action": kind.verb(), "delaySeconds": delay, "wakeAt": wake_at.map(|at| at.to_rfc3339()) }),
            trf!(
                "{} em {delay} segundos.{wake_note} Diga para cancelar se mudar de ideia.",
                "{} in {delay} seconds.{wake_note} Say so to cancel if you change your mind.",
                kind.label()
            ),
        )
    }
}

#[async_trait]
impl LumardTool for PowerCancelTool {
    fn name(&self) -> &'static str {
        "power.cancel"
    }

    fn description(&self) -> &'static str {
        tr("Cancela um desligamento, reinício ou suspensão agendado por power.action que ainda não aconteceu.", "Cancels a shutdown, restart or suspend scheduled by power.action that has not happened yet.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        5_000
    }

    async fn execute(&self, ctx: &ToolContext, _input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        if self.pending.cancel() {
            ToolOutcome::ok(json!({ "cancelled": true }), tr("Cancelado.", "Cancelled."))
        } else {
            ToolOutcome::err(
                "POWER_NOTHING_PENDING",
                tr(
                    "Não há desligamento, reinício ou suspensão pendente.",
                    "There is no pending shutdown, restart or suspend.",
                ),
                tr("Nada para cancelar", "Nothing to cancel"),
            )
        }
    }
}

pub(crate) fn parse_mac(value: &str) -> Option<[u8; 6]> {
    let parts: Vec<&str> = value.trim().split([':', '-']).collect();
    if parts.len() != 6 {
        return None;
    }
    let mut mac = [0u8; 6];
    for (index, part) in parts.iter().enumerate() {
        mac[index] = u8::from_str_radix(part, 16).ok()?;
    }
    Some(mac)
}

/// `name=AA:BB:CC:DD:EE:FF` pairs separated by commas; malformed entries
/// are dropped so a typo never takes the other devices down with it.
pub fn parse_devices(value: &str) -> Vec<(String, [u8; 6])> {
    value
        .split(',')
        .filter_map(|entry| {
            let (name, mac) = entry.split_once('=')?;
            let name = name.trim().to_lowercase();
            (!name.is_empty()).then_some(())?;
            Some((name, parse_mac(mac)?))
        })
        .collect()
}

pub(crate) fn magic_packet(mac: [u8; 6]) -> Vec<u8> {
    let mut packet = vec![0xFF; 6];
    for _ in 0..16 {
        packet.extend_from_slice(&mac);
    }
    packet
}

#[async_trait]
impl LumardTool for WakeDeviceTool {
    fn name(&self) -> &'static str {
        "power.wake_device"
    }

    fn description(&self) -> &'static str {
        tr("Liga outro computador da rede local por Wake-on-LAN, quando o usuário pedir diretamente. Só dispositivos configurados em WOL_DEVICES.", "Turns on another computer on the local network through Wake-on-LAN, when the user asks directly. Only devices configured in WOL_DEVICES.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        5_000
    }

    fn parameters(&self) -> Value {
        let names: Vec<&str> = self.devices.iter().map(|(name, _)| name.as_str()).collect();
        json!({
            "type": "object",
            "properties": { "device": { "type": "string", "enum": names } },
            "required": ["device"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let requested = input
            .get("device")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let Some((name, mac)) = self.devices.iter().find(|(name, _)| *name == requested) else {
            return ToolOutcome::err(
                "WOL_DEVICE_UNKNOWN",
                tr(
                    "Esse dispositivo não está em WOL_DEVICES.",
                    "That device is not in WOL_DEVICES.",
                ),
                tr("Dispositivo desconhecido", "Unknown device"),
            );
        };
        let target = SocketAddr::from(([255, 255, 255, 255], WOL_PORT));
        let sent = async {
            let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
            socket.set_broadcast(true)?;
            socket.send_to(&magic_packet(*mac), target).await
        }
        .await;
        match sent {
            Ok(_) => ToolOutcome::ok(
                json!({ "device": name }),
                trf!(
                    "Pacote de ligar enviado para {name}.",
                    "Wake packet sent to {name}."
                ),
            ),
            Err(error) => ToolOutcome::err(
                "WOL_SEND_FAILED",
                trf!(
                    "Não consegui enviar o pacote: {error}",
                    "Could not send the packet: {error}"
                ),
                tr("Falha ao enviar Wake-on-LAN", "Failed to send Wake-on-LAN"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 10, 7, hour, minute, 0)
            .single()
            .expect("valid local time")
    }

    #[test]
    fn clamps_the_cancel_window() {
        assert_eq!(clamp_delay(None), 20);
        assert_eq!(clamp_delay(Some(0)), 5);
        assert_eq!(clamp_delay(Some(9_999)), 300);
    }

    #[test]
    fn wake_time_is_today_when_still_ahead_and_tomorrow_otherwise() {
        let morning = next_occurrence("08:00", at(6, 0)).expect("time");
        assert_eq!(morning.date_naive(), at(6, 0).date_naive());
        let next_day = next_occurrence("08:00", at(22, 0)).expect("time");
        assert_eq!(
            next_day.date_naive(),
            at(22, 0).date_naive() + chrono::Days::new(1)
        );
        assert!(next_occurrence("amanhã cedo", at(6, 0)).is_none());
    }

    #[test]
    fn parses_mac_addresses_with_colons_or_dashes() {
        assert_eq!(
            parse_mac("AA:bb:CC:dd:EE:01"),
            Some([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01])
        );
        assert_eq!(parse_mac("aa-bb-cc-dd-ee-02").map(|mac| mac[5]), Some(2));
        assert!(parse_mac("aa:bb:cc").is_none());
        assert!(parse_mac("zz:bb:cc:dd:ee:01").is_none());
    }

    #[test]
    fn parses_devices_and_drops_malformed_entries() {
        let devices = parse_devices(
            "Sala=aa:bb:cc:dd:ee:01, nas=11:22:33:44:55:66, quebrado=xx, =aa:bb:cc:dd:ee:01",
        );
        let names: Vec<&str> = devices.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, vec!["sala", "nas"]);
    }

    #[test]
    fn magic_packet_is_six_ff_then_sixteen_macs() {
        let packet = magic_packet([1, 2, 3, 4, 5, 6]);
        assert_eq!(packet.len(), 102);
        assert!(packet[..6].iter().all(|byte| *byte == 0xFF));
        assert_eq!(&packet[96..], &[1, 2, 3, 4, 5, 6]);
    }
}
