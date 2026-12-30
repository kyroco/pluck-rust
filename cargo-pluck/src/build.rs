//! How cargo was told to build the tests: which crates together, and the features, the profile and
//! the target. Some tests are only there in some builds.
//!
//! A build is written as the options that give it again. Nothing is written for a plain build of the
//! whole project.

use crate::cargo::Project;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    path::{Path, PathBuf},
};

/// What cargo says about one package of the project.
pub struct Package {
    pub name: String,
    /// What cargo calls it when the name alone could be that of another one.
    pub id: String,
    /// The folders of the project's packages that it depends on.
    pub needs: BTreeSet<PathBuf>,
    /// Each feature with those that it turns on.
    pub features: BTreeMap<String, Vec<String>>,
}

#[derive(Default)]
struct Options {
    all_features: bool,
    no_default: bool,
    features: BTreeSet<String>,
    workspace: bool,
    exclude: BTreeSet<String>,
    packages: BTreeSet<String>,
    manifest: Option<String>,
    // The profile and the target, as they are to be written.
    other: BTreeSet<String>,
}

impl Options {
    fn read<'a>(words: impl IntoIterator<Item = &'a str>) -> Self {
        let mut found = Self::default();
        let mut words = words.into_iter().take_while(|word| *word != "--");
        while let Some(word) = words.next() {
            let (option, value) = split(word);
            let mut value = || value.or_else(|| words.next()).unwrap_or_default().to_string();
            match option {
                "--all-features" => found.all_features = true,
                "--no-default-features" => found.no_default = true,
                "--features" => {
                    let names = value();
                    let names = names.split([',', ' ']).filter(|name| !name.is_empty());
                    found.features.extend(names.map(String::from));
                }
                "--workspace" | "--all" => found.workspace = true,
                "--exclude" => _ = found.exclude.insert(value()),
                "--package" => _ = found.packages.insert(value()),
                "--manifest-path" => found.manifest = Some(value()),
                "--release" => _ = found.other.insert("--release".into()),
                "--profile" | "--target" => _ = found.other.insert(format!("{option}={}", value())),
                _ => {}
            }
        }
        found
    }

    fn write(self) -> String {
        let mut words = vec![];
        words.extend(
            self.manifest.map(|manifest| format!("--manifest-path={}", manifest.replace(' ', "%20"))),
        );
        words.extend(self.workspace.then(|| "--workspace".to_string()));
        words.extend(self.exclude.iter().map(|name| format!("--exclude={name}")));
        words.extend(self.packages.iter().map(|name| format!("--package={name}")));
        words.extend(self.all_features.then(|| "--all-features".into()));
        words.extend(self.no_default.then(|| "--no-default-features".into()));
        let features: Vec<_> = self.features.into_iter().collect();
        words.extend((!features.is_empty()).then(|| format!("--features={}", features.join(","))));
        words.extend(self.other);
        words.join(" ")
    }
}

// The long name of an option, and its value when that is in the same word.
fn split(word: &str) -> (&str, Option<&str>) {
    for (short, long) in [("-F", "--features"), ("-p", "--package")] {
        if let Some(value) = word.strip_prefix(short) {
            let value = value.strip_prefix('=').unwrap_or(value);
            return (long, (!value.is_empty()).then_some(value));
        }
    }
    match word.split_once('=') {
        Some((option, value)) => (option, Some(value)),
        None if word == "-r" => ("--release", None),
        None => (word, None),
    }
}

impl Project {
    /// How a run with these options built the tests of the package in this folder.
    pub fn build(&self, folder: &Path, asked: &[String]) -> String {
        let mut options = Options::read(asked.iter().map(String::as_str));
        let here = self.here(options.manifest.as_deref()).filter(|here| **here != self.root);
        // With the older resolver, cargo uses these options for this package and no other.
        let given = options.all_features || options.no_default || !options.features.is_empty();
        let within =
            here.filter(|_| given && self.old_resolver).and_then(|here| here.strip_prefix(&self.root).ok());
        options.manifest = within.map(|folder| folder.join("Cargo.toml").to_string_lossy().into_owned());
        if options.workspace && options.exclude.is_empty() && self.usual.is_empty() {
            options.workspace = false;
        } else if !options.workspace && options.packages.is_empty() {
            // The package that cargo takes when it isn't told, unless that is the whole project.
            let root = || self.usual.is_empty().then_some(&self.root);
            let folder = here.or_else(root).filter(|_| self.packages.len() > 1);
            let package = folder.and_then(|folder| self.packages.get(folder));
            options.packages.extend(package.map(|package| package.name.clone()));
        }
        if !self.has_features(folder) {
            let plain = self.plain(folder);
            options = Options { other: options.other, ..Options::read([plain.as_str()]) };
        }
        options.write()
    }

    // The folder of the package that cargo is started for.
    fn here(&self, manifest: Option<&str>) -> Option<&PathBuf> {
        let here = match manifest {
            Some(manifest) => Path::new(manifest).canonicalize(),
            None => env::current_dir().and_then(|folder| folder.canonicalize()),
        };
        let here = here.ok()?;
        let around = self
            .packages
            .keys()
            .filter(|folder| folder.canonicalize().is_ok_and(|folder| here.starts_with(folder)));
        around.max_by_key(|folder| folder.components().count())
    }

    /// The options that give this build of the package in this folder again. A package without features
    /// runs alone, which is quicker.
    pub fn again(&self, folder: &Path, build: &str) -> Vec<String> {
        if self.has_features(folder) {
            return self.again_with_all(folder, build);
        }
        self.with(vec!["-p".into(), self.packages[folder].id.clone()], build)
    }

    /// The same with every package that was there. It can matter to one without features too: cargo
    /// also shares those of the crates that they depend on.
    pub fn again_with_all(&self, folder: &Path, build: &str) -> Vec<String> {
        let mut packages = self.every_crate.clone();
        if !self.plain(folder).is_empty() {
            packages.extend(["-p".into(), self.packages[folder].id.clone()]);
        }
        self.with(packages, build)
    }

    // A build says itself which packages it had, unless these are all.
    fn with(&self, packages: Vec<String>, build: &str) -> Vec<String> {
        let mut options = Options::read(build.split_whitespace());
        let own = options.manifest.take().map(|manifest| self.root.join(manifest.replace("%20", " ")));
        let manifest = own.filter(|own| own.exists()).unwrap_or_else(|| self.root.join("Cargo.toml"));
        let mut words = vec!["--manifest-path".into(), manifest.to_string_lossy().into()];
        if !options.workspace && options.packages.is_empty() {
            words.extend(packages);
        }
        words.extend(options.write().split_whitespace().map(String::from));
        words
    }

    /// Whether a run with these options builds the package in this folder.
    pub fn takes<'a>(&self, folder: &Path, words: impl IntoIterator<Item = &'a str>) -> bool {
        let (options, package) = (Options::read(words), &self.packages[folder]);
        let is_it = |name: &String| *name == package.name || *name == package.id;
        let is_other = |name: &String| self.packages.values().any(|one| *name == one.name || *name == one.id);
        // Cargo knows more ways to name a package, so one that isn't known here may be this one.
        (options.workspace && !options.exclude.iter().any(is_it))
            || options.packages.iter().any(|name| is_it(name) || !is_other(name))
    }

    // Cargo shares the features of the packages that it builds together. Where there are none, it
    // makes no difference to the tests which these were.
    fn has_features(&self, folder: &Path) -> bool {
        self.with_what_it_needs(folder).iter().any(|folder| !self.packages[folder].features.is_empty())
    }

    /// How a plain run builds the package in this folder.
    pub fn plain(&self, folder: &Path) -> String {
        if self.usual.is_empty() || self.usual.contains(folder) {
            String::new()
        } else {
            format!("--package={}", self.packages[folder].name)
        }
    }

    /// Whether the project still has the packages and the features of this build.
    pub fn has(&self, build: &str) -> bool {
        let options = Options::read(build.split_whitespace());
        let named = |name: &str| self.packages.values().find(|package| package.name == name);
        // A package can also be named by an address or with a version, which cargo looks into.
        let is_name = |name: &str| !name.contains(['/', '@', '#', '*', '?', '[']);
        let feature = |feature: &String| match feature.split_once('/') {
            Some((package, name)) => named(package).is_none_or(|package| package.features.contains_key(name)),
            None => self.packages.values().any(|package| package.features.contains_key(feature)),
        };
        options.packages.iter().all(|name| !is_name(name) || named(name).is_some())
            && options.features.iter().all(feature)
    }

    /// The features of a package that are surely on with these options. Other packages may turn on
    /// more.
    pub fn enabled<'a>(&self, folder: &Path, words: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
        let (options, package) = (Options::read(words), &self.packages[folder]);
        let mut next: Vec<String> = vec![];
        if options.all_features {
            next.extend(package.features.keys().cloned());
        }
        if !options.no_default {
            next.push("default".into());
        }
        next.extend(options.features.iter().map(|feature| match feature.split_once('/') {
            Some((name, feature)) if name == package.name => feature.to_string(),
            _ => feature.clone(),
        }));
        let mut on = BTreeSet::new();
        while let Some(name) = next.pop() {
            if let Some(more) = package.features.get(&name) {
                if on.insert(name) {
                    next.extend(more.iter().cloned());
                }
            }
        }
        on
    }

    /// The folders of a package and of the project's packages that it depends on.
    pub fn with_what_it_needs(&self, folder: &Path) -> BTreeSet<PathBuf> {
        let (mut found, mut next) = (BTreeSet::new(), vec![folder.to_path_buf()]);
        while let Some(folder) = next.pop() {
            if let Some(package) = self.packages.get(&folder) {
                if found.insert(folder) {
                    next.extend(package.needs.iter().cloned());
                }
            }
        }
        found
    }
}
