//! Processes (C.29): the command line handed to `CreateProcessW` and the output kept.

/// Quotes one argument by the rules `CommandLineToArgvW` reads back: backslashes double only before a quote.
fn quote(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
}

/// The program, always quoted (no shell reads it), then each argument.
pub fn command_line(program: &str, args: &[String]) -> String {
    let mut s = format!("\"{program}\"");
    for a in args {
        s.push(' ');
        quote(a, &mut s);
    }
    s
}

/// Keeps the first `limit` bytes; the rest is read and thrown away.
pub fn keep(out: &mut Vec<u8>, limit: usize, chunk: &[u8]) {
    let room = limit.saturating_sub(out.len());
    out.extend_from_slice(&chunk[..room.min(chunk.len())]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            command_line("C:\\p.exe", &a(&["x", ""])),
            "\"C:\\p.exe\" x \"\""
        );
        assert_eq!(command_line("p", &a(&["a b"])), "\"p\" \"a b\"");
        assert_eq!(
            command_line("p", &a(&["say \"hi\""])),
            "\"p\" \"say \\\"hi\\\"\""
        );
        assert_eq!(
            command_line("p", &a(&["d:\\x y\\"])),
            "\"p\" \"d:\\x y\\\\\""
        );
        assert_eq!(
            command_line("p", &a(&["a\\\\\"b c"])),
            "\"p\" \"a\\\\\\\\\\\"b c\""
        );
        assert_eq!(command_line("p", &a(&["a\\b"])), "\"p\" a\\b");
    }

    #[test]
    fn output_limit() {
        let mut o = Vec::new();
        keep(&mut o, 5, b"abc");
        keep(&mut o, 5, b"defg");
        keep(&mut o, 5, b"h");
        assert_eq!(o, b"abcde");
    }
}
