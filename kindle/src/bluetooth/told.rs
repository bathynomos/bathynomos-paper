//! What the log of the system tells about Bluetooth, for that of Paper to explain a
//! failure without telling whose devices are around.

use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};

const LOG: &str = "/var/log/messages";
const LOG_END: u64 = 64 * 1024;
const LOG_LINES: usize = 60;
/// Those that take part in it, and what one of them tells of each order.
const PROGRAMS: [&str; 4] = ["acsbtfd", "btmanagerd", "audiomgrd", "mplay"];
const NOISE: &str = "Dispatching";

/// How much the log holds now.
pub fn length() -> u64 {
    fs::metadata(LOG).map_or(0, |it| it.len())
}

/// The lines since then, without these names.
pub fn since(start: u64, names: &[String]) -> io::Result<Vec<String>> {
    let mut file = File::open(LOG)?;
    let length = file.metadata()?.len();
    // The system starts it again from time to time.
    let start = if start > length { 0 } else { start };
    file.seek(SeekFrom::Start(start.max(length.saturating_sub(LOG_END))))?;
    let mut end = Vec::new();
    file.take(LOG_END).read_to_end(&mut end)?;
    Ok(lines(&String::from_utf8_lossy(&end), names))
}

fn lines(log: &str, names: &[String]) -> Vec<String> {
    let is_private = |line: &str| {
        line.to_lowercase().contains("name") || names.iter().any(|it| line.contains(it.as_str()))
    };
    // Its time, then the program that wrote it.
    let is_about = |line: &&str| {
        let program = line.split_whitespace().nth(1).unwrap_or_default();
        PROGRAMS.iter().any(|it| program.starts_with(it)) && !line.contains(NOISE)
    };
    let lines = log.lines().rev().filter(is_about);
    let lines = lines.filter(|line| !is_private(line)).take(LOG_LINES);
    let mut lines: Vec<_> = lines.map(without_addresses).collect();
    lines.reverse();
    lines
}

/// An address is six pairs of digits, together or with a sign between them.
pub fn without_addresses(line: &str) -> String {
    let is_sign = |it: char| matches!(it, ':' | '-' | '_');
    let is_part = |it: char| it.is_ascii_hexdigit() || is_sign(it);
    let mut told = String::new();
    let mut rest = line;
    while let Some(start) = rest.find(is_part) {
        let (before, from) = rest.split_at(start);
        let end = from.find(|it| !is_part(it)).unwrap_or(from.len());
        let (run, after) = from.split_at(end);
        let signs = run.matches(is_sign).count();
        let digits = run.split(is_sign).map(str::len).max().unwrap_or(0);
        told.push_str(before);
        told.push_str(if signs >= 5 || digits >= 12 {
            "(address)"
        } else {
            run
        });
        rest = after;
    }
    told.push_str(rest);
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_does_not_tell_whose_they_are() {
        let log = "261230:213118 acsbtfd[52]: I btfdUtils:pair:11:22:33:44:AA:55: state=2\n\
                   261230:213118 acsbtfd[52]: I btfd:dev_11_22_33_44_AA_55 or 11223344AA55\n\
                   261230:213118 acsbtfd[52]: I btfd:deviceDiscoveredCb: name: Radio\n\
                   261230:213118 acsbtfd[52]: I btfd:Attic is there\n\
                   261230:213119 powerd[9]: nothing\n";
        let expected = [
            "261230:213118 acsbtfd[52]: I btfdUtils:pair(address) state=2",
            "261230:213118 acsbtfd[52]: I btfd:dev(address) or (address)",
        ];
        assert_eq!(lines(log, &["Attic".to_owned()]), expected);
    }
}
