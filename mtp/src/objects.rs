//! The files and the folders, by the numbers that the computer knows them by. Those of
//! what is removed are not used again.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

/// The folder that is shown, which has no number of its own.
pub const ROOT: u32 = 0;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Place {
    parent: u32,
    name: String,
}

#[derive(Debug)]
pub struct Objects {
    root: PathBuf,
    /// Names at the top that the computer does not see.
    hidden: Vec<String>,
    places: HashMap<u32, Place>,
    numbers: HashMap<Place, u32>,
    last: u32,
}

fn listed(folder: &Path) -> io::Result<Vec<OsString>> {
    let entries = fs::read_dir(folder)?;
    entries.map(|entry| Ok(entry?.file_name())).collect()
}

impl Objects {
    pub fn new(root: PathBuf, hidden: Vec<String>) -> Self {
        Self {
            root,
            hidden,
            places: HashMap::new(),
            numbers: HashMap::new(),
            last: ROOT,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether the computer sees this name in this folder, and may give it. The drive of
    /// a device refuses more than its Linux does.
    pub fn accepts(&self, parent: u32, name: &str) -> bool {
        let is_hidden = |hidden: &String| hidden.eq_ignore_ascii_case(name);
        !name.is_empty()
            && name.len() <= 255
            && !name.starts_with('.')
            && !name.ends_with(['.', ' '])
            && !name.contains(|it: char| it.is_control() || "\\/:*?\"<>|".contains(it))
            && !(parent == ROOT && self.hidden.iter().any(is_hidden))
    }

    /// Whether this name finds something that has another one, as the short names of a drive
    /// do: it may be hidden.
    pub fn is_alias(&self, parent: u32, name: &str) -> io::Result<bool> {
        let Some(folder) = self.path(parent) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let is_it = |it: &OsString| it.to_string_lossy().to_lowercase() == name.to_lowercase();
        Ok(fs::exists(folder.join(name))? && !listed(&folder)?.iter().any(is_it))
    }

    /// The number of what has this name in this folder, whether it is there yet or not.
    pub fn number(&mut self, parent: u32, name: &str) -> u32 {
        let place = Place {
            parent,
            name: name.to_owned(),
        };
        *self.numbers.entry(place).or_insert_with_key(|place| {
            self.last += 1;
            self.places.insert(self.last, place.clone());
            self.last
        })
    }

    pub fn path(&self, number: u32) -> Option<PathBuf> {
        if number == ROOT {
            return Some(self.root.clone());
        }
        let place = self.places.get(&number)?;
        Some(self.path(place.parent)?.join(&place.name))
    }

    pub fn parent(&self, number: u32) -> Option<u32> {
        self.places.get(&number).map(|place| place.parent)
    }

    pub fn name(&self, number: u32) -> Option<&str> {
        self.places.get(&number).map(|place| &*place.name)
    }

    /// `None` when it is gone. A link is not followed.
    pub fn about(&self, number: u32) -> Option<Metadata> {
        let about = fs::symlink_metadata(self.path(number)?).ok()?;
        (about.is_dir() || about.is_file()).then_some(about)
    }

    pub fn is_folder(&self, number: u32) -> bool {
        self.about(number).is_some_and(|about| about.is_dir())
    }

    /// What a folder has, in no order.
    pub fn children(&mut self, parent: u32) -> io::Result<Vec<u32>> {
        let Some(folder) = self.path(parent) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let mut children = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if let Some(name) = entry.file_name().to_str()
                && (kind.is_dir() || kind.is_file())
                && self.accepts(parent, name)
            {
                children.push(self.number(parent, name));
            }
        }
        Ok(children)
    }

    /// All that is in a folder and in those that it has. One that cannot be read is
    /// left out, and not the others.
    pub fn all(&mut self, parent: u32) -> io::Result<Vec<u32>> {
        let mut all = self.children(parent)?;
        let mut at = 0;
        while let Some(&number) = all.get(at) {
            if self.is_folder(number)
                && let Ok(children) = self.children(number)
            {
                all.extend(children);
            }
            at += 1;
        }
        Ok(all)
    }

    /// It has another name, or is in another folder. Its number stays, and those of what
    /// it has. False when there is already something there.
    pub fn go(&mut self, number: u32, parent: u32, name: &str) -> io::Result<bool> {
        let (Some(from), Some(folder)) = (self.path(number), self.path(parent)) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let to = folder.join(name);
        // A drive that ignores the case finds the file itself under its new name.
        let is_itself = self.places.get(&number).is_some_and(|place| {
            place.parent == parent && place.name.to_lowercase() == name.to_lowercase()
        });
        if fs::exists(&to)? && !(is_itself && !listed(&folder)?.iter().any(|it| it == name)) {
            return Ok(false);
        }
        fs::rename(&from, &to)?;
        let place = Place {
            parent,
            name: name.to_owned(),
        };
        if let Some(former) = self.places.insert(number, place.clone()) {
            self.numbers.remove(&former);
        }
        if let Some(gone) = self
            .numbers
            .insert(place, number)
            .filter(|it| *it != number)
        {
            self.places.remove(&gone);
        }
        Ok(true)
    }

    /// Of a folder, all that it has goes too.
    pub fn remove(&mut self, number: u32) -> io::Result<()> {
        let Some(path) = self.path(number).filter(|_| number != ROOT) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        if self.is_folder(number) {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
        self.forget(number);
        Ok(())
    }

    fn forget(&mut self, number: u32) {
        if let Some(place) = self.places.remove(&number) {
            self.numbers.remove(&place);
        }
        let within = |(child, place): (&u32, &Place)| (place.parent == number).then_some(*child);
        let children: Vec<u32> = self.places.iter().filter_map(within).collect();
        children.into_iter().for_each(|child| self.forget(child));
    }
}
