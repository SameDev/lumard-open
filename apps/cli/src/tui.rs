use lumard_language::{tr, trf};
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};

use crate::mascot_grid;

#[derive(Clone)]
pub struct Message {
    pub role: String,
    pub content: String,
}

#[derive(Clone)]
pub struct Context {
    pub mode: String,
    pub model: String,
    pub agent: String,
    pub directory: String,
    pub project: String,
    pub session: String,
}

#[derive(Clone, Copy, PartialEq)]
enum ToolState {
    Running,
    Done,
    Failed,
}

impl ToolState {
    fn label(self) -> &'static str {
        match self {
            ToolState::Running => tr("executando", "running"),
            ToolState::Done => tr("concluído", "done"),
            ToolState::Failed => tr("falhou", "failed"),
        }
    }
}

struct ActivityTool {
    name: String,
    state: ToolState,
    summary: String,
}

pub struct Tui {
    context: Context,
    messages: Vec<Message>,
    stream_index: Option<usize>,
    input: Vec<u8>,
    scroll_offset: usize,
    activity_active: bool,
    activity_expanded: bool,
    activity_tools: Vec<ActivityTool>,
    activity_frame: usize,
    activity_screen_row: Option<usize>,
    active: bool,
    raw: Option<RawMode>,
}

impl Tui {
    pub fn enter(context: Context) -> Result<Self, String> {
        if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
            return Err(tr(
                "A tela de chat precisa de um terminal interativo.",
                "The chat screen needs an interactive terminal.",
            )
            .to_string());
        }
        let raw = RawMode::enter()?;
        let mut tui = Tui {
            context,
            messages: Vec::new(),
            stream_index: None,
            input: Vec::new(),
            scroll_offset: 0,
            activity_active: false,
            activity_expanded: false,
            activity_tools: Vec::new(),
            activity_frame: 0,
            activity_screen_row: None,
            active: true,
            raw: Some(raw),
        };
        tui.enter_screen();
        tui.draw();
        Ok(tui)
    }

    pub fn context_mut(&mut self) -> &mut Context {
        &mut self.context
    }

    pub fn push(&mut self, role: &str, content: impl Into<String>) {
        self.messages.push(Message {
            role: role.to_string(),
            content: content.into(),
        });
        self.draw();
    }

    pub fn push_stream(&mut self) {
        self.messages.push(Message {
            role: "Lumard".to_string(),
            content: String::new(),
        });
        self.stream_index = Some(self.messages.len() - 1);
        self.activity_active = true;
        self.activity_expanded = false;
        self.activity_tools.clear();
        self.activity_frame = 0;
        self.scroll_offset = 0;
        self.draw();
    }

    pub fn activity_tick(&mut self) {
        if self.activity_active {
            self.activity_frame = self.activity_frame.wrapping_add(1);
            self.draw();
        }
    }

    pub fn tool_started(&mut self, name: &str) {
        if self.activity_active {
            self.activity_tools.push(ActivityTool {
                name: name.to_string(),
                state: ToolState::Running,
                summary: String::new(),
            });
            self.draw();
        }
    }

    pub fn tool_finished(&mut self, name: &str, ok: bool, summary: &str) {
        if self.activity_active {
            if let Some(tool) = self
                .activity_tools
                .iter_mut()
                .rev()
                .find(|tool| tool.name == name && tool.state == ToolState::Running)
            {
                tool.state = if ok {
                    ToolState::Done
                } else {
                    ToolState::Failed
                };
                tool.summary = summary.to_string();
            }
            self.draw();
        }
    }

    pub fn append_stream(&mut self, text: &str) {
        if let Some(message) = self
            .stream_index
            .and_then(|index| self.messages.get_mut(index))
        {
            message.content.push_str(text);
        }
        self.draw();
    }

    pub fn replace_last(&mut self, content: &str) {
        if let Some(message) = self
            .stream_index
            .and_then(|index| self.messages.get_mut(index))
        {
            message.content = content.to_string();
        }
        self.activity_active = false;
        self.activity_expanded = false;
        self.activity_screen_row = None;
        self.draw();
    }

    pub fn read_input(&mut self) -> Result<Option<String>, String> {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        let mut escape_state = 0u8;
        let mut escape_sequence = Vec::new();
        loop {
            self.draw();
            let mut byte = [0u8; 1];
            if input.read(&mut byte).map_err(|error| error.to_string())? == 0 {
                return Ok(None);
            }
            let key = byte[0];
            if escape_state == 1 {
                escape_state = if key == b'[' { 2 } else { 0 };
                escape_sequence.clear();
                continue;
            }
            if escape_state == 2 {
                if (0x40..=0x7e).contains(&key) {
                    escape_sequence.push(key);
                    self.handle_scroll_key(&escape_sequence);
                    escape_sequence.clear();
                    escape_state = 0;
                } else if escape_sequence.len() < 32 {
                    escape_sequence.push(key);
                } else {
                    escape_sequence.clear();
                    escape_state = 0;
                }
                continue;
            }
            match key {
                3 | 4 if self.input.is_empty() => return Ok(None),
                3 => self.input.clear(),
                4 => {
                    self.input.pop();
                }
                8 | 127 => {
                    let mut text = String::from_utf8_lossy(&self.input).into_owned();
                    text.pop();
                    self.input = text.into_bytes();
                }
                10 | 13 => {
                    let bytes = std::mem::take(&mut self.input);
                    let line = String::from_utf8_lossy(&bytes).trim().to_string();
                    if !line.is_empty() {
                        return Ok(Some(line));
                    }
                }
                21 => self.input.clear(),
                27 => escape_state = 1,
                byte if byte >= 32 => self.input.push(byte),
                _ => {}
            }
        }
    }

    fn handle_scroll_key(&mut self, sequence: &[u8]) {
        if sequence.first() == Some(&b'<') {
            self.handle_mouse(sequence);
            return;
        }
        let page = usize::from(size().1.saturating_sub(6)).div_ceil(2).max(1);
        match sequence {
            b"Z" | b"1;2Z" => {
                self.context.mode = match self.context.mode.as_str() {
                    "auto" => "fast",
                    "fast" => "think",
                    "think" => "private",
                    _ => "auto",
                }
                .to_string();
                self.draw();
            }
            b"5~" => self.scroll_offset = self.scroll_offset.saturating_add(page),
            b"6~" => self.scroll_offset = self.scroll_offset.saturating_sub(page),
            b"H" | b"1~" | b"7~" => self.scroll_offset = usize::MAX,
            b"F" | b"4~" | b"8~" => self.scroll_offset = 0,
            _ => return,
        }
        self.draw();
    }

    fn handle_mouse(&mut self, sequence: &[u8]) {
        let Ok(sequence) = std::str::from_utf8(sequence) else {
            return;
        };
        let sequence = sequence
            .strip_suffix('M')
            .or_else(|| sequence.strip_suffix('m'))
            .unwrap_or(sequence);
        let Some((button, coordinates)) = sequence[1..].split_once(';') else {
            return;
        };
        let Ok(button) = button.parse::<u16>() else {
            return;
        };
        let Some((_, y)) = coordinates.split_once(';') else {
            return;
        };
        let Ok(y) = y.parse::<usize>() else {
            return;
        };
        if button & 3 == 0 && self.activity_screen_row == Some(y) {
            self.activity_expanded = !self.activity_expanded;
            self.draw();
        }
    }

    pub fn suspend(&mut self) -> Suspension<'_> {
        self.leave_screen();
        self.raw.take();
        Suspension(self)
    }

    fn enter_screen(&mut self) {
        let _ =
            std::io::stdout().write_all(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h\x1b[2J\x1b[H\x1b[?25h");
        let _ = std::io::stdout().flush();
        self.active = true;
    }

    fn leave_screen(&mut self) {
        if self.active {
            let _ = std::io::stdout().write_all(b"\x1b[?1006l\x1b[?1000l\x1b[?25h\x1b[?1049l\n");
            let _ = std::io::stdout().flush();
            self.active = false;
        }
    }

    fn resume(&mut self) {
        if !self.active {
            if let Ok(raw) = RawMode::enter() {
                self.raw = Some(raw);
                self.enter_screen();
                self.draw();
            }
        }
    }

    fn draw(&mut self) {
        if !self.active {
            return;
        }
        let (cols, rows) = size();
        let width = usize::from(cols.max(40));
        let height = usize::from(rows.max(12));
        let mut output = String::from("\x1b[2J\x1b[H");
        let full_header = width >= 72 && height >= 22;
        let full_body_height = height.saturating_sub(15);
        let mut lines = Vec::new();
        for message in &self.messages {
            if message.role == tr("Você", "You") {
                lines.extend(user_lines(&message.content, width.saturating_sub(2)));
            } else {
                lines.extend(markdown_lines(&message.content, width.saturating_sub(2)));
            }
            lines.push((String::new(), ""));
        }
        let activity_line_index = if self.activity_active {
            let spinner = ["◐", "◓", "◑", "◒"][self.activity_frame % 4];
            let index = lines.len();
            lines.push((
                trf!(
                    "  {spinner}  Pensando…  · clique para ver atividade",
                    "  {spinner}  Thinking…  · click to see activity"
                ),
                "\x1b[38;5;173;1m",
            ));
            if self.activity_expanded {
                if self.activity_tools.is_empty() {
                    lines.push((
                        tr(
                            "      Preparando a resposta…",
                            "      Preparing the answer…",
                        )
                        .to_string(),
                        "\x1b[38;5;248m",
                    ));
                } else {
                    for tool in &self.activity_tools {
                        let (mark, color) = match tool.state {
                            ToolState::Running => ("◌", "\x1b[38;5;179m"),
                            ToolState::Done => ("✓", "\x1b[38;5;114m"),
                            ToolState::Failed => ("×", "\x1b[38;5;173m"),
                        };
                        lines.push((
                            format!("      {mark} {} · {}", tool.name, tool.state.label()),
                            color,
                        ));
                        if !tool.summary.is_empty() {
                            lines.push((format!("        {}", tool.summary), "\x1b[38;5;248m"));
                        }
                    }
                }
            }
            Some(index)
        } else {
            None
        };
        let compact_header = full_header && !lines.is_empty() && lines.len() > full_body_height;
        let show_mascot = full_header && !compact_header;
        let model = self.context.model.as_str();
        let project = self.context.project.trim();
        let metadata = match (model.trim(), project) {
            ("", "") => String::new(),
            (model, "") => model.to_string(),
            ("", project) => project.to_string(),
            (model, project) => format!("{model}  ·  {project}"),
        };
        if compact_header {
            row(&mut output, 1, "LUMARD CLI", width, "\x1b[38;5;173;1m");
            row(&mut output, 2, &metadata, width, "\x1b[38;5;248m");
        } else {
            row(
                &mut output,
                2,
                "                   LUMARD CLI",
                width,
                "\x1b[38;5;173;1m",
            );
            row(
                &mut output,
                3,
                &format!("                   {metadata}"),
                width,
                "\x1b[38;5;248m",
            );
            if show_mascot {
                for index in 0..mascot_grid::DISPLAY_HEIGHT.div_ceil(2) {
                    let rendered = mascot_grid::terminal_row(index * 2);
                    output.push_str(&format!("\x1b[{};4H{}\x1b[0m", index + 1, rendered));
                }
            }
        }
        let separator_row = if compact_header {
            3
        } else if show_mascot {
            8
        } else {
            4
        };
        row(
            &mut output,
            separator_row,
            &format!("  {}", "─".repeat(width.saturating_sub(4))),
            width,
            "\x1b[38;5;236m",
        );

        let body_start = separator_row + 1;
        let body_end = height.saturating_sub(5);
        let body_height = body_end.saturating_sub(body_start).max(1);
        let max_scroll = lines.len().saturating_sub(body_height);
        self.scroll_offset = self.scroll_offset.min(max_scroll);
        let end = lines.len().saturating_sub(self.scroll_offset);
        let start = end.saturating_sub(body_height);
        self.activity_screen_row = activity_line_index
            .filter(|index| *index >= start && *index < end)
            .map(|index| body_start + index - start);
        if self.messages.is_empty() {
            let center = body_start + body_height / 2;
            row(
                &mut output,
                center.saturating_sub(2),
                "      ◈",
                width,
                "\x1b[38;5;173;1m",
            );
            row(
                &mut output,
                center.saturating_sub(1),
                tr("      Como posso ajudar?", "      How can I help?"),
                width,
                "\x1b[38;5;255;1m",
            );
            row(
                &mut output,
                center,
                tr(
                    "      Converse com o Lumard ou peça para ele trabalhar neste projeto.",
                    "      Talk to Lumard or ask it to work on this project.",
                ),
                width,
                "\x1b[38;5;248m",
            );
            row(
                &mut output,
                center + 1,
                tr(
                    "      /ajuda mostra os comandos disponíveis.",
                    "      /help shows the available commands.",
                ),
                width,
                "\x1b[38;5;245m",
            );
        } else {
            for (index, (text, color)) in lines.iter().take(end).skip(start).enumerate() {
                row(&mut output, body_start + index, text, width, color);
            }
            for line in body_start + end.saturating_sub(start)..body_end {
                row(&mut output, line, "", width, "");
            }
        }

        let input_top = height.saturating_sub(4);
        row(
            &mut output,
            input_top,
            &format!("  {}", "─".repeat(width.saturating_sub(4))),
            width,
            "\x1b[38;5;236m",
        );
        let prompt = "  › ";
        let available = width.saturating_sub(prompt.chars().count() + 3).max(1);
        let input_text = String::from_utf8_lossy(&self.input);
        let input_tail: String = input_text
            .chars()
            .rev()
            .take(available)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let input_line = if input_tail.is_empty() {
            format!("{prompt}{}", tr("Digite uma mensagem…", "Type a message…"))
        } else {
            format!("{prompt}{input_tail}")
        };
        row(
            &mut output,
            input_top + 1,
            &input_line,
            width,
            "\x1b[38;5;255m",
        );
        row(
            &mut output,
            input_top + 2,
            &format!("  {}", "─".repeat(width.saturating_sub(4))),
            width,
            "\x1b[38;5;236m",
        );
        row(
            &mut output,
            height.saturating_sub(1),
            &trf!("  ▸ modo {}  ·  Shift+Tab trocar  ·  Enter enviar  ·  PgUp/Dn rolar  ·  Ctrl+C sair  ·  sessão {}", "  ▸ mode {}  ·  Shift+Tab switch  ·  Enter send  ·  PgUp/Dn scroll  ·  Ctrl+C exit  ·  session {}",
                self.context.mode,
                fit(&self.context.session, 28)
            ),
            width,
            "\x1b[38;5;179m",
        );
        row(
            &mut output,
            height,
            &format!(
                "  {}",
                fit(&self.context.directory, width.saturating_sub(4))
            ),
            width,
            "\x1b[38;5;245m",
        );
        let cursor_col = (prompt.chars().count()
            + if input_tail.is_empty() {
                0
            } else {
                input_tail.chars().count()
            }
            + 1)
        .min(width.saturating_sub(1));
        output.push_str(&format!("\x1b[{};{}H", input_top + 1, cursor_col));
        let _ = std::io::stdout().write_all(output.as_bytes());
        let _ = std::io::stdout().flush();
    }
}

pub struct Suspension<'a>(&'a mut Tui);

impl Drop for Suspension<'_> {
    fn drop(&mut self) {
        self.0.resume();
    }
}

impl Drop for Tui {
    fn drop(&mut self) {
        self.leave_screen();
        self.raw.take();
    }
}

fn row(output: &mut String, number: usize, text: &str, width: usize, color: &str) {
    let text = truncate_visible(text, width.saturating_sub(1));
    output.push_str(&format!("\x1b[{number};1H{color}{text}\x1b[0m\x1b[K"));
}

fn truncate_visible(text: &str, width: usize) -> String {
    let mut result = String::new();
    let mut chars = text.chars().peekable();
    let mut visible = 0;
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            result.push(ch);
            result.push(chars.next().unwrap_or('['));
            for code in chars.by_ref() {
                result.push(code);
                if code == 'm' {
                    break;
                }
            }
            continue;
        }
        if visible >= width {
            break;
        }
        result.push(ch);
        visible += 1;
    }
    result
}

fn fit(value: &str, width: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= width {
        return value.to_string();
    }
    let tail: String = chars
        .into_iter()
        .rev()
        .take(width.saturating_sub(1))
        .collect();
    format!("…{}", tail.chars().rev().collect::<String>())
}

fn markdown_lines(text: &str, width: usize) -> Vec<(String, &'static str)> {
    let mut lines = Vec::new();
    let mut code = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if !code && trimmed.starts_with('/') {
            lines.extend(help_command_lines(trimmed, width));
            continue;
        }
        if trimmed.starts_with("```") {
            code = !code;
            lines.push((
                format!("    {}", if code { "┌─ code" } else { "└─" }),
                "\x1b[38;5;173m",
            ));
            continue;
        }
        let (body, prefix, color) = if code {
            (line, "    │ ", "\x1b[38;5;248m")
        } else if let Some(heading) = trimmed.strip_prefix("### ") {
            (heading, "  ▸ ", "\x1b[38;5;216;1m")
        } else if let Some(heading) = trimmed.strip_prefix("## ") {
            (heading, "  ◆ ", "\x1b[38;5;216;1m")
        } else if let Some(heading) = trimmed.strip_prefix("# ") {
            (heading, "  ◆ ", "\x1b[38;5;173;1m")
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            (item, "    ◦ ", "\x1b[38;5;255m")
        } else if let Some(quote) = trimmed.strip_prefix("> ") {
            (quote, "  ┊ ", "\x1b[38;5;245m")
        } else {
            (line, "  ", "\x1b[38;5;255m")
        };
        for wrapped in wrap(body, width.saturating_sub(prefix.chars().count()).max(1)) {
            let body = if code {
                wrapped
            } else {
                inline_markdown(&wrapped)
            };
            lines.push((format!("{prefix}{body}"), color));
        }
    }
    if lines.is_empty() {
        lines.push(("    …".to_string(), "\x1b[38;5;245m"));
    }
    lines
}

fn help_command_lines(line: &str, width: usize) -> Vec<(String, &'static str)> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let argument_end = words
        .iter()
        .skip(1)
        .take_while(|word| is_help_argument(word))
        .count()
        + 1;
    let available = width.max(1);
    let mut lines = Vec::new();
    let mut rendered = String::from("  ");
    let mut column = 2usize;

    for (index, word) in words.iter().enumerate() {
        let spacing = usize::from(index > 0);
        let word_width = word.chars().count();
        if column + spacing + word_width > available && column > 2 {
            lines.push((rendered, "\x1b[38;5;255m"));
            rendered = String::from("    ");
            column = 4;
        }
        if spacing > 0 {
            rendered.push(' ');
            column += 1;
        }
        let color = if index == 0 {
            "\x1b[38;5;173;1m"
        } else if index < argument_end {
            "\x1b[38;5;179m"
        } else {
            "\x1b[38;5;255m"
        };
        rendered.push_str(color);
        rendered.push_str(word);
        rendered.push_str("\x1b[0m\x1b[38;5;255m");
        column += word_width;
    }
    if !rendered.trim().is_empty() {
        lines.push((rendered, "\x1b[38;5;255m"));
    }
    lines
}

fn is_help_argument(word: &str) -> bool {
    if word.starts_with('[') {
        return true;
    }
    let value = word.trim_matches(|character: char| matches!(character, ',' | ':' | ';'));
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        })
}

fn inline_markdown(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let markers = [
        ("**", "\x1b[1m", "\x1b[22m", false),
        ("__", "\x1b[1m", "\x1b[22m", false),
        ("~~", "\x1b[9m", "\x1b[29m", false),
        ("`", "\x1b[48;5;236m", "\x1b[49m", true),
        ("*", "\x1b[3m", "\x1b[23m", false),
    ];
    let mut output = String::new();
    let mut index = 0;
    while index < chars.len() {
        let remaining: String = chars[index..].iter().collect();
        let Some((marker, open, close, literal)) = markers
            .iter()
            .find(|(marker, _, _, _)| remaining.starts_with(marker))
        else {
            output.push(chars[index]);
            index += 1;
            continue;
        };
        let marker_chars: Vec<char> = marker.chars().collect();
        let content_start = index + marker_chars.len();
        let Some(end) = find_marker(&chars, content_start, &marker_chars) else {
            output.push(chars[index]);
            index += 1;
            continue;
        };
        if end == content_start {
            output.push(chars[index]);
            index += 1;
            continue;
        }
        output.push_str(open);
        let content: String = chars[content_start..end].iter().collect();
        if *literal {
            output.push_str(&content);
        } else {
            output.push_str(&inline_markdown(&content));
        }
        output.push_str(close);
        index = end + marker_chars.len();
    }
    output
}

fn find_marker(chars: &[char], from: usize, marker: &[char]) -> Option<usize> {
    (from..=chars.len().saturating_sub(marker.len()))
        .find(|index| chars[*index..*index + marker.len()] == *marker)
}

fn user_lines(text: &str, width: usize) -> Vec<(String, &'static str)> {
    let mut lines = Vec::new();
    for line in text.lines() {
        let wrapped = wrap(line, width.saturating_sub(2).max(1));
        for (index, piece) in wrapped.iter().enumerate() {
            let prefix = if index == 0 { "> " } else { "  " };
            lines.push((format!("{prefix}{piece}"), "\x1b[38;5;216m"));
        }
    }
    if lines.is_empty() {
        lines.push((">".to_string(), "\x1b[38;5;216m"));
    }
    lines
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut current));
        }
        if word.chars().count() > width {
            let mut piece = String::new();
            for ch in word.chars() {
                if piece.chars().count() == width {
                    lines.push(std::mem::take(&mut piece));
                }
                piece.push(ch);
            }
            if !piece.is_empty() {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                current = piece;
            }
        } else {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn size() -> (u16, u16) {
    let output = Command::new("stty")
        .args(["size"])
        .stdin(Stdio::inherit())
        .stderr(Stdio::null())
        .output()
        .ok();
    output
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|value| {
            let mut parts = value.split_whitespace();
            let rows = parts.next()?.parse().ok()?;
            let columns = parts.next()?.parse().ok()?;
            Some((columns, rows))
        })
        .unwrap_or((120, 36))
}

struct RawMode(String);

impl RawMode {
    fn enter() -> Result<Self, String> {
        let saved = stty(&["-g"]).ok_or(tr(
            "não consegui ler o estado do terminal",
            "could not read the terminal state",
        ))?;
        stty(&["raw", "-echo"]).ok_or(tr(
            "não consegui ativar o modo interativo",
            "could not turn on interactive mode",
        ))?;
        Ok(RawMode(saved))
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        stty(&[&self.0]);
    }
}

fn stty(args: &[&str]) -> Option<String> {
    let output = Command::new("stty")
        .args(args)
        .stdin(Stdio::inherit())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use crate::mascot_grid;

    fn visible_width(line: &str) -> usize {
        let mut count = 0;
        let mut in_escape = false;
        for ch in line.chars() {
            if in_escape {
                if ch == 'm' {
                    in_escape = false;
                }
            } else if ch == '\x1b' {
                in_escape = true;
            } else {
                count += 1;
            }
        }
        count
    }

    #[test]
    fn mascot_fits_header_margin_and_resets_ansi() {
        for index in 0..mascot_grid::DISPLAY_HEIGHT.div_ceil(2) {
            let line = mascot_grid::terminal_row(index * 2);
            assert_eq!(visible_width(&line), mascot_grid::DISPLAY_WIDTH);
            assert!(line.contains("\x1b[0m"));
        }
    }
}
