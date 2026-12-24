//! Reads the file in which a program built with `-Cinstrument-coverage` counts what it ran.
//!
//! The format is LLVM's `InstrProfData.inc`. Rust 1.95 writes version 10 and Rust 1.100 version
//! 11, which has room for one more set of counters. Any other version is refused, since a wrong
//! guess would blame good tests.

use std::collections::HashMap;

/// The names in one program, by the hash its counters refer to them with.
pub type Names = HashMap<u64, String>;

pub struct Record<'a> {
    bytes: &'a [u8],
    functions: usize,
    data: usize,
    record: usize,
    count_at: usize,
    counters: usize,
    counters_end: usize,
    delta: u64,
    names: &'a [u8],
}

impl<'a> Record<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self, String> {
        let word = |at: usize| {
            let word = bytes.get(at * 8..at * 8 + 8).ok_or("a record of what ran is cut short")?;
            Ok::<u64, String>(u64::from_le_bytes(word.try_into().unwrap()))
        };
        if word(0)? != 0xff6c_7072_6f66_7281 {
            return Err("a record of what ran is not one that a 64-bit program writes".into());
        }
        let version = word(1)? & 0xffff_ffff;
        let (header, record, count_at) = match version {
            10 => (16, 64, 48),
            11 => (19, 72, 56),
            other => {
                return Err(format!(
                    "this Rust writes version {other} of LLVM's records, and cargo-pluck reads 10 and 11"
                ))
            }
        };
        let size = |at: usize| Ok::<usize, String>(word(at)? as usize);
        let (names_size, delta) = if version == 10 { (size(9)?, word(10)?) } else { (size(12)?, word(13)?) };
        let functions = size(3)?;
        let data = header * 8 + size(2)?;
        let counters = data + functions * record + size(4)?;
        let counters_end = counters + size(5)? * 8;
        let mut names = counters_end + size(6)? + size(7)? + size(8)?;
        if version == 11 {
            names += size(9)? * 8 + size(10)?;
        }
        let names = bytes.get(names..names + names_size).ok_or("a record of what ran is cut short")?;
        Ok(Self { bytes, functions, data, record, count_at, counters, counters_end, delta, names })
    }

    /// Tells programs apart, since the tests of one program all bring the same names.
    pub fn key(&self) -> [u8; 16] {
        md5::compute(self.names).0
    }

    /// Every function the program knows of, whether or not it was linked in.
    pub fn names(&self) -> Result<Names, String> {
        let mut names = Names::new();
        let mut at = 0;
        while at < self.names.len() {
            if self.names[at] == 0 {
                at += 1;
                continue;
            }
            let size = self.number(&mut at);
            if self.number(&mut at) != 0 {
                return Err("the names in a record are compressed".into());
            }
            let block = self.names.get(at..at + size).ok_or("the names in a record are cut short")?;
            for name in block.split(|byte| *byte == 1) {
                let hash = u64::from_le_bytes(md5::compute(name).0[..8].try_into().unwrap());
                // A private name comes after the file it was compiled in.
                let name = String::from_utf8_lossy(name);
                let name = name.rsplit([':', ';']).next().unwrap_or_default();
                names.insert(hash, format!("{:#}", rustc_demangle::demangle(name)));
            }
            at += size;
        }
        Ok(names)
    }

    /// The hashes of the functions that ran.
    pub fn ran(&self) -> Vec<u64> {
        let word = |at: usize| u64::from_le_bytes(self.bytes[at..at + 8].try_into().unwrap());
        (0..self.functions)
            .filter_map(|n| {
                let at = self.data + n * self.record;
                let count = u32::from_le_bytes(
                    self.bytes[at + self.count_at..at + self.count_at + 4].try_into().unwrap(),
                ) as usize;
                // Each record points at its counters from where it stands itself.
                let offset = word(at + 16).wrapping_sub(self.delta).wrapping_add((n * self.record) as u64);
                let from = self.counters + offset as usize;
                let to = (from + count * 8).min(self.counters_end);
                (from..to).step_by(8).any(|at| word(at) != 0).then(|| word(at))
            })
            .collect()
    }

    fn number(&self, at: &mut usize) -> usize {
        let (mut number, mut shift) = (0, 0);
        while let Some(byte) = self.names.get(*at) {
            *at += 1;
            number |= ((byte & 127) as usize) << shift;
            shift += 7;
            if byte & 128 == 0 {
                break;
            }
        }
        number
    }
}
