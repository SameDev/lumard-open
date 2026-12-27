use base64::Engine as _;

use super::LlmImage;

pub fn is_openai_supported_mime(mime: &str) -> bool {
    matches!(
        mime.trim().to_ascii_lowercase().as_str(),
        "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp"
    )
}

pub fn is_anthropic_supported_mime(mime: &str) -> bool {
    matches!(
        mime.trim().to_ascii_lowercase().as_str(),
        "image/jpeg" | "image/png" | "image/gif" | "image/webp"
    )
}

pub fn is_gemini_supported_mime(mime: &str) -> bool {
    matches!(
        mime.trim().to_ascii_lowercase().as_str(),
        "image/jpeg" | "image/png" | "image/webp" | "image/heic" | "image/heif"
    )
}

pub fn extract_svg_text(image: &LlmImage) -> Option<String> {
    let mime_lower = image.mime_type.to_ascii_lowercase();
    let data_trimmed = image.data.trim();
    if !mime_lower.contains("svg")
        && !data_trimmed.starts_with("data:image/svg")
        && !data_trimmed.starts_with("<svg")
        && !data_trimmed.starts_with("<?xml")
    {
        return None;
    }
    if data_trimmed.starts_with("<svg") || data_trimmed.starts_with("<?xml") {
        return Some(data_trimmed.to_string());
    }
    let payload = if let Some((_header, body)) = data_trimmed.split_once(',') {
        body
    } else {
        data_trimmed
    };
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(payload.trim()) {
        if let Ok(text) = String::from_utf8(bytes) {
            if text.contains("<svg") {
                return Some(text);
            }
        }
    }
    None
}

fn rasterize_svg_bytes(svg_bytes: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("rsvg-convert")
        .args(["-f", "png"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(svg_bytes);
    }
    let output = child.wait_with_output().ok()?;
    if output.status.success() && !output.stdout.is_empty() {
        Some(output.stdout)
    } else {
        None
    }
}

pub fn rasterize_svg_to_png(image: &LlmImage) -> Option<LlmImage> {
    let svg_text = extract_svg_text(image)?;
    let png_bytes = rasterize_svg_bytes(svg_text.as_bytes())?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    let name = image.file_name.as_ref().map(|n| {
        if n.to_ascii_lowercase().ends_with(".svg") {
            format!("{}.png", &n[..n.len() - 4])
        } else {
            format!("{n}.png")
        }
    });
    Some(LlmImage {
        mime_type: "image/png".to_string(),
        data: format!("data:image/png;base64,{encoded}"),
        file_name: name,
    })
}

pub(super) fn image_data_url(image: &LlmImage) -> String {
    if image.data.starts_with("data:") {
        image.data.clone()
    } else {
        format!("data:{};base64,{}", image.mime_type, image.data)
    }
}
