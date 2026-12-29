use lumard_language::{tr, trf};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use regex::Regex;
use serde_json::{json, Value};

use crate::security::redaction::redact_sensitive_text;
use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome};

const CACHE_TTL: Duration = Duration::from_secs(300);
const CACHE_MAX: usize = 64;
const DEFAULT_LIMIT: usize = 6;
const MAX_LIMIT: usize = 8;
const MAX_PER_DOMAIN: usize = 2;
fn default_region() -> &'static str {
    tr("br-pt", "us-en")
}

type CacheEntries = HashMap<String, (Instant, Vec<Hit>)>;

static CACHE: LazyLock<Mutex<CacheEntries>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub struct WebSearchTool {
    pub configured: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

enum SearchFailure {
    Blocked,
    Unavailable,
}

fn unavailable(code: &'static str, message: &str) -> ToolOutcome {
    ToolOutcome::err(
        code,
        message,
        tr("Busca na web indisponível", "Web search unavailable"),
    )
}

fn decode_entities(value: &str) -> String {
    static NUM_ENTITY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"&#(?:(x[0-9a-fA-F]+)|([0-9]+));").unwrap());
    let standard = value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    NUM_ENTITY
        .replace_all(&standard, |caps: &regex::Captures| {
            if let Some(hex_match) = caps.get(1) {
                let hex_str = hex_match.as_str().trim_start_matches(['x', 'X']);
                if let Ok(code) = u32::from_str_radix(hex_str, 16) {
                    if let Some(ch) = char::from_u32(code) {
                        return ch.to_string();
                    }
                }
            } else if let Some(dec_match) = caps.get(2) {
                if let Ok(code) = dec_match.as_str().parse::<u32>() {
                    if let Some(ch) = char::from_u32(code) {
                        return ch.to_string();
                    }
                }
            }
            caps.get(0)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default()
        })
        .into_owned()
}

fn clean_text(value: &str, max: usize) -> String {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
    let stripped = decode_entities(&TAGS.replace_all(value, ""));
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    redact_sensitive_text(&collapsed)
        .chars()
        .take(max)
        .collect()
}

/// The page behind a DuckDuckGo redirect, without tracking parameters.
pub(crate) fn resolve_target(raw: &str) -> Option<String> {
    let mut raw = decode_entities(raw);
    if raw.starts_with("//") {
        raw = format!("https:{raw}");
    }
    let parsed = url::Url::parse(&raw).ok()?;
    let target = parsed
        .query_pairs()
        .find(|(key, _)| key == "uddg")
        .map(|(_, value)| value.into_owned())
        .unwrap_or(raw);
    let mut target = url::Url::parse(&target).ok()?;
    if target.scheme() != "https" || target.host_str()?.ends_with("duckduckgo.com") {
        return None;
    }
    let kept: Vec<(String, String)> = target
        .query_pairs()
        .filter(|(key, _)| {
            let key = key.to_lowercase();
            !(key.starts_with("utm_")
                || matches!(
                    key.as_str(),
                    "fbclid" | "gclid" | "msclkid" | "ref" | "ref_src"
                ))
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if kept.is_empty() {
        target.set_query(None);
    } else {
        target.query_pairs_mut().clear().extend_pairs(kept);
    }
    target.set_fragment(None);
    Some(target.to_string())
}

pub(crate) fn parse_duckduckgo_html(html: &str) -> Vec<Hit> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<a\s+[^>]*class="[^"]*result__a[^"]*"[^>]*>(.*?)</a>"#).unwrap()
    });
    static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="([^"]+)""#).unwrap());
    static SNIPPET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)<(?:a|div)\s+[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</(?:a|div)>"#,
        )
        .unwrap()
    });
    let mut hits = Vec::new();
    for block in html.split(r#"<h2 class="result__title">"#).skip(1) {
        let Some(link) = LINK.captures(block) else {
            continue;
        };
        let tag = link.get(0).map(|value| value.as_str()).unwrap_or("");
        let Some(href) = HREF.captures(tag).and_then(|capture| capture.get(1)) else {
            continue;
        };
        let Some(url) = resolve_target(href.as_str()) else {
            continue;
        };
        let title = clean_text(link.get(1).map(|value| value.as_str()).unwrap_or(""), 240);
        let snippet = SNIPPET
            .captures(block)
            .map(|capture| {
                clean_text(
                    capture.get(1).map(|value| value.as_str()).unwrap_or(""),
                    500,
                )
            })
            .unwrap_or_default();
        if !title.is_empty() {
            hits.push(Hit {
                title,
                url,
                snippet,
            });
        }
    }
    hits
}

pub(crate) fn parse_duckduckgo_lite(html: &str) -> Vec<Hit> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<a\s+[^>]*class=['"]result-link['"][^>]*>(.*?)</a>"#).unwrap()
    });
    static HREF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"href=['"]([^'"]+)['"]"#).unwrap());
    static SNIPPET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<td\s+[^>]*class=['"]result-snippet['"][^>]*>(.*?)</td>"#).unwrap()
    });
    let snippets: Vec<String> = SNIPPET
        .captures_iter(html)
        .map(|capture| {
            clean_text(
                capture.get(1).map(|value| value.as_str()).unwrap_or(""),
                500,
            )
        })
        .collect();
    LINK.captures_iter(html)
        .enumerate()
        .filter_map(|(index, link)| {
            let tag = link.get(0)?.as_str();
            let url = resolve_target(HREF.captures(tag)?.get(1)?.as_str())?;
            let title = clean_text(link.get(1)?.as_str(), 240);
            (!title.is_empty()).then(|| Hit {
                title,
                url,
                snippet: snippets.get(index).cloned().unwrap_or_default(),
            })
        })
        .collect()
}

pub(crate) fn decode_bing_url(raw: &str) -> Option<String> {
    let raw = decode_entities(raw);
    let parsed = url::Url::parse(&raw).ok()?;
    if let Some((_, u_val)) = parsed.query_pairs().find(|(k, _)| k == "u") {
        if let Some(body) = u_val.strip_prefix("a1") {
            use base64::Engine as _;
            let trimmed = body.trim_end_matches('=');
            let mut padded = trimmed.to_string();
            while padded.len() % 4 != 0 {
                padded.push('=');
            }
            if let Ok(bytes) = base64::engine::general_purpose::URL_SAFE
                .decode(&padded)
                .or_else(|_| base64::engine::general_purpose::STANDARD.decode(&padded))
            {
                if let Ok(decoded_str) = String::from_utf8(bytes) {
                    if decoded_str.starts_with("https://") {
                        return Some(decoded_str);
                    }
                }
            }
        }
    }
    if raw.starts_with("https://") && !raw.contains("bing.com/ck/") {
        Some(raw)
    } else {
        None
    }
}

pub(crate) fn parse_bing_html(html: &str) -> Vec<Hit> {
    static ALGO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<li[^>]*class="[^"]*b_algo[^"]*"[^>]*>(.*?)</li>"#).unwrap()
    });
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<h2[^>]*><a[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap()
    });
    static SNIPPET_CLAMP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<p[^>]*class="[^"]*b_lineclamp[^"]*"[^>]*>(.*?)</p>"#).unwrap()
    });
    static SNIPPET_CAPTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<div[^>]*class="[^"]*b_caption[^"]*"[^>]*>.*?<p[^>]*>(.*?)</p>"#).unwrap()
    });

    let mut hits = Vec::new();
    for block in ALGO.captures_iter(html) {
        let algo_content = block.get(1).map(|m| m.as_str()).unwrap_or("");
        let Some(link_cap) = LINK.captures(algo_content) else {
            continue;
        };
        let raw_href = link_cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let Some(url) = decode_bing_url(raw_href) else {
            continue;
        };
        let raw_title = link_cap.get(2).map(|m| m.as_str()).unwrap_or("");
        let title = clean_text(raw_title, 240);
        if title.is_empty() {
            continue;
        }

        let snippet_raw = SNIPPET_CLAMP
            .captures(algo_content)
            .or_else(|| SNIPPET_CAPTION.captures(algo_content))
            .and_then(|cap| cap.get(1))
            .map(|m| m.as_str())
            .unwrap_or("");
        let snippet = clean_text(snippet_raw, 500);

        hits.push(Hit {
            title,
            url,
            snippet,
        });
    }
    hits
}

/// De-duplicated by URL, at most two per site, so one domain can't fill the list.
pub(crate) fn diversify(hits: Vec<Hit>, limit: usize) -> Vec<Hit> {
    let mut seen = Vec::new();
    let mut per_domain: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for hit in hits {
        let key = hit.url.trim_end_matches('/').to_string();
        let domain = url::Url::parse(&hit.url)
            .ok()
            .and_then(|parsed| {
                parsed
                    .host_str()
                    .map(|host| host.trim_start_matches("www.").to_string())
            })
            .unwrap_or_default();
        if seen.contains(&key) || per_domain.get(&domain).copied().unwrap_or(0) >= MAX_PER_DOMAIN {
            continue;
        }
        seen.push(key);
        *per_domain.entry(domain).or_default() += 1;
        out.push(hit);
        if out.len() >= limit {
            break;
        }
    }
    out
}

fn looks_blocked(status: u16, body: &str) -> bool {
    matches!(status, 202 | 403 | 429)
        || body.contains("anomaly-modal")
        || body.contains("Unfortunately, bots")
}

async fn fetch_bing(
    client: &reqwest::Client,
    query: &str,
    region: &str,
    limit: usize,
) -> Result<Vec<Hit>, SearchFailure> {
    let lang = match region {
        "br-pt" => "pt-BR",
        "us-en" => "en-US",
        _ => tr("pt-BR", "en-US"),
    };
    let count_str = limit.to_string();
    let params = [("q", query), ("count", &count_str), ("setlang", lang)];
    let res = client
        .get("https://www.bing.com/search")
        .query(&params)
        .send()
        .await;
    match res {
        Ok(response) => {
            let status = response.status().as_u16();
            if status >= 400 {
                return Err(SearchFailure::Unavailable);
            }
            let body = response.text().await.unwrap_or_default();
            let hits = parse_bing_html(&body);
            Ok(hits)
        }
        Err(_) => Err(SearchFailure::Unavailable),
    }
}

async fn fetch(
    client: &reqwest::Client,
    query: &str,
    region: &str,
    recency: &str,
    limit: usize,
) -> Result<(Vec<Hit>, &'static str), SearchFailure> {
    let mut params = vec![("q", query), ("kl", region)];
    if !recency.is_empty() {
        params.push(("df", recency));
    }
    let mut ddg_blocked = false;
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let html = client
            .get("https://html.duckduckgo.com/html/")
            .query(&params)
            .send()
            .await;
        if let Ok(response) = html {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            if looks_blocked(status, &body) {
                ddg_blocked = true;
            } else {
                let hits = parse_duckduckgo_html(&body);
                if !hits.is_empty() {
                    return Ok((hits, "duckduckgo"));
                }
            }
        }
        let lite = client
            .post("https://lite.duckduckgo.com/lite/")
            .form(&params)
            .send()
            .await;
        if let Ok(response) = lite {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            if looks_blocked(status, &body) {
                ddg_blocked = true;
            } else {
                let hits = parse_duckduckgo_lite(&body);
                if !hits.is_empty() {
                    return Ok((hits, "duckduckgo"));
                }
            }
        }
    }

    // Fallback: Bing search (inspired by Saki)
    if let Ok(bing_hits) = fetch_bing(client, query, region, limit).await {
        if !bing_hits.is_empty() {
            return Ok((bing_hits, "bing"));
        }
    }

    Err(if ddg_blocked {
        SearchFailure::Blocked
    } else {
        SearchFailure::Unavailable
    })
}

fn cached(key: &str) -> Option<Vec<Hit>> {
    let cache = CACHE.lock().ok()?;
    let (at, hits) = cache.get(key)?;
    (at.elapsed() < CACHE_TTL).then(|| hits.clone())
}

fn remember(key: String, hits: &[Hit]) {
    if let Ok(mut cache) = CACHE.lock() {
        cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
        if cache.len() >= CACHE_MAX {
            cache.clear();
        }
        cache.insert(key, (Instant::now(), hits.to_vec()));
    }
}

#[async_trait]
impl LumardTool for WebSearchTool {
    fn name(&self) -> &'static str {
        "web.search"
    }
    fn description(&self) -> &'static str {
        tr("Pesquisa na web (DuckDuckGo) e devolve título, link, domínio e trecho de cada resultado. Envia somente a consulta; nunca conteúdo privado de projeto. Escreva consultas curtas e específicas (termos-chave, não frases), use recency para notícias e versões atuais, e faça mais de uma busca com ângulos diferentes quando o assunto for amplo. Para detalhes, abra o melhor link com browser.open_page antes de afirmar algo. Cite os links usados.", "Searches the web (DuckDuckGo) and returns title, link, domain and excerpt of each result. Sends only the query; never private project content. Write short, specific queries (key terms, not sentences), use recency for news and current versions, and do more than one search with different angles when the subject is broad. For details, open the best link with browser.open_page before claiming anything. Cite the links used.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        25_000
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "minLength": 2, "maxLength": 240 },
                "recency": { "type": "string", "enum": ["day", "week", "month", "year"], "description": tr("restringe a resultados recentes", "restricts to recent results") },
                "region": { "type": "string", "enum": ["br-pt", "us-en", "wt-wt"], "description": tr("br-pt (padrão), us-en ou wt-wt (sem região)", "us-en (default), br-pt or wt-wt (no region)") },
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT }
            },
            "required": ["query"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let query = redact_sensitive_text(input.get("query").and_then(Value::as_str).unwrap_or(""))
            .trim()
            .chars()
            .take(240)
            .collect::<String>();
        if query.chars().count() < 2 || query.contains("[REDACTED") {
            return ToolOutcome::err(
                "SEARCH_QUERY_REDACTED",
                tr(
                    "A consulta continha informação sensível e não foi enviada à busca.",
                    "The query contained sensitive information and was not sent to the search.",
                ),
                tr("Consulta de busca rejeitada", "Search query rejected"),
            );
        }
        if !self.configured {
            return unavailable(
                "SEARCH_UNAVAILABLE",
                tr(
                    "A pesquisa na internet está desativada neste ambiente.",
                    "Internet search is turned off in this environment.",
                ),
            );
        }
        let recency = match input.get("recency").and_then(Value::as_str) {
            Some("day") => "d",
            Some("week") => "w",
            Some("month") => "m",
            Some("year") => "y",
            _ => "",
        };
        let region = match input.get("region").and_then(Value::as_str) {
            Some("us-en") => "us-en",
            Some("wt-wt") => "wt-wt",
            _ => default_region(),
        };
        let limit = input
            .get("limit")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(DEFAULT_LIMIT)
            .clamp(1, MAX_LIMIT);
        let key = format!("{}|{region}|{recency}", query.to_lowercase());
        let from_cache = cached(&key);
        let was_cached = from_cache.is_some();
        let (raw, source) = match from_cache {
            Some(hits) => (hits, "cache"),
            None => {
                let client = match reqwest::Client::builder()
                    .timeout(Duration::from_secs(10))
                    .user_agent(
                        "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0",
                    )
                    .build()
                {
                    Ok(client) => client,
                    Err(_) => {
                        return unavailable(
                            "SEARCH_UNAVAILABLE",
                            tr(
                                "A pesquisa na internet falhou ou expirou.",
                                "The internet search failed or timed out.",
                            ),
                        )
                    }
                };
                match fetch(&client, &query, region, recency, limit).await {
                    Ok((hits, src)) => {
                        remember(key, &hits);
                        (hits, src)
                    }
                    Err(SearchFailure::Blocked) => {
                        return unavailable(
                            "SEARCH_BLOCKED",
                            tr("O provedor de busca bloqueou temporariamente as consultas. Tente de novo em alguns minutos ou abra uma página direto com browser.open_page.", "The search provider temporarily blocked the queries. Try again in a few minutes or open a page directly with browser.open_page."),
                        )
                    }
                    Err(SearchFailure::Unavailable) => {
                        return unavailable("SEARCH_UNAVAILABLE", tr("A pesquisa na internet falhou ou expirou.", "The internet search failed or timed out."))
                    }
                }
            }
        };
        let results: Vec<Value> = diversify(raw, limit)
            .into_iter()
            .map(|hit| {
                let domain = url::Url::parse(&hit.url)
                    .ok()
                    .and_then(|parsed| parsed.host_str().map(|host| host.trim_start_matches("www.").to_string()))
                    .unwrap_or_default();
                json!({ "title": hit.title, "url": hit.url, "domain": domain, "snippet": hit.snippet })
            })
            .collect();
        let count = results.len();
        let hint = (count == 0).then_some(tr(
            "Nenhum resultado: reformule com outros termos ou remova recency/region.",
            "No results: rephrase with other terms or remove recency/region.",
        ));
        ToolOutcome::ok(
            json!({
                "query": query,
                "source": source,
                "searchedAt": chrono::Utc::now().to_rfc3339(),
                "cached": was_cached,
                "results": results,
                "hint": hint,
            }),
            trf!(
                "{count} resultado(s) para \"{query}\"",
                "{count} result(s) for \"{query}\""
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_html_results_and_decodes_text() {
        let html = r#"
        <div class="result results_links results_links_deep web-result ">
          <h2 class="result__title">
            <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fnews%3Futm_source%3Dx%26id%3D7&amp;rut=123"><b>Example</b> &amp; News</a>
          </h2>
          <a class="result__snippet" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fnews">Snippet about the <b>news</b> &#x27;here&#x27;.</a>
        </div>
        <div class="result result--ad"><h2 class="result__title"><a class="result__a" href="//duckduckgo.com/y.js?ad_domain=shop.com">Compre já</a></h2></div>
        "#;
        let hits = parse_duckduckgo_html(html);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Example & News");
        assert_eq!(hits[0].url, "https://example.com/news?id=7");
        assert_eq!(hits[0].snippet, "Snippet about the news 'here'.");
    }

    #[test]
    fn parses_the_lite_layout_in_any_attribute_order() {
        let html = r#"
        <table>
          <tr><td>1.</td><td><a rel="nofollow" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Frust-lang.org%2F" class='result-link'>Rust Language</a></td></tr>
          <tr><td></td><td class='result-snippet'>A language empowering <b>everyone</b>.</td></tr>
          <tr><td>2.</td><td><a class='result-link' href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fdoc.rust-lang.org%2Fbook">The Book</a></td></tr>
          <tr><td></td><td class='result-snippet'>Learn Rust.</td></tr>
        </table>"#;
        let hits = parse_duckduckgo_lite(html);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].url, "https://rust-lang.org/");
        assert_eq!(hits[0].snippet, "A language empowering everyone.");
        assert_eq!(hits[1].title, "The Book");
    }

    #[test]
    fn drops_ads_non_https_and_duckduckgo_links() {
        assert!(resolve_target("//duckduckgo.com/y.js?ad_domain=x.com").is_none());
        assert!(resolve_target("//duckduckgo.com/l/?uddg=http%3A%2F%2Finsecure.com").is_none());
        assert_eq!(
            resolve_target(
                "//duckduckgo.com/l/?uddg=https%3A%2F%2Fa.com%2Fp%3Futm_medium%3De%26q%3D1%23frag"
            )
            .as_deref(),
            Some("https://a.com/p?q=1")
        );
    }

    #[test]
    fn keeps_variety_by_url_and_domain() {
        let hit = |url: &str| Hit {
            title: "t".into(),
            url: url.into(),
            snippet: String::new(),
        };
        let out = diversify(
            vec![
                hit("https://a.com/1"),
                hit("https://a.com/1/"),
                hit("https://www.a.com/2"),
                hit("https://a.com/3"),
                hit("https://b.com/1"),
            ],
            5,
        );
        let urls: Vec<&str> = out.iter().map(|hit| hit.url.as_str()).collect();
        assert_eq!(
            urls,
            ["https://a.com/1", "https://www.a.com/2", "https://b.com/1"]
        );
    }

    #[test]
    fn detects_the_provider_blocking_us() {
        assert!(looks_blocked(202, ""));
        assert!(looks_blocked(200, "<div class=\"anomaly-modal\">"));
        assert!(!looks_blocked(200, "<html>ok</html>"));
    }

    #[tokio::test]
    #[ignore = "usa a rede: cargo test live_search -- --ignored"]
    async fn live_search_returns_real_results() {
        let tool = WebSearchTool { configured: true };
        let ctx = ToolContext {
            correlation_id: "t".into(),
            local_control: false,
            tainted: false,
        };
        let outcome = tool
            .execute(
                &ctx,
                json!({ "query": "rust async trait", "recency": "year" }),
            )
            .await;
        match outcome {
            ToolOutcome::Ok { data, summary } => {
                println!("{summary}\n{data:#}");
                assert!(data["results"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty()));
            }
            ToolOutcome::Err { code, message, .. } => panic!("{code}: {message}"),
        }
    }
}
