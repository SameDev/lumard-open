use url::Url;

const MAX_URL_CHARS: usize = 2_000;

pub const SITES: &[&str] = &["youtube", "google", "github", "maps", "wikipedia"];

/// The site with its article for "pesquisando X <em> …": "no YouTube", "na Wikipédia".
pub fn site_in(site: &str) -> &'static str {
    match site {
        "youtube" => "no YouTube",
        "google" => "no Google",
        "github" => "no GitHub",
        "maps" => "no Google Maps",
        "wikipedia" => "na Wikipédia",
        _ => "no site",
    }
}

pub fn site_label(site: &str) -> &'static str {
    match site {
        "youtube" => "o YouTube",
        "google" => "o Google",
        "github" => "o GitHub",
        "maps" => "o Google Maps",
        "wikipedia" => "a Wikipédia",
        _ => "o site",
    }
}

/// A site's home page, or its search results when `query` is given. The query
/// is percent-encoded by `Url`, so it can only ever be a parameter value.
pub fn site_url(site: &str, query: Option<&str>) -> Option<String> {
    let query = query.map(str::trim).filter(|query| !query.is_empty());
    let (home, search_base, key) = match site {
        "youtube" => (
            "https://www.youtube.com/",
            "https://www.youtube.com/results",
            "search_query",
        ),
        "google" => (
            "https://www.google.com/",
            "https://www.google.com/search",
            "q",
        ),
        "github" => ("https://github.com/", "https://github.com/search", "q"),
        "maps" => (
            "https://www.google.com/maps",
            "https://www.google.com/maps/search/",
            "q",
        ),
        "wikipedia" => (
            "https://pt.wikipedia.org/",
            "https://pt.wikipedia.org/w/index.php",
            "search",
        ),
        _ => return None,
    };
    let Some(query) = query else {
        return Some(home.to_string());
    };
    if site == "maps" {
        let mut url = Url::parse(search_base).ok()?;
        url.path_segments_mut().ok()?.pop_if_empty().push(query);
        return Some(url.into());
    }
    Url::parse_with_params(search_base, [(key, query)])
        .ok()
        .map(Into::into)
}

/// Only plain `https://host/...`: no credentials, no other schemes, bounded length.
pub fn validate_https_url(input: &str) -> Result<String, &'static str> {
    let input = input.trim();
    if input.is_empty() || input.chars().count() > MAX_URL_CHARS {
        return Err("URL vazia ou longa demais.");
    }
    let url = Url::parse(input).map_err(|_| "URL inválida.")?;
    if url.scheme() != "https" {
        return Err("Só abro endereços https://.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Não abro endereços com usuário ou senha embutidos.");
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("URL sem domínio.");
    }
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_search_urls_with_the_query_encoded() {
        assert_eq!(
            site_url("youtube", Some("lofi hip hop & café")).unwrap(),
            "https://www.youtube.com/results?search_query=lofi+hip+hop+%26+caf%C3%A9"
        );
        assert_eq!(
            site_url("youtube", None).unwrap(),
            "https://www.youtube.com/"
        );
        assert_eq!(
            site_url("youtube", Some("  ")).unwrap(),
            "https://www.youtube.com/"
        );
        assert_eq!(
            site_url("maps", Some("padaria perto")).unwrap(),
            "https://www.google.com/maps/search/padaria%20perto"
        );
        assert!(site_url("desconhecido", Some("x")).is_none());
    }

    #[test]
    fn accepts_only_plain_https_urls() {
        assert!(validate_https_url("https://www.youtube.com/watch?v=abc").is_ok());
        for bad in [
            "http://example.com",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://user:pw@example.com",
            "ftp://x.com",
            "https://",
            "não é url",
            "",
        ] {
            assert!(
                validate_https_url(bad).is_err(),
                "{bad} deveria ser recusada"
            );
        }
        assert!(validate_https_url(&format!("https://example.com/{}", "a".repeat(2_100))).is_err());
    }
}
