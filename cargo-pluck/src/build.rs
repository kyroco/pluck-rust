//! How cargo was told to build the tests: which crates together, and the features, the profile and
//! the target. Some tests are only there in some builds.
//!
//! A build is written as the options that give it again, with a space inside one as `%20`. Nothing is
//! written for a plain build of the whole project.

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
    // The settings from outside the command, such as `RUSTFLAGS=--cfg slow`.
    env: BTreeSet<String>,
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
                _ if is_setting(option) => _ = found.env.insert(word.into()),
                _ => {}
            }
        }
        found
    }

    fn of(build: &str) -> Self {
        Self::read(words(build).iter().map(String::as_str))
    }

    fn write(self) -> String {
        let plain = |c: &char| *c != '%' && *c != ' ' && !c.is_ascii_control();
        let safe = |c: char| Some(c).filter(plain).map_or_else(|| format!("%{:02x}", c as u32), String::from);
        let words = self.words().into_iter().map(|word| word.chars().map(safe).collect());
        words.collect::<Vec<String>>().join(" ")
    }

    fn words(self) -> Vec<String> {
        let mut words: Vec<_> = self.env.into_iter().collect();
        words.extend(self.manifest.map(|manifest| format!("--manifest-path={manifest}")));
        words.extend(self.workspace.then(|| "--workspace".to_string()));
        words.extend(self.exclude.iter().map(|name| format!("--exclude={name}")));
        words.extend(self.packages.iter().map(|name| format!("--package={name}")));
        words.extend(self.all_features.then(|| "--all-features".into()));
        words.extend(self.no_default.then(|| "--no-default-features".into()));
        let features: Vec<_> = self.features.into_iter().collect();
        words.extend((!features.is_empty()).then(|| format!("--features={}", features.join(","))));
        words.extend(self.other);
        words
    }
}

/// The options of a build, each as cargo takes it.
pub fn words(build: &str) -> Vec<String> {
    let plain = |word: &str| {
        let mut parts = word.split('%');
        let mut out = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let code = part.get(..2).and_then(|code| u8::from_str_radix(code, 16).ok());
            out.extend(code.map(char::from));
            out += part.get(2..).unwrap_or_default();
        }
        out
    };
    build.split(' ').filter(|word| !word.is_empty()).map(plain).collect()
}

/// A build as someone would type it: its options, or all of the command when something is set before it.
pub fn shown(build: &str) -> String {
    let quoted = |word: String| match word.split_once('=') {
        Some((option, value)) if value.contains(|c: char| c == ' ' || c == '"' || c.is_ascii_control()) => {
            format!("{option}='{value}'")
        }
        _ => word,
    };
    let (set, mut words): (Vec<_>, Vec<_>) =
        words(build).into_iter().map(quoted).partition(|word| !word.starts_with('-'));
    if !set.is_empty() {
        words.splice(0..0, set.into_iter().chain(["cargo pluck itall".into()]));
    }
    words.join(" ")
}

/// Whether nothing but the choice of packages makes this another build than a plain one.
pub fn is_choice(build: &str) -> bool {
    let options = Options { workspace: false, manifest: None, ..Options::of(build) };
    Options { packages: BTreeSet::new(), exclude: BTreeSet::new(), ..options }.words().is_empty()
}

/// Whether what has this name outside the command can change which tests there are.
pub fn is_setting(name: &str) -> bool {
    ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_TARGET"].contains(&name)
        || name.starts_with("CARGO_PROFILE_")
        || (name.starts_with("CARGO_TARGET_") && name.ends_with("_RUSTFLAGS"))
}

fn settings() -> BTreeSet<String> {
    let all = env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value)));
    let ours = all.filter(|(name, value)| is_setting(name) && !value.is_empty());
    ours.map(|(name, value)| format!("{name}={}", value.to_string_lossy())).collect()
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
        options.env = settings();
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
            options = Options { other: options.other, ..Options::of(&self.plain(folder)) };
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
        if self.is_extra(folder) {
            packages.extend(["-p".into(), self.packages[folder].id.clone()]);
        }
        self.with(packages, build)
    }

    // A build says itself which packages it had, unless these are all.
    fn with(&self, packages: Vec<String>, build: &str) -> Vec<String> {
        let mut options = Options::of(build);
        let own = options.manifest.take().map(|manifest| self.root.join(manifest));
        let manifest = own.filter(|own| own.exists()).unwrap_or_else(|| self.root.join("Cargo.toml"));
        let mut words: Vec<_> = std::mem::take(&mut options.env).into_iter().collect();
        words.extend(["--manifest-path".into(), manifest.to_string_lossy().into()]);
        if !options.workspace && options.packages.is_empty() {
            words.extend(packages);
        }
        words.extend(options.words());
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

    /// How a plain run builds the package in this folder, for whoever asks now.
    pub fn plain(&self, folder: &Path) -> String {
        let package = self.is_extra(folder).then(|| self.packages[folder].name.clone());
        Options { env: settings(), packages: package.into_iter().collect(), ..Options::default() }.write()
    }

    /// Whether this is such a build. One of the whole project had this package too.
    pub fn is_plain(&self, folder: &Path, build: &str) -> bool {
        build == self.plain(folder) || build == Options { env: settings(), ..Options::default() }.write()
    }

    // Whether cargo leaves the package out unless it is named.
    fn is_extra(&self, folder: &Path) -> bool {
        !self.usual.is_empty() && !self.usual.contains(folder)
    }

    /// What is left of this build without the packages and the features that the project no longer has.
    pub fn left(&self, build: &str) -> String {
        let mut options = Options::of(build);
        let named = |name: &str| self.packages.values().find(|package| package.name == name);
        // A package can also be named by an address or with a version, which cargo looks into.
        let is_name = |name: &str| !name.contains(['/', '@', '#', '*', '?', '[']);
        options.packages.retain(|name| !is_name(name) || named(name).is_some());
        options.features.retain(|feature| match feature.split_once('/') {
            Some((package, name)) => named(package).is_none_or(|package| package.features.contains_key(name)),
            None => self.packages.values().any(|package| package.features.contains_key(feature)),
        });
        options.write()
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
