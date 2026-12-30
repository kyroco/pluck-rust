//! How cargo was told to build the tests: the features, the profile and the target. Some tests are
//! only there in some builds.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

/// What cargo says about one package of the project.
#[derive(Default)]
pub struct Package {
    pub name: String,
    /// The folders of the project's packages that it depends on.
    pub needs: BTreeSet<PathBuf>,
    /// Each feature with those that it turns on.
    pub features: BTreeMap<String, Vec<String>>,
}

impl Package {
    /// The options that say how this package was built, always written alike, so nothing for a plain
    /// build. A feature that it hasn't is left out, since cargo refuses one.
    pub fn build(&self, options: &[String]) -> String {
        let (mut all, mut bare, mut named, mut other) = (false, false, BTreeSet::new(), BTreeSet::new());
        let mut options =
            options.iter().take_while(|option| *option != "--").flat_map(|option| split(option));
        while let Some((option, value)) = options.next() {
            let mut value = || value.clone().or_else(|| Some(options.next()?.0)).unwrap_or_default();
            match option.as_str() {
                "--all-features" => all = !self.features.is_empty(),
                "--no-default-features" => bare = self.features.contains_key("default"),
                "--features" => named.extend(value().split([',', ' ']).filter_map(|name| self.own(name))),
                "--release" => _ = other.insert(option),
                "--profile" | "--target" => _ = other.insert(format!("{option}={}", value())),
                _ => {}
            }
        }
        let mut build = vec![];
        if all {
            build.push("--all-features".into());
        } else {
            build.extend(bare.then(|| "--no-default-features".into()));
            let named: Vec<_> = named.into_iter().filter(|name| bare || name != "default").collect();
            build.extend((!named.is_empty()).then(|| format!("--features={}", named.join(","))));
        }
        build.extend(other);
        build.join(" ")
    }

    // Cargo also takes `package/feature`.
    fn own(&self, feature: &str) -> Option<String> {
        let name = match feature.split_once('/') {
            Some((package, name)) if package == self.name => name,
            Some(_) => return None,
            None => feature,
        };
        self.features.contains_key(name).then(|| name.to_string())
    }

    /// The features that are on in such a build.
    pub fn enabled(&self, build: &str) -> BTreeSet<String> {
        let mut next = vec![];
        for option in build.split(' ') {
            match option.split_once('=') {
                Some(("--features", names)) => next.extend(names.split(',').map(String::from)),
                _ if option == "--all-features" => next.extend(self.features.keys().cloned()),
                _ => {}
            }
        }
        if !build.split(' ').any(|option| option == "--no-default-features") {
            next.push("default".into());
        }
        let mut on = BTreeSet::new();
        while let Some(name) = next.pop() {
            if let Some(more) = self.features.get(&name) {
                if on.insert(name) {
                    next.extend(more.iter().cloned());
                }
            }
        }
        on
    }
}

// The long name of an option, and its value when that is in the same word.
fn split(option: &str) -> Option<(String, Option<String>)> {
    let (name, value) = match option.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (option, None),
    };
    Some(match (name, name.strip_prefix("-F")) {
        (_, Some("")) => ("--features".into(), value.map(String::from)),
        (_, Some(names)) => ("--features".into(), Some(names.into())),
        ("-r", _) => ("--release".into(), None),
        _ => (name.into(), value.map(String::from)),
    })
}
