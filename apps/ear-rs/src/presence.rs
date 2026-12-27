use std::process::Command;

/// Whether the user is at the machine, judged by logind: a locked or idle
/// session means a spoken alert would talk to an empty room (Telegram
/// already carries the alert in that case). Unknown counts as present.
pub fn user_is_present() -> bool {
    let Ok(output) = Command::new("loginctl")
        .args(["show-session", "auto", "-p", "LockedHint", "-p", "IdleHint"])
        .output()
    else {
        return true;
    };
    present_from_hints(&String::from_utf8_lossy(&output.stdout))
}

const OWN_MIC_APPS: [&str; 4] = ["pw-record", "lumard", "parec", "pactl"];

/// Whether another app holds the microphone, i.e. The user is in a call or
/// dictating. The ear's own capture and the echo-cancel streams (which carry
/// no application name) do not count. Unknown counts as not in a call.
pub fn in_call() -> bool {
    let Ok(output) = Command::new("pactl")
        .args(["list", "source-outputs"])
        .output()
    else {
        return false;
    };
    other_app_has_mic(&String::from_utf8_lossy(&output.stdout))
}

fn other_app_has_mic(source_outputs: &str) -> bool {
    source_outputs
        .split("Source Output #")
        .skip(1)
        .filter_map(|block| {
            block
                .lines()
                .find_map(|line| line.trim().strip_prefix("application.name = "))
        })
        .map(|name| name.trim_matches('"').to_lowercase())
        .any(|name| !OWN_MIC_APPS.iter().any(|own| name.contains(own)))
}

fn present_from_hints(hints: &str) -> bool {
    !hints
        .lines()
        .any(|line| line.trim() == "LockedHint=yes" || line.trim() == "IdleHint=yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_other_apps_on_the_mic_count_as_a_call() {
        let ours = "Source Output #1\n\t\tmedia.name = \"Echo-Cancel Capture\"\nSource Output #2\n\t\tapplication.name = \"pw-record\"\n";
        assert!(!other_app_has_mic(ours));
        let call = format!("{ours}Source Output #3\n\t\tapplication.name = \"Google Chrome\"\n");
        assert!(other_app_has_mic(&call));
        assert!(!other_app_has_mic(""));
    }

    #[test]
    fn locked_or_idle_sessions_are_absent() {
        assert!(present_from_hints("IdleHint=no\nLockedHint=no\n"));
        assert!(!present_from_hints("IdleHint=no\nLockedHint=yes\n"));
        assert!(!present_from_hints("IdleHint=yes\nLockedHint=no\n"));
        assert!(present_from_hints(""));
    }
}
