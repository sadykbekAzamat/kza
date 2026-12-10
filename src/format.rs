//! `kzrunb fmt`: puts a program in the standard layout without changing what it means.
//!
//! The layout is about whitespace only: a line is indented four spaces deeper than the line
//! that opened the `{`, `[` or `(` it is inside (brackets opened together count once), a line
//! that starts by closing brackets stands where the line that opened them does, a line that
//! goes on with a chain of calls (`.қос(...)`) one step deeper, trailing spaces go, at most one blank line separates statements, and the
//! file ends with one newline. Comments stay; text inside strings and block comments that
//! span lines is left exactly as it is.

/// What the scanner is inside of at a point of the text.
#[derive(Clone, Copy, PartialEq)]
enum State {
    Code,
    String,
    /// A block comment, nested this deep.
    Comment(usize),
}

/// The text in the standard layout.
pub fn format(source: &str) -> String {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut out = String::new();
    let mut state = State::Code;
    // For each open bracket, the indentation of the lines inside it and of the line that
    // opened it.
    let mut levels: Vec<(usize, usize)> = Vec::new();
    let mut blank_lines = 0;
    for raw in source.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let start = state;
        let (end, brackets, leading_closers) = scan(raw, &mut state);
        let open = levels.len().saturating_sub(leading_closers);
        let mut level = if leading_closers > 0 && open < levels.len() {
            levels[open].1
        } else if open == 0 {
            0
        } else {
            levels[open - 1].0
        };
        if start == State::Code && leading_closers == 0 && raw.trim_start().starts_with('.') {
            level += 1;
        }
        let line = match start {
            // The rest of a string: every character counts.
            State::String => raw.to_string(),
            State::Comment(_) => raw.trim_end().to_string(),
            State::Code => {
                let text = raw.trim_start();
                let text = if end == State::String {
                    text
                } else {
                    text.trim_end()
                };
                if text.is_empty() {
                    String::new()
                } else {
                    format!("{}{text}", "    ".repeat(level))
                }
            }
        };
        for opens in brackets {
            if opens {
                levels.push((level + 1, level));
            } else {
                levels.pop();
            }
        }
        if line.is_empty() && start == State::Code {
            blank_lines += 1;
            continue;
        }
        if !out.is_empty() && blank_lines > 0 {
            out.push('\n');
        }
        blank_lines = 0;
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Whether `text` stops inside a string, a block comment or an open bracket: more lines
/// must follow (the REPL keeps reading).
pub fn is_unfinished(text: &str) -> bool {
    let mut state = State::Code;
    let mut depth: isize = 0;
    for line in text.split('\n') {
        let (_, brackets, _) = scan(line, &mut state);
        for opens in brackets {
            depth += if opens { 1 } else { -1 };
        }
    }
    state != State::Code || depth > 0
}

/// Scans one line from `state`: the state at its end, its brackets in order (`true` for an
/// opening one), and how many closing brackets it starts with.
fn scan(line: &str, state: &mut State) -> (State, Vec<bool>, usize) {
    let chars: Vec<char> = line.chars().collect();
    let mut brackets = Vec::new();
    let mut leading = 0;
    let mut at_start = *state == State::Code;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match *state {
            State::String => match c {
                '\\' => i += 1,
                '"' => *state = State::Code,
                _ => {}
            },
            State::Comment(n) => {
                if c == '/' && next == Some('*') {
                    *state = State::Comment(n + 1);
                    i += 1;
                } else if c == '*' && next == Some('/') {
                    *state = if n == 1 {
                        State::Code
                    } else {
                        State::Comment(n - 1)
                    };
                    i += 1;
                }
            }
            State::Code => {
                if at_start && !c.is_whitespace() && !matches!(c, '}' | ']' | ')') {
                    at_start = false;
                }
                match c {
                    '/' if next == Some('/') => break,
                    '/' if next == Some('*') => {
                        *state = State::Comment(1);
                        i += 1;
                    }
                    '"' => *state = State::String,
                    '{' | '[' | '(' => brackets.push(true),
                    '}' | ']' | ')' => {
                        brackets.push(false);
                        if at_start {
                            leading += 1;
                        }
                    }
                    _ => {}
                }
            }
        }
        i += 1;
    }
    (*state, brackets, leading)
}

#[cfg(test)]
mod tests {
    use super::format;

    #[test]
    fn indents_by_brackets_and_cleans_whitespace() {
        let messy = "\n\n// бастау\nфункция f(x: бүтін) {   \n  егер x > 0 {\njаз(x);\n        } әйтпесе {\n жаз([\n1,\n2]);\n}\n\n\n\n}\n\n";
        let want = "// бастау\nфункция f(x: бүтін) {\n    егер x > 0 {\n        jаз(x);\n    } әйтпесе {\n        жаз([\n            1,\n            2]);\n    }\n\n}\n";
        assert_eq!(format(messy), want);
        assert_eq!(format(want), want);
    }

    /// The word for a class is kept as written: `сынып` (before 0.10.1) stays `сынып`.
    #[test]
    fn the_words_are_kept() {
        let messy = "сынып А {\nх: бүтін;\n}\nкласс Б: А {\n}\n";
        let want = "сынып А {\n    х: бүтін;\n}\nкласс Б: А {\n}\n";
        assert_eq!(format(messy), want);
    }

    #[test]
    fn chains_of_calls_go_one_step_deeper() {
        let messy = "тұрақты м = жаңа Мәзір()\n.қос(\"А\", функция() {\nжаз(1);\n})\n  .бөлгіш();\nжаз(м);\n";
        let want = "тұрақты м = жаңа Мәзір()\n    .қос(\"А\", функция() {\n        жаз(1);\n    })\n    .бөлгіш();\nжаз(м);\n";
        assert_eq!(format(messy), want);
        assert_eq!(format(want), want);
    }

    #[test]
    fn strings_and_comments_keep_their_text() {
        let source = "жаз(\"бір  \n   екі { \");\n/* түсін-\n   діру { */\nжаз(1); // {\n";
        assert_eq!(format(source), source);
    }
}
