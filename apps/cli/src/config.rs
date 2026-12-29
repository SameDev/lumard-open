use lumard_language::tr;
use std::net::IpAddr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stored {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub last_session: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub url: String,
    pub token: String,
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("lumard")
        .join("cli.json")
}

pub fn load_from(path: &std::path::Path) -> Stored {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_to(path: &std::path::Path, stored: &Stored) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    let json = serde_json::to_string_pretty(stored).map_err(|error| error.to_string())?;
    std::fs::write(path, json).map_err(|error| error.to_string())?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| error.to_string())
}

/// Environment beats the saved file, so a one-off `LUMARD_URL=… lumard …`
/// works without touching the stored login.
pub fn resolve(stored: &Stored) -> Result<Settings, String> {
    let pick = |env: &str, saved: &str| {
        std::env::var(env)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| saved.to_string())
    };
    let url = pick("LUMARD_URL", &stored.url)
        .trim_end_matches('/')
        .to_string();
    let token = pick("LUMARD_TOKEN", &stored.token).trim().to_string();
    if url.is_empty() || token.is_empty() {
        return Err(tr(
            "Sem login. Rode `lumard login --url http://<ip-do-tailscale>:7342`.",
            "Not logged in. Run `lumard login --url http://<tailscale-ip>:7342`.",
        )
        .to_string());
    }
    Ok(Settings { url, token })
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split('/').next()?;
    let authority = authority.rsplit('@').next()?;
    let host = match authority.strip_prefix('[') {
        Some(inner) => inner.split(']').next()?.to_string(),
        None => authority.split(':').next()?.to_string(),
    };
    (!host.is_empty()).then_some(host)
}

fn port_of(url: &str) -> u16 {
    let rest = url.split_once("://").map_or("", |parts| parts.1);
    let authority = rest
        .split('/')
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    let default = if url.starts_with("https://") { 443 } else { 80 };
    match authority.strip_prefix('[') {
        Some(inner) => inner.split("]:").nth(1),
        None => authority.rsplit_once(':').map(|parts| parts.1),
    }
    .and_then(|port| port.parse().ok())
    .unwrap_or(default)
}

fn is_trusted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || a == 10
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && b == 168)
                || (a == 100 && (64..=127).contains(&b))
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(v4) => is_trusted_ip(IpAddr::V4(v4)),
            None => ip.is_loopback() || ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        },
    }
}

/// A name is as trustworthy as every address it resolves to.
pub fn all_trusted(addresses: &[IpAddr]) -> bool {
    !addresses.is_empty() && addresses.iter().all(|ip| is_trusted_ip(*ip))
}

/// The token travels in the clear over plain HTTP, which is fine on the
/// machine itself, the home LAN (only if you trust it) and inside the
/// tailnet (WireGuard encrypts it) — and nowhere else. A host name (the
/// short MagicDNS name `lunare`, `lunare.local`…) is accepted only when the
/// system resolver sends it to one of those addresses.
pub fn is_trusted_url(url: &str) -> bool {
    let Some(host) = host_of(url) else {
        return false;
    };
    if host == "localhost" {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_trusted_ip(ip);
    }
    use std::net::ToSocketAddrs;
    (host.as_str(), port_of(url))
        .to_socket_addrs()
        .map(|found| all_trusted(&found.map(|addr| addr.ip()).collect::<Vec<_>>()))
        .unwrap_or(false)
}

/// Only the Tailscale and loopback addresses are encrypted or local; a LAN
/// address is allowed but the token crosses the wifi unencrypted.
pub fn lan_warning(url: &str) -> Option<&'static str> {
    let host = host_of(url)?;
    let ip = host.parse::<IpAddr>().ok()?;
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            let private = a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168);
            private.then_some(tr("rede local sem criptografia: o token passa em texto puro; fora de casa use o IP do Tailscale", "local network without encryption: the token travels in plain text; away from home use the Tailscale IP"))
        }
        IpAddr::V6(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_the_machine_the_lan_and_the_tailnet_only() {
        for url in [
            "http://127.0.0.1:7342",
            "http://localhost:7342",
            "http://192.168.0.10:7342",
            "http://10.1.2.3:7342/",
            "http://100.64.10.20:7342",
            "http://[fd7a:115c:a1e0::1]:7342",
            "http://[::1]:7342",
        ] {
            assert!(is_trusted_url(url), "{url} should be trusted");
        }
        for url in [
            "http://8.8.8.8:7342",
            "https://example.com",
            "http://172.32.0.1:7342",
            "http://100.128.0.1:1",
            "lixo",
            "http://user@8.8.8.8:1",
            "http://attacker.ts.net:7342",
        ] {
            assert!(!is_trusted_url(url), "{url} should not be trusted");
        }
    }

    #[test]
    fn warns_only_about_plain_lan_addresses() {
        assert!(lan_warning("http://192.168.0.10:7342").is_some());
        assert!(lan_warning("http://100.64.10.20:7342").is_none());
        assert!(lan_warning("http://127.0.0.1:7342").is_none());
    }

    #[test]
    fn saves_the_login_with_private_permissions_and_reads_it_back() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("lumard").join("cli.json");
        let stored = Stored {
            url: "http://100.64.10.20:7342".into(),
            token: "t".into(),
            last_session: Some("s1".into()),
            language: None,
        };
        save_to(&path, &stored).expect("saved");
        assert_eq!(
            std::fs::metadata(&path).expect("file").permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(load_from(&path), stored);
        assert_eq!(load_from(&dir.path().join("nada.json")), Stored::default());
    }

    #[test]
    fn extracts_the_host_from_urls() {
        assert_eq!(host_of("http://a.b:1/x").as_deref(), Some("a.b"));
        assert_eq!(host_of("http://[::1]:1").as_deref(), Some("::1"));
        assert_eq!(host_of("sem-esquema"), None);
    }

    #[test]
    fn trusts_a_name_only_when_every_address_it_resolves_to_is_trusted() {
        let ip = |text: &str| -> IpAddr { text.parse().expect("ip") };
        assert!(all_trusted(&[ip("100.64.10.20")]));
        assert!(all_trusted(&[
            ip("100.64.10.20"),
            ip("fd7a:115c:a1e0::2039:d12b")
        ]));
        assert!(!all_trusted(&[ip("100.64.10.20"), ip("203.0.113.9")]));
        assert!(!all_trusted(&[]));
    }

    #[test]
    fn reads_the_port_with_a_scheme_default() {
        assert_eq!(port_of("http://lunare:7342"), 7342);
        assert_eq!(port_of("http://[::1]:9"), 9);
        assert_eq!(port_of("http://lunare/x"), 80);
        assert_eq!(port_of("https://lunare"), 443);
    }

    #[test]
    fn rejects_untrusted_or_unresolved_ts_net_domains() {
        assert!(!is_trusted_url("http://attacker.ts.net:7342"));
        assert!(!is_trusted_url("http://unresolvable.tail1234.ts.net:7342"));
    }
}
