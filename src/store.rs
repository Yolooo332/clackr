//! Results kept between runs, one JSON object per line.

use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Record {
    /// Unix seconds.
    pub at: u64,
    /// Results of the same kind can be compared, e.g. "time 30 english".
    pub kind: String,
    pub wpm: f64,
    pub raw: f64,
    pub accuracy: f64,
    pub consistency: f64,
    pub secs: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag: String,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn make_folder_of(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), fs::create_dir_all)
}

/// Write a whole file. A crash, or another copy doing the same, never leaves half of one.
pub fn replace(path: &Path, text: &str) -> io::Result<()> {
    make_folder_of(path)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}

#[derive(Default)]
pub struct History {
    pub records: Vec<Record>,
    path: Option<PathBuf>,
    /// The file ends mid-line, so the next record needs a new one.
    torn: bool,
}

impl History {
    /// Lines that cannot be read are skipped, never removed.
    pub fn open(path: PathBuf) -> Self {
        let text = fs::read_to_string(&path).unwrap_or_default();
        Self {
            records: text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect(),
            torn: !text.is_empty() && !text.ends_with('\n'),
            path: Some(path),
        }
    }

    pub fn add(&mut self, r: Record) -> io::Result<()> {
        if let Some(path) = &self.path {
            make_folder_of(path)?;
            let mut line = String::new();
            if std::mem::take(&mut self.torn) {
                line.push('\n');
            }
            line.push_str(&serde_json::to_string(&r)?);
            line.push('\n');
            // One append, so two running copies cannot interleave.
            OpenOptions::new().create(true).append(true).open(path)?.write_all(line.as_bytes())?;
        }
        self.records.push(r);
        Ok(())
    }

    pub fn of<'a>(&'a self, kind: &'a str) -> impl DoubleEndedIterator<Item = &'a Record> {
        self.records.iter().filter(move |r| r.kind == kind)
    }

    pub fn best(&self, kind: &str) -> Option<f64> {
        self.of(kind).map(|r| r.wpm).max_by(f64::total_cmp)
    }

    pub fn last(&self, kind: &str) -> Option<f64> {
        self.of(kind).next_back().map(|r| r.wpm)
    }

    /// Mean of the last ten.
    pub fn average(&self, kind: &str) -> Option<f64> {
        let v: Vec<f64> = self.of(kind).rev().take(10).map(|r| r.wpm).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    }
}

/// History that is read in the background, so it never delays the first frame.
pub enum Loader {
    Ready(History),
    Loading(JoinHandle<History>),
}

impl Loader {
    pub fn start(path: PathBuf) -> Self {
        Self::Loading(std::thread::spawn(move || History::open(path)))
    }

    /// Waits only if reading has not finished yet.
    pub fn get(&mut self) -> &mut History {
        if let Self::Loading(_) = self
            && let Self::Loading(h) = std::mem::replace(self, Self::Ready(History::default()))
        {
            *self = Self::Ready(h.join().unwrap_or_default());
        }
        match self {
            Self::Ready(h) => h,
            Self::Loading(_) => unreachable!("replaced above"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn rec(kind: &str, wpm: f64) -> Record {
        Record {
            at: 1,
            kind: kind.into(),
            wpm,
            raw: wpm,
            accuracy: 97.5,
            consistency: 80.0,
            secs: 30.0,
            tag: String::new(),
        }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clackr-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn saves_and_reads_back() {
        let dir = temp("round");
        let path = dir.join("deep/history.jsonl");
        let mut h = History::open(path.clone());
        h.add(rec("a", 80.0)).unwrap();
        h.add(Record { tag: "q\"\n".into(), ..rec("a", 90.0) }).unwrap();
        h.add(rec("b", 200.0)).unwrap();
        let back = History::open(path);
        assert_eq!(back.records, h.records);
        assert_eq!(
            (back.best("a"), back.last("a"), back.average("a")),
            (Some(90.0), Some(90.0), Some(85.0))
        );
        assert_eq!(back.best("none"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn survives_damage_without_losing_anything() {
        let dir = temp("torn");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
        let good = serde_json::to_string(&rec("a", 70.0)).unwrap();
        std::fs::write(&path, format!("garbage\n{good}\n{{\"at\":1,\"ki")).unwrap();
        let mut h = History::open(path.clone());
        assert_eq!(h.records.len(), 1);
        h.add(rec("a", 75.0)).unwrap();
        assert_eq!(History::open(path.clone()).records.len(), 2);
        assert!(std::fs::read_to_string(path).unwrap().starts_with("garbage\n"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_is_empty() {
        let mut l = Loader::start(temp("none").join("x"));
        assert!(l.get().records.is_empty());
    }
}
