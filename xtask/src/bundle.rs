//! What is copied to the drive of a Kindle: the programs, what opens them, and the
//! licences.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Context, bail};
use serde::Deserialize;

/// The system, as Rust names it.
const SYSTEM: &str = "armv7-unknown-linux-musleabihf";

const PROGRAM: &str = "bathynomos-paper-kindle";

/// `fbink` is its source, which the program was built with.
pub fn make(root: &Path, fbink: &Path, directory: &Path) -> anyhow::Result<()> {
    if directory.try_exists()? {
        bail!("{} exists already", directory.display());
    }
    let packaging = root.join("kindle/package");
    let extension = directory.join("extensions/bathynomos-paper");
    copy_directory(&packaging.join("extension"), &extension)?;
    let built = root.join("target").join(SYSTEM).join("release");
    for program in [PROGRAM, "bathynomos-reader-pdf"] {
        copy(&built.join(program), &extension.join(program))?;
    }
    copy(
        &packaging.join("bathynomos-paper.sh"),
        &directory.join("documents/bathynomos-paper.sh"),
    )?;
    fs::create_dir_all(directory.join("books"))?;

    let licences = extension.join("licenses");
    let own = licences.join("bathynomos-paper");
    copy(&root.join("LICENSE"), &own.join("LICENSE"))?;
    notices(&root.join("paper/assets"), &own)?;
    // The typeface of the interface comes with the applications, beside this crate.
    let packages = packages(root, PROGRAM, SYSTEM)?;
    let core = packages
        .iter()
        .find(|it| it.name == "bathynomos-reader-core");
    let core = core.context("the program no longer uses bathynomos-reader-core")?;
    let assets = core.directory().join("../../kit-ui/assets/manrope");
    notices(&assets, &own.join("manrope"))?;
    notices(fbink, &licences.join("fbink"))?;
    // Of what is in the programs without being a crate.
    notices(&packaging.join("notices"), &licences)?;
    let revision = output(
        Command::new("git")
            .arg("-C")
            .arg(fbink)
            .args(["rev-parse", "HEAD"]),
    )?;
    let revision = revision.trim();
    let mut sources = crate_licences(root, PROGRAM, SYSTEM, &licences.join("crates"))?;
    sources.insert(format!(
        "fbink https://github.com/NiLuJe/FBInk/tree/{revision}"
    ));
    append(&licences.join("sources.txt"), &sources)
}

/// Copies the notices of the crates that a program is made of. Tells where
/// their sources are.
fn crate_licences(
    root: &Path,
    program: &str,
    system: &str,
    into: &Path,
) -> anyhow::Result<BTreeSet<String>> {
    let mut sources = BTreeSet::new();
    for package in packages(root, program, system)? {
        let Package { name, version, .. } = &package;
        notices(package.directory(), &into.join(format!("{name}-{version}")))?;
        let source = package.source.as_deref().unwrap_or_default();
        let address = match source.strip_prefix("git+") {
            Some(repository) => repository.to_owned(),
            None => format!("https://crates.io/crates/{name}/{version}"),
        };
        sources.insert(format!("{name} {address}"));
    }
    Ok(sources)
}

fn append(file: &Path, lines: &BTreeSet<String>) -> anyhow::Result<()> {
    let mut file = File::options().append(true).create(true).open(file)?;
    for line in lines {
        writeln!(file, "{line}")?;
    }
    Ok(())
}

fn notices(from: &Path, into: &Path) -> anyhow::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let lowercase = name.to_string_lossy().to_ascii_lowercase();
        let is_notice = [
            "licen",
            "copying",
            "copyright",
            "notice",
            "unlicense",
            "ofl",
        ]
        .iter()
        .any(|start| lowercase.starts_with(start));
        if entry.file_type()?.is_dir() {
            notices(&entry.path(), &into.join(name))?;
        } else if is_notice {
            copy(&entry.path(), &into.join(name))?;
        }
    }
    Ok(())
}

/// What `cargo metadata` tells.
#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
}

#[derive(Clone, Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    /// `None` for a crate of this repository.
    source: Option<String>,
    manifest_path: PathBuf,
}

impl Package {
    fn directory(&self) -> &Path {
        self.manifest_path.parent().unwrap_or(&self.manifest_path)
    }
}

#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    pkg: String,
    dep_kinds: Vec<DependencyKind>,
}

#[derive(Deserialize)]
struct DependencyKind {
    kind: Option<String>,
}

fn metadata(root: &Path, system: &str) -> anyhow::Result<Metadata> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut metadata = Command::new(cargo);
    metadata
        .current_dir(root)
        .args(["metadata", "--locked", "--format-version", "1"])
        .args(["--filter-platform", system]);
    Ok(serde_json::from_str(&output(&mut metadata)?)?)
}

/// The crates that a program is made of.
fn packages(root: &Path, program: &str, system: &str) -> anyhow::Result<Vec<Package>> {
    let metadata = metadata(root, system)?;
    let nodes: HashMap<&str, &Node> = metadata
        .resolve
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut packages = metadata.packages.iter();
    let program = packages.find(|it| it.name == program);
    let mut next = vec![program.context("the program has no package")?.id.as_str()];
    let mut used = HashSet::new();
    while let Some(id) = next.pop() {
        if used.insert(id) {
            let node = nodes.get(id).context("a crate is not resolved")?;
            // Those of a build or of the tests have a kind.
            let deps = node
                .deps
                .iter()
                .filter(|it| it.dep_kinds.iter().any(|it| it.kind.is_none()));
            next.extend(deps.map(|it| it.pkg.as_str()));
        }
    }
    let packages = metadata.packages.iter();
    Ok(packages
        .filter(|it| used.contains(it.id.as_str()) && it.source.is_some())
        .cloned()
        .collect())
}

fn output(command: &mut Command) -> anyhow::Result<String> {
    let output = command
        .output()
        .with_context(|| format!("cannot run {command:?}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("{command:?} failed: {error}");
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn copy(from: &Path, to: &Path) -> anyhow::Result<()> {
    if let Some(directory) = to.parent() {
        fs::create_dir_all(directory)?;
    }
    fs::copy(from, to).with_context(|| format!("cannot copy {}", from.display()))?;
    Ok(())
}

fn copy_directory(from: &Path, to: &Path) -> anyhow::Result<()> {
    let entries = fs::read_dir(from).with_context(|| format!("cannot read {}", from.display()))?;
    for entry in entries {
        let entry = entry?;
        let place = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &place)?;
        } else {
            copy(&entry.path(), &place)?;
        }
    }
    Ok(())
}
