use lumard_language::tr;
use std::path::PathBuf;
use std::time::Duration;

use regex::Regex;
use serde::Serialize;
use thiserror::Error;
use tokio::process::Command;

use crate::config::Config;

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("BROWSER_NOT_CONFIGURED")]
    NotConfigured,
    #[error(
        "{}",
        tr("apenas URLs HTTPS são permitidas", "only HTTPS URLs are allowed")
    )]
    InvalidUrl,
    #[error(
        "{}",
        tr(
            "navegador indisponível ou página não carregada",
            "browser unavailable or page not loaded"
        )
    )]
    Unavailable,
}

use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPage {
    pub url: String,
    pub title: String,
    pub text: String,
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct BrowserClient {
    pub configured: bool,
    executable: PathBuf,
    data_dir: PathBuf,
}

impl BrowserClient {
    pub fn new(executable: &str, data_dir: PathBuf) -> Self {
        Self {
            configured: !executable.is_empty() && PathBuf::from(executable).is_file(),
            executable: PathBuf::from(executable),
            data_dir,
        }
    }

    pub fn from_config(config: &Config) -> Self {
        let executable = if !config.chromium_path.is_empty() {
            config.chromium_path.clone()
        } else {
            std::env::var_os("PATH")
                .and_then(|path| {
                    std::env::split_paths(&path)
                        .flat_map(|directory| {
                            [
                                directory.join("chromium"),
                                directory.join("chromium-browser"),
                                directory.join("google-chrome"),
                            ]
                        })
                        .find(|candidate| candidate.is_file())
                })
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        Self::new(&executable, config.data_dir.clone())
    }

    pub async fn open(&self, raw_url: &str) -> Result<BrowserPage, BrowserError> {
        if !self.configured {
            return Err(BrowserError::NotConfigured);
        }
        let url = url::Url::parse(raw_url.trim()).map_err(|_| BrowserError::InvalidUrl)?;
        if url.scheme() != "https" || url.host_str().is_none() {
            return Err(BrowserError::InvalidUrl);
        }
        let profile = self
            .data_dir
            .join(format!("browser-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&profile)
            .await
            .map_err(|_| BrowserError::Unavailable)?;
        let user_data_dir = format!("--user-data-dir={}", profile.display());
        let mut command = Command::new(&self.executable);
        command
            .args([
                "--headless=new",
                "--disable-gpu",
                "--disable-extensions",
                "--incognito",
                "--dump-dom",
                "--virtual-time-budget=10000",
                &user_data_dir,
            ])
            .arg(url.as_str())
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", std::env::var("HOME").unwrap_or_default())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let output = tokio::time::timeout(Duration::from_secs(20), command.output())
            .await
            .map_err(|_| BrowserError::Unavailable)?
            .map_err(|_| BrowserError::Unavailable)?;
        let _ = tokio::fs::remove_dir_all(&profile).await;
        if !output.status.success() || output.stdout.is_empty() {
            return Err(BrowserError::Unavailable);
        }
        let html = String::from_utf8_lossy(&output.stdout).into_owned();
        let title_re =
            Regex::new(r"(?is)<title[^>]*>(.*?)</title>").map_err(|_| BrowserError::Unavailable)?;
        let strip_re = Regex::new(
            r"(?is)<script[^>]*>.*?</script>|<style[^>]*>.*?</style>|<nav[^>]*>.*?</nav>|<footer[^>]*>.*?</footer>|<header[^>]*>.*?</header>|<aside[^>]*>.*?</aside>|<[^>]+>",
        )
        .map_err(|_| BrowserError::Unavailable)?;
        let title = title_re
            .captures(&html)
            .and_then(|capture| capture.get(1))
            .map(|value| html_unescape(value.as_str()).trim().to_string())
            .unwrap_or_default();
        let metadata = extract_metadata(&html);
        let text = html_unescape(&strip_re.replace_all(&html, " "))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(60_000)
            .collect();
        Ok(BrowserPage {
            url: url.to_string(),
            title,
            text,
            metadata,
        })
    }
}

fn extract_metadata(html: &str) -> HashMap<String, String> {
    let mut meta = HashMap::new();
    let meta_tag_re = Regex::new(r#"(?is)<meta\s+([^>]+)>"#).ok();
    let attr_re = Regex::new(r#"(?is)(name|property|content)\s*=\s*["']([^"']*)["']"#).ok();

    if let (Some(tag_re), Some(a_re)) = (meta_tag_re, attr_re) {
        for cap in tag_re.captures_iter(html) {
            let attrs_str = cap.get(1).map(|m| m.as_str()).unwrap_or("");
            let mut key = None;
            let mut content = None;
            for attr in a_re.captures_iter(attrs_str) {
                let attr_name = attr
                    .get(1)
                    .map(|m| m.as_str().to_lowercase())
                    .unwrap_or_default();
                let attr_val = attr.get(2).map(|m| m.as_str()).unwrap_or("");
                if attr_name == "name" || attr_name == "property" {
                    key = Some(attr_val.to_lowercase());
                } else if attr_name == "content" {
                    content = Some(html_unescape(attr_val).trim().to_string());
                }
            }
            if let (Some(k), Some(c)) = (key, content) {
                if !k.is_empty() && !c.is_empty() {
                    meta.insert(k, c);
                }
            }
        }
    }
    meta
}

fn html_unescape(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_metadata() {
        let html = r#"
            <!DOCTYPE html>
            <html>
            <head>
                <meta charset="utf-8">
                <meta name="description" content="A description here">
                <meta property="og:title" content="OpenGraph Title">
                <meta property="og:image" content="https://example.com/banner.jpg">
                <meta name="twitter:card" content="summary_large_image">
            </head>
            <body>Content</body>
            </html>
        "#;
        let meta = extract_metadata(html);
        assert_eq!(
            meta.get("description").map(String::as_str),
            Some("A description here")
        );
        assert_eq!(
            meta.get("og:title").map(String::as_str),
            Some("OpenGraph Title")
        );
        assert_eq!(
            meta.get("og:image").map(String::as_str),
            Some("https://example.com/banner.jpg")
        );
        assert_eq!(
            meta.get("twitter:card").map(String::as_str),
            Some("summary_large_image")
        );
    }
}
