use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

const REPLAY_LIMIT: usize = 160_000;

/// Byte offsets inside a multi-byte char (TUI spinners are braille) would
/// panic the reader thread and poison the buffer, so cut on a boundary.
pub(super) fn trim_replay(replay: &mut String) {
    if replay.len() <= REPLAY_LIMIT {
        return;
    }
    let mut cut = replay.len() - REPLAY_LIMIT;
    while !replay.is_char_boundary(cut) {
        cut += 1;
    }
    replay.drain(..cut);
}

pub(super) fn read_output(
    mut reader: Box<dyn Read + Send>,
    output: Arc<Mutex<String>>,
    total_bytes: Arc<AtomicU64>,
    events: broadcast::Sender<String>,
) {
    let mut buffer = [0u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(size) => {
                total_bytes.fetch_add(size as u64, Ordering::Relaxed);
                let data = String::from_utf8_lossy(&buffer[..size]).into_owned();
                if let Ok(mut replay) = output.lock() {
                    replay.push_str(&data);
                    trim_replay(&mut replay);
                }
                let _ = events.send(data);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_on_a_char_boundary_for_multi_byte_output() {
        let mut replay = "⣷".repeat(70_000);
        trim_replay(&mut replay);
        assert!(replay.len() <= REPLAY_LIMIT);
        assert!(replay.chars().all(|c| c == '⣷'));
    }
}
