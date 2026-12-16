//! Version 1 uses explicit tags and fixed-width little-endian integers.
//! No platform-dependent layouts or function addresses enter the file.
use super::*;

const MAGIC: &[u8; 4] = b"MGSV";
const VERSION: u8 = 1;

// FNV-1a detects accidental corruption. It does not authenticate a file.
pub(super) fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

#[derive(Default)]
pub(super) struct Writer(Vec<u8>);
impl Writer {
    pub fn header(revision: &str) -> Self {
        let mut w = Self(MAGIC.to_vec());
        w.tag(VERSION);
        w.string(revision);
        w
    }
    pub fn checksum(&self) -> u64 {
        checksum(&self.0)
    }
    pub fn seal(mut self) -> Vec<u8> {
        self.num(self.checksum());
        self.0
    }
    pub fn append(&mut self, other: Writer) {
        self.0.extend(other.0);
    }
    pub fn tag(&mut self, n: u8) {
        self.0.push(n);
    }
    pub fn flag(&mut self, value: bool) {
        self.tag(value.into());
    }
    pub fn num(&mut self, n: u64) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }
    pub fn wide(&mut self, n: u128) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }
    pub fn count(&mut self, n: usize) {
        self.num(n as u64);
    }
    pub fn string(&mut self, s: &str) {
        self.count(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }
    pub fn strings(&mut self, items: &[String]) {
        self.count(items.len());
        for item in items {
            self.string(item);
        }
    }
    pub fn pairs(&mut self, pairs: &[(String, String)]) {
        self.count(pairs.len());
        for (a, b) in pairs {
            self.string(a);
            self.string(b);
        }
    }
    pub fn paths(&mut self, paths: &[Vec<String>]) {
        self.count(paths.len());
        for path in paths {
            self.strings(path);
        }
    }
    pub fn node(&mut self, node: &Option<String>) {
        self.flag(node.is_some());
        if let Some(id) = node {
            self.string(id);
        }
    }
}

pub(super) struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    pub fn open(bytes: &'a [u8], revision: &str) -> Result<Self, Error> {
        let (body, tail) = bytes
            .split_last_chunk::<8>()
            .ok_or_else(|| Error::new("truncated save"))?;
        let mut r = Self(body);
        if r.take(4)? != MAGIC {
            return Err(Error::new("invalid save header"));
        }
        if r.tag()? != VERSION {
            return Err(Error::new("unsupported save version"));
        }
        if checksum(body) != u64::from_le_bytes(*tail) {
            return Err(Error::new("save checksum mismatch"));
        }
        if r.string()? != revision {
            return Err(Error::new("incompatible rules revision"));
        }
        Ok(r)
    }
    pub fn done(&self) -> bool {
        self.0.is_empty()
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let (part, rest) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| Error::new("truncated save"))?;
        self.0 = rest;
        Ok(part)
    }
    pub fn tag(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    pub fn flag(&mut self) -> Result<bool, Error> {
        match self.tag()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::new("invalid save flag")),
        }
    }
    pub fn num(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn wide(&mut self) -> Result<u128, Error> {
        Ok(u128::from_le_bytes(self.take(16)?.try_into().unwrap()))
    }
    // Every item consumes at least one byte. Never allocate from an unchecked count.
    pub fn count(&mut self) -> Result<usize, Error> {
        usize::try_from(self.num()?)
            .ok()
            .filter(|&n| n <= self.0.len())
            .ok_or_else(|| Error::new("invalid save length"))
    }
    pub fn string(&mut self) -> Result<String, Error> {
        let n = self.count()?;
        std::str::from_utf8(self.take(n)?)
            .map(str::to_owned)
            .map_err(|_| Error::new("invalid text in save"))
    }
    pub fn strings(&mut self) -> Result<Vec<String>, Error> {
        (0..self.count()?).map(|_| self.string()).collect()
    }
    pub fn pairs(&mut self) -> Result<Vec<(String, String)>, Error> {
        (0..self.count()?)
            .map(|_| Ok((self.string()?, self.string()?)))
            .collect()
    }
    pub fn paths(&mut self) -> Result<Vec<Vec<String>>, Error> {
        (0..self.count()?).map(|_| self.strings()).collect()
    }
    pub fn node(&mut self) -> Result<Option<String>, Error> {
        self.flag()?.then(|| self.string()).transpose()
    }
}
