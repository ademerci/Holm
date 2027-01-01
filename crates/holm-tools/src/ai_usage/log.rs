//! `formats-neighbours.md` 9.2 (AI-002): reading a log piece by piece from a known position. The job opens the file
//! (read only, full sharing) and hands it here; the lines that come back are raw and go to the parsers of 9.3 to 9.8.

use std::io::{self, Read, Seek, SeekFrom};

const MIB: u64 = 1024 * 1024;
/// From the start and longer than this: only the last 8 MiB.
pub const TAIL: u64 = 8 * MIB;
/// Codex also reads its first 64 KiB.
pub const CODEX_HEAD: u64 = 64 * 1024;
/// A longer line is skipped up to its LF.
pub const MAX_LINE: usize = 8_388_608;
const PIECE: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogTool {
    Claude,
    Codex,
    Gemini,
    Antigravity,
    Copilot,
    Pi,
}

/// `Position { length, written, offset }`: `offset` is the byte after the last LF read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Position {
    pub length: u64,
    pub written: i64,
    pub offset: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub position: Position,
    /// Everything counted from this file before is forgotten first.
    pub from_start: bool,
    /// Lines (without LF and one CR) that hold one of the tool's markers.
    pub lines: Vec<Vec<u8>>,
}

const DAY_MS: i64 = 86_400_000;

/// Not written for 7 days (Claude, Codex) or 24 hours (the others): skipped and its position forgotten.
pub fn too_old(tool: LogTool, written: i64, now: i64) -> bool {
    let limit = match tool {
        LogTool::Claude | LogTool::Codex => 7 * DAY_MS,
        _ => DAY_MS,
    };
    now - written > limit
}

fn markers(tool: LogTool) -> &'static [&'static [u8]] {
    match tool {
        LogTool::Claude => &[br#""type":"assistant""#, br#""type":"user""#],
        LogTool::Codex => &[
            br#""token_count""#,
            br#""session_meta""#,
            br#""function_call""#,
            br#""local_shell_call""#,
            br#""custom_tool_call""#,
            br#""task_complete""#,
            br#""turn_aborted""#,
            br#""task_started""#,
            br#""user_message""#,
        ],
        LogTool::Copilot => &[br#""session.usage_record""#, br#""user.message""#],
        LogTool::Antigravity => &[br#""PLANNER_RESPONSE""#, br#""USER_INPUT""#],
        LogTool::Gemini | LogTool::Pi => &[],
    }
}

fn wanted(tool: LogTool, line: &[u8]) -> bool {
    let m = markers(tool);
    m.is_empty() || m.iter().any(|k| line.windows(k.len()).any(|w| w == *k))
}

/// Reads `[from, to)` in pieces; returns the byte after the last LF seen. With `skip_first` the bytes up to and
/// including the first LF are dropped. With `last_counts` a last line without LF is kept (Antigravity).
fn lines_in<R: Read + Seek>(
    f: &mut R,
    tool: LogTool,
    from: u64,
    to: u64,
    skip_first: bool,
    last_counts: bool,
    out: &mut Vec<Vec<u8>>,
) -> io::Result<u64> {
    f.seek(SeekFrom::Start(from))?;
    let mut at = from;
    let mut end = from;
    let mut line: Vec<u8> = Vec::new();
    let mut too_long = false;
    let mut skipping = skip_first;
    let mut piece = vec![0u8; PIECE];
    while at < to {
        let want = ((to - at) as usize).min(PIECE);
        let n = f.read(&mut piece[..want])?;
        if n == 0 {
            break;
        }
        for &b in &piece[..n] {
            at += 1;
            if b == b'\n' {
                end = at;
                if !skipping && !too_long {
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    if wanted(tool, &line) {
                        out.push(std::mem::take(&mut line));
                    }
                }
                line.clear();
                skipping = false;
                too_long = false;
            } else if !skipping && !too_long {
                if line.len() == MAX_LINE {
                    too_long = true;
                    line = Vec::new();
                } else {
                    line.push(b);
                }
            }
        }
    }
    if last_counts && !skipping && !too_long && !line.is_empty() {
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        if wanted(tool, &line) {
            out.push(line);
        }
        end = at;
    }
    Ok(end)
}

/// 9.2 for one file of `length` bytes written at `written`; `None` when it is unchanged and not read.
pub fn read_log<R: Read + Seek>(
    f: &mut R,
    tool: LogTool,
    length: u64,
    written: i64,
    known: Option<Position>,
) -> io::Result<Option<Delta>> {
    if known.is_some_and(|k| k.length == length && k.written == written) {
        return Ok(None);
    }
    let antigravity = tool == LogTool::Antigravity;
    let from_start = antigravity || known.is_none_or(|k| length <= k.length);
    let mut lines = Vec::new();
    let offset = if !from_start {
        let k = known.expect("not from the start needs a position");
        lines_in(f, tool, k.offset, length, false, false, &mut lines)?
    } else if length > TAIL {
        if tool == LogTool::Codex {
            lines_in(f, tool, 0, CODEX_HEAD, false, false, &mut lines)?;
        }
        let start = length - TAIL;
        let end = lines_in(f, tool, start, length, true, antigravity, &mut lines)?;
        end.max(start)
    } else {
        lines_in(f, tool, 0, length, false, antigravity, &mut lines)?
    };
    Ok(Some(Delta {
        position: Position {
            length,
            written,
            offset,
        },
        from_start,
        lines,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const A: &str = r#"{"type":"assistant","n":1}"#;
    const U: &str = r#"{"type":"user"}"#;

    fn read(bytes: &[u8], tool: LogTool, written: i64, known: Option<Position>) -> Option<Delta> {
        read_log(
            &mut Cursor::new(bytes),
            tool,
            bytes.len() as u64,
            written,
            known,
        )
        .unwrap()
    }

    fn text(d: &Delta) -> Vec<String> {
        d.lines
            .iter()
            .map(|l| String::from_utf8_lossy(l).into_owned())
            .collect()
    }

    #[test]
    fn piece_by_piece_and_a_line_counts_once_its_lf_is_written() {
        let mut file = format!("{A}\r\nnoise\n{U}\n{{\"type\":\"assis").into_bytes();
        let d = read(&file, LogTool::Claude, 1, None).unwrap();
        assert!(d.from_start);
        assert_eq!(text(&d), [A, U]);
        assert_eq!(d.position.offset as usize, file.len() - 14);
        // Unchanged: not read.
        assert_eq!(read(&file, LogTool::Claude, 1, Some(d.position)), None);
        // Appended: read from the offset, the unfinished line again.
        file.extend_from_slice(b"tant\"}\n");
        let e = read(&file, LogTool::Claude, 2, Some(d.position)).unwrap();
        assert!(!e.from_start);
        assert_eq!(text(&e), [r#"{"type":"assistant"}"#]);
        assert_eq!(e.position.offset as usize, file.len());
        // Not longer than before: from the start.
        let short = format!("{U}\n").into_bytes();
        let f = read(&short, LogTool::Claude, 3, Some(e.position)).unwrap();
        assert!(f.from_start);
        assert_eq!(text(&f), [U]);
    }

    #[test]
    fn tail_of_8_mib_drops_its_first_line_and_codex_reads_its_head() {
        let line = format!("{{\"token_count\":1,\"pad\":\"{}\"}}\n", "x".repeat(1000));
        let mut file = Vec::new();
        file.extend_from_slice(b"{\"session_meta\":\"head\"}\n");
        while (file.len() as u64) < TAIL + 100_000 {
            file.extend_from_slice(line.as_bytes());
        }
        // The cut falls exactly on the start of a line: that line is still dropped.
        let cut = file.len() as u64 - TAIL;
        let d = read(&file, LogTool::Codex, 1, None).unwrap();
        let tail_lines = file[cut as usize..].iter().filter(|&&b| b == b'\n').count() - 1;
        let head_lines = file[..CODEX_HEAD as usize]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        assert_eq!(d.lines.len(), head_lines + tail_lines);
        assert_eq!(d.lines[0], b"{\"session_meta\":\"head\"}");
        assert_eq!(d.position.offset, file.len() as u64);
        // Claude reads no head.
        let c = read(&file, LogTool::Claude, 1, None).unwrap();
        assert!(c.lines.is_empty(), "no Claude marker");
        let mut on_start = vec![b'a'; (TAIL as usize) + 10];
        on_start[9] = b'\n';
        on_start.extend_from_slice(format!("{A}\n").as_bytes());
        let d = read(&on_start, LogTool::Claude, 1, None).unwrap();
        assert!(
            d.lines.is_empty(),
            "the cut line is dropped even when it starts at the cut"
        );
    }

    #[test]
    fn a_line_over_8_mib_is_skipped_up_to_its_lf() {
        let mut file = format!("{A}\n").into_bytes();
        let start = file.len() as u64;
        let before = Position {
            length: start,
            written: 1,
            offset: start,
        };
        file.extend(std::iter::repeat_n(b'y', MAX_LINE + 1));
        file.extend_from_slice(format!("\n{U}\n").as_bytes());
        let d = read(&file, LogTool::Claude, 2, Some(before)).unwrap();
        assert_eq!(text(&d), [U]);
    }

    #[test]
    fn antigravity_last_line_counts_and_gemini_reads_every_line() {
        let file = b"{\"USER_INPUT\":1}\n{\"PLANNER_RESPONSE\":2}";
        let d = read(file, LogTool::Antigravity, 1, None).unwrap();
        assert_eq!(d.lines.len(), 2);
        // Every change of an Antigravity file is read from the start.
        let mut longer = file.to_vec();
        longer.extend_from_slice(b"\n");
        assert!(
            read(&longer, LogTool::Antigravity, 2, Some(d.position))
                .unwrap()
                .from_start
        );
        let g = read(b"a\nb\n", LogTool::Gemini, 1, None).unwrap();
        assert_eq!(g.lines, [b"a".to_vec(), b"b".to_vec()]);
    }

    #[test]
    fn age_limits() {
        assert!(!too_old(LogTool::Codex, 0, 7 * DAY_MS));
        assert!(too_old(LogTool::Codex, 0, 7 * DAY_MS + 1));
        assert!(too_old(LogTool::Pi, 0, DAY_MS + 1));
        assert!(!too_old(LogTool::Copilot, 0, DAY_MS));
    }
}
