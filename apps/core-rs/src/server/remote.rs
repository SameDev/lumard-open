use lumard_language::tr;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Json, Response};
use serde_json::json;

use super::{bearer_matches, ws_protocol_matches};

const MAX_FAILURES: u32 = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(300);
const LOCKOUT: Duration = Duration::from_secs(600);

/// Marks a request that came in through the remote listener, so the handlers
/// that care (who approved a confirmation) can say so in the audit.
#[derive(Debug, Clone, Copy)]
pub struct RemoteOrigin;

/// Where a remote client may come from: the machine itself, the home LAN
/// (private IPv4 ranges) or the tailnet (Tailscale's CGNAT range and its IPv6
/// prefix). Anything else — a public address, a bridged container network
/// that is not private — is refused even if it reaches the socket.
pub fn is_allowed_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => allowed_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => allowed_v4(v4),
            None => v6.is_loopback() || in_tailnet_v6(v6),
        },
    }
}

fn allowed_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_loopback()
        || a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 100 && (64..=127).contains(&b))
}

fn in_tailnet_v6(ip: Ipv6Addr) -> bool {
    ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0]
}

/// The remote listener never binds a wildcard or a public address: the
/// address it is given must itself be one clients are allowed to come from.
pub fn is_allowed_bind(addr: SocketAddr) -> bool {
    !addr.ip().is_unspecified() && is_allowed_address(addr.ip())
}

#[derive(Default)]
pub struct RemoteGuard {
    failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl RemoteGuard {
    fn locked(&self, ip: IpAddr, now: Instant) -> bool {
        let failures = self.failures.lock().expect("remote guard poisoned");
        failures.get(&ip).is_some_and(|(count, last)| {
            *count >= MAX_FAILURES && now.duration_since(*last) < LOCKOUT
        })
    }

    fn record_failure(&self, ip: IpAddr, now: Instant) {
        let mut failures = self.failures.lock().expect("remote guard poisoned");
        let entry = failures.entry(ip).or_insert((0, now));
        if (now.duration_since(entry.1) > FAILURE_WINDOW && entry.0 < MAX_FAILURES)
            || now.duration_since(entry.1) >= LOCKOUT
        {
            *entry = (0, now);
        }
        entry.0 += 1;
        entry.1 = now;
    }

    fn record_success(&self, ip: IpAddr) {
        self.failures
            .lock()
            .expect("remote guard poisoned")
            .remove(&ip);
    }
}

#[derive(Clone)]
pub struct RemoteAccess {
    token: Arc<String>,
    guard: Arc<RemoteGuard>,
}

impl RemoteAccess {
    pub fn new(token: String) -> Self {
        RemoteAccess {
            token: Arc::new(token),
            guard: Arc::new(RemoteGuard::default()),
        }
    }
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "code": code, "message": message }))).into_response()
}

/// Auth for the remote listener: peer address allowed, not locked out, and
/// the remote token (its own secret, not the desktop's) as a bearer or as the
/// WebSocket subprotocol. Five wrong tokens from one address lock it out for
/// ten minutes; every accepted request is logged with who and what.
pub async fn remote_auth_middleware(
    State(remote): State<RemoteAccess>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request<Body>,
    next: Next,
) -> Response {
    let ip = peer.ip();
    if !is_allowed_address(ip) {
        tracing::warn!(%ip, "acesso remoto recusado: origem fora das redes permitidas");
        return refuse(
            StatusCode::FORBIDDEN,
            "FORBIDDEN_NETWORK",
            tr("Origem não permitida.", "Origin not allowed."),
        );
    }
    if remote.guard.locked(ip, Instant::now()) {
        tracing::warn!(%ip, "acesso remoto bloqueado por tentativas erradas");
        return refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "LOCKED_OUT",
            tr(
                "Muitas tentativas erradas. Tente de novo em alguns minutos.",
                "Too many wrong attempts. Try again in a few minutes.",
            ),
        );
    }
    let authorized =
        bearer_matches(&request, &remote.token) || ws_protocol_matches(&request, &remote.token);
    if !authorized {
        remote.guard.record_failure(ip, Instant::now());
        tracing::warn!(%ip, "acesso remoto com credencial inválida");
        return refuse(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "Missing or invalid credentials",
        );
    }
    remote.guard.record_success(ip);
    tracing::info!(%ip, method = %request.method(), path = %request.uri().path(), "acesso remoto");
    request.extensions_mut().insert(RemoteOrigin);
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::Extension;
    use axum::middleware::from_fn_with_state;
    use axum::routing::get;
    use axum::Router;
    use tower::ServiceExt;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("ip")
    }

    #[test]
    fn allows_loopback_lan_and_tailnet_only() {
        for allowed in [
            "127.0.0.1",
            "::1",
            "192.168.0.10",
            "10.0.0.7",
            "172.16.4.1",
            "172.31.255.1",
            "100.64.10.20",
            "100.64.0.1",
            "100.127.255.255",
            "fd7a:115c:a1e0::2039:d12b",
            "::ffff:192.168.1.5",
        ] {
            assert!(
                is_allowed_address(ip(allowed)),
                "{allowed} should be allowed"
            );
        }
        for denied in [
            "8.8.8.8",
            "172.32.0.1",
            "172.15.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "169.254.1.1",
            "2804:48d8::1",
            "fd7b::1",
            "::ffff:8.8.8.8",
            "192.169.0.1",
        ] {
            assert!(!is_allowed_address(ip(denied)), "{denied} should be denied");
        }
    }

    #[test]
    fn never_binds_a_wildcard_or_public_address() {
        assert!(is_allowed_bind("100.64.10.20:7342".parse().expect("addr")));
        assert!(is_allowed_bind("192.168.0.10:7342".parse().expect("addr")));
        assert!(!is_allowed_bind("0.0.0.0:7342".parse().expect("addr")));
        assert!(!is_allowed_bind("[::]:7342".parse().expect("addr")));
        assert!(!is_allowed_bind("203.0.113.5:7342".parse().expect("addr")));
    }

    #[test]
    fn locks_an_address_after_repeated_failures_and_forgets_on_success() {
        let guard = RemoteGuard::default();
        let (address, other, start) = (ip("100.99.0.2"), ip("100.99.0.3"), Instant::now());
        for _ in 0..MAX_FAILURES {
            assert!(!guard.locked(address, start));
            guard.record_failure(address, start);
        }
        assert!(guard.locked(address, start));
        assert!(!guard.locked(other, start));
        assert!(!guard.locked(address, start + LOCKOUT + Duration::from_secs(1)));
        let guard = RemoteGuard::default();
        guard.record_failure(address, start);
        guard.record_success(address);
        assert!(guard.failures.lock().expect("lock").is_empty());
    }

    fn app(token: &str) -> Router {
        Router::new()
            .route(
                "/x",
                get(|origin: Option<Extension<RemoteOrigin>>| async move {
                    if origin.is_some() {
                        "remote"
                    } else {
                        "local"
                    }
                }),
            )
            .route_layer(from_fn_with_state(
                RemoteAccess::new(token.to_string()),
                remote_auth_middleware,
            ))
    }

    async fn call(app: &Router, peer: &str, bearer: Option<&str>) -> StatusCode {
        let mut builder = Request::builder().uri("/x");
        if let Some(bearer) = bearer {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        let mut request = builder.body(Body::empty()).expect("request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(ip(peer), 40_000)));
        app.clone()
            .oneshot(request)
            .await
            .expect("response")
            .status()
    }

    #[tokio::test]
    async fn accepts_the_remote_token_from_an_allowed_address() {
        let app = app("segredo-remoto");
        assert_eq!(
            call(&app, "100.99.0.2", Some("segredo-remoto")).await,
            StatusCode::OK
        );
        assert_eq!(
            call(&app, "192.168.0.40", Some("segredo-remoto")).await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn refuses_other_networks_wrong_tokens_and_a_locked_address() {
        let app = app("segredo-remoto");
        assert_eq!(
            call(&app, "8.8.8.8", Some("segredo-remoto")).await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(&app, "100.99.0.2", None).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(&app, "100.99.0.2", Some("errado")).await,
            StatusCode::UNAUTHORIZED
        );
        for _ in 0..MAX_FAILURES {
            call(&app, "100.99.0.9", Some("errado")).await;
        }
        assert_eq!(
            call(&app, "100.99.0.9", Some("segredo-remoto")).await,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            call(&app, "100.99.0.2", Some("segredo-remoto")).await,
            StatusCode::OK
        );
    }

    #[test]
    fn resets_failure_counter_after_lockout_expires() {
        let guard = RemoteGuard::default();
        let peer: IpAddr = "100.99.0.9".parse().unwrap();
        let t0 = Instant::now();

        for _ in 0..MAX_FAILURES {
            guard.record_failure(peer, t0);
        }
        assert!(guard.locked(peer, t0));

        let t1 = t0 + LOCKOUT;
        assert!(!guard.locked(peer, t1));

        guard.record_failure(peer, t1);
        assert!(!guard.locked(peer, t1));
    }
}
