//! The service through which the programs of a Kindle talk to each other, by the
//! commands that come with its system.

use std::io::{self, BufRead, BufReader, Write as _};
use std::process::{Child, Command, Stdio};
use std::thread;

use tracing::warn;

#[derive(Debug, Clone, Copy)]
pub struct Property {
    of: &'static str,
    name: &'static str,
}

impl Property {
    pub const fn new(of: &'static str, name: &'static str) -> Self {
        Self { of, name }
    }

    /// `None` when the system does not tell.
    pub fn text(self) -> Option<String> {
        let told = Command::new("lipc-get-prop")
            .args([self.of, self.name])
            .stderr(Stdio::null())
            .output();
        match told {
            Ok(told) if told.status.success() => {
                let text = String::from_utf8(told.stdout).ok()?;
                Some(text.trim().to_owned())
            }
            Ok(_) => None,
            Err(error) => {
                warn!(%error, name = self.name, "the system cannot be asked");
                None
            }
        }
    }

    /// The tables that some properties are made of.
    pub fn tables(self) -> Vec<Table> {
        let told = Command::new("lipc-hash-prop")
            .args(["-n", self.of, self.name])
            .stderr(Stdio::null())
            .output();
        match told {
            Ok(told) if told.status.success() => {
                read_tables(&String::from_utf8_lossy(&told.stdout))
            }
            Ok(_) => Vec::new(),
            Err(error) => {
                warn!(%error, name = self.name, "the system cannot be asked");
                Vec::new()
            }
        }
    }

    /// Nothing of the table is told by the log: it may hold a password.
    pub fn send(self, table: &Table) {
        if let Err(error) = self.try_to_send(table) {
            warn!(%error, name = self.name, "the system refused a table");
        }
    }

    fn try_to_send(self, table: &Table) -> io::Result<()> {
        let mut asked = Command::new("lipc-hash-prop")
            .args([self.of, self.name])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // Dropped, it ends what is sent.
        let sent = asked
            .stdin
            .take()
            .map(|mut it| it.write_all(write(table).as_bytes()));
        let status = asked.wait()?;
        sent.transpose()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(status.to_string()))
        }
    }

    pub fn number(self) -> Option<i32> {
        self.text()?.parse().ok()
    }

    pub fn set(self, value: i32) {
        let value = value.to_string();
        run("lipc-set-prop", &["-i", self.of, self.name, &value]);
    }

    /// The text is not told by the log: it may be the name of a network.
    pub fn set_text(self, value: &str) {
        let done = Command::new("lipc-set-prop")
            .args(["-s", self.of, self.name, value])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match done {
            Ok(status) if status.success() => {}
            Ok(status) => warn!(%status, name = self.name, "the system refused a change"),
            Err(error) => warn!(%error, name = self.name, "the system cannot be told"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Number(i32),
}

/// What some properties are made of.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Table(Vec<(String, Value)>);

impl Table {
    pub fn with(mut self, name: &str, value: Value) -> Self {
        self.0.push((name.to_owned(), value));
        self
    }

    fn value(&self, name: &str) -> Option<&Value> {
        let (_, value) = self.0.iter().find(|(it, _)| it == name)?;
        Some(value)
    }

    /// None where it is empty.
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.value(name)? {
            Value::Text(text) => Some(text).filter(|it| !it.is_empty()).map(String::as_str),
            Value::Number(_) => None,
        }
    }

    pub fn number(&self, name: &str) -> Option<i32> {
        match self.value(name)? {
            Value::Number(number) => Some(*number),
            Value::Text(_) => None,
        }
    }

    pub fn is(&self, name: &str) -> bool {
        self.text(name) == Some("yes")
    }
}

/// Each is a line that numbers it, then its lines `name = "text"` and `name = (number)`.
fn read_tables(told: &str) -> Vec<Table> {
    let mut tables = Vec::new();
    for line in told.lines() {
        if line.starts_with("Hash Index:") {
            tables.push(Table::default());
        } else if let Some(table) = tables.last_mut()
            && let Some((name, value)) = line.split_once(" = ")
            && let Some(value) = read_value(value.trim_end())
        {
            table.0.push((name.trim().to_owned(), value));
        }
    }
    tables
}

fn read_value(value: &str) -> Option<Value> {
    if let Some(number) = value.strip_prefix('(') {
        let number = number.strip_suffix(')')?;
        return number.parse().ok().map(Value::Number);
    }
    let text = value.strip_prefix('"')?.strip_suffix('"')?;
    Some(Value::Text(text.to_owned()))
}

/// As the system reads a table, where a text has its quotes behind a backslash.
fn write(table: &Table) -> String {
    let fields = table.0.iter().map(|(name, value)| match value {
        Value::Text(text) => {
            let text = text.replace('\\', "\\\\").replace('"', "\\\"");
            format!("{name} = \"{text}\"")
        }
        Value::Number(number) => format!("{name} = ({number})"),
    });
    format!("{{ {} }}\n", fields.collect::<Vec<_>>().join(", "))
}

/// Has the system do this, and waits until it is done.
pub fn run(command: &str, arguments: &[&str]) {
    let done = Command::new(command)
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match done {
        Ok(status) if status.success() => {}
        Ok(status) => warn!(%status, command, ?arguments, "the system refused a change"),
        Err(error) => warn!(%error, command, "the system cannot be told"),
    }
}

/// Tells what happens until it is dropped.
pub struct Watch(Child);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Err(error) = self.0.kill().and_then(|()| self.0.wait()) {
            warn!(%error, "a watch on the system did not end");
        }
    }
}

/// Has the names of these events of a service told, on a thread of its own, and
/// nothing once no other can come.
pub fn watch(
    service: &'static str,
    events: &'static str,
    tell: impl Fn(Option<&str>) + Send + 'static,
) -> io::Result<Watch> {
    // Without an end of its own: it gives each event as it comes.
    let mut watch = Command::new("lipc-wait-event")
        .args(["-m", "-s", "0", service, events])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let told = watch.stdout.take();
    let watch = Watch(watch);
    let told = told.ok_or(io::ErrorKind::BrokenPipe)?;
    thread::Builder::new()
        .name("system".to_owned())
        .spawn(move || {
            for line in BufReader::new(told).lines().map_while(Result::ok) {
                // Its name, then what it is about.
                let name = line.split_whitespace().next().unwrap_or_default();
                tell(Some(name));
            }
            tell(None);
        })?;
    Ok(watch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_read() {
        let told = "Hash Index: 0\n\tessid = \"My \"home\" = 5\"\n\tbssid = \"\"\n\tsignal = (4)\n\n\
                    Hash Index: 1\n\tessid = \"Next door\"\n\tsecured = \"yes\"\n";
        let tables = read_tables(told);
        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0].text("essid"), Some("My \"home\" = 5"));
        assert_eq!(tables[0].text("bssid"), None);
        assert_eq!(tables[0].text("signal"), None);
        assert_eq!(tables[0].number("signal"), Some(4));
        assert!(tables[1].is("secured"));
        assert!(!tables[0].is("secured"));
    }

    #[test]
    fn a_table_is_written_with_its_quotes_behind_a_backslash() {
        let table = Table::default()
            .with("essid", Value::Text(r#"My "home" \ 5"#.to_owned()))
            .with("store_nw_user_pref", Value::Number(0));
        let written = r#"{ essid = "My \"home\" \\ 5", store_nw_user_pref = (0) }"#;
        assert_eq!(write(&table).trim_end(), written);
    }
}
