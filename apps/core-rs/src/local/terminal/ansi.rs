/// Drops terminal control sequences (CSI/OSC/charset) so a replay buffer
/// reads as text; TUIs redraw so much that the raw tail is mostly noise.
pub fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\x1b' => match chars.next() {
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\x07' || (next == '\x1b' && chars.next() == Some('\\')) {
                            break;
                        }
                    }
                }
                Some('(' | ')' | '#') => {
                    chars.next();
                }
                _ => {}
            },
            '\r' | '\x07' | '\x08' => {}
            other => output.push(other),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::strip_ansi;

    #[test]
    fn strips_colors_cursor_moves_and_titles() {
        assert_eq!(
            strip_ansi("\x1b[38;2;1;2;3mAná\x1b[m\x1b[2Alise\x1b]0;titulo\x07 ok\r\n"),
            "Análise ok\n"
        );
    }
}
