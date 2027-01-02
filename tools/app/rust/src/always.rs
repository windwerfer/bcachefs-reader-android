// SPDX-License-Identifier: GPL-2.0-only
//! The checkbox "Always do this with this stick", for the plug-in that is in now. A second small
//! text file beside [`crate::settings`], read back only to the letter. The file does not by itself
//! take a later plug-in: vendor, product and size are the same for two sticks of one model.
//! Telling a stick apart is the next step.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use abfs_android_glue::{Priority, log};

/// The name of the file.
pub const FILE: &str = "always.txt";
/// The first line. Anything else means nothing is stored.
const HEADER: &str = "always 1\n";
/// The most bytes read of it.
const READ_MAX: u64 = 4096;

/// USB vendor, product and disk size, as Android gives them before the USB permission. Not enough
/// to tell two sticks apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Id {
    pub vendor: u16,
    pub product: u16,
    pub size: u64,
}

struct Kept {
    all: Vec<Id>,
    dir: Option<PathBuf>,
}

fn kept() -> MutexGuard<'static, Kept> {
    static KEPT: Mutex<Kept> = Mutex::new(Kept {
        all: Vec::new(),
        dir: None,
    });
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads the file in @dir. A file this version would not write means nothing is stored.
pub(crate) fn start(dir: &Path) {
    let all = match read(dir) {
        Ok(all) => all,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            log(Priority::Warn, &format!("{FILE} is not used: {e}"));
            Vec::new()
        }
    };
    let mut kept = kept();
    kept.dir = Some(dir.to_path_buf());
    kept.all = all;
}

/// Whether @id was stored. None was not.
pub(crate) fn holds(id: Option<Id>) -> bool {
    id.is_some_and(|id| kept().all.contains(&id))
}

/// Stores @id, or drops it. Nothing is written for None: the stick could not be told apart.
pub(crate) fn keep(id: Option<Id>, on: bool) {
    let Some(id) = id else {
        return;
    };
    let (dir, all) = {
        let mut kept = kept();
        if on {
            if !kept.all.contains(&id) {
                kept.all.push(id);
                kept.all.sort();
            }
        } else {
            kept.all.retain(|one| *one != id);
        }
        (kept.dir.clone(), kept.all.clone())
    };
    let Some(dir) = dir else {
        return;
    };
    let write = thread::Builder::new().name("abfs-always".into());
    if let Err(e) = write.spawn(move || {
        if let Err(e) = store(&dir, &all) {
            log(Priority::Warn, &format!("{FILE} could not be written: {e}"));
        }
    }) {
        log(Priority::Warn, &format!("no thread to write {FILE}: {e}"));
    }
}

fn read(dir: &Path) -> io::Result<Vec<Id>> {
    let mut file = File::open(dir.join(FILE))?;
    let len = file.metadata()?.len();
    if len > READ_MAX {
        return Ok(Vec::new());
    }
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(parse(&text).unwrap_or_default())
}

fn store(dir: &Path, all: &[Id]) -> io::Result<()> {
    let new = dir.join(format!("{FILE}.new"));
    let mut file = File::create(&new)?;
    file.write_all(text(all).as_bytes())?;
    file.sync_all()?;
    fs::rename(new, dir.join(FILE))?;
    Ok(())
}

fn text(all: &[Id]) -> String {
    let mut lines = vec![HEADER.to_string()];
    for id in all {
        lines.push(format!(
            "{:04x} {:04x} {}\n",
            id.vendor, id.product, id.size
        ));
    }
    lines.concat()
}

/// None: not a file this version writes.
fn parse(text: &str) -> Option<Vec<Id>> {
    let rest = text.strip_prefix(HEADER)?;
    if rest.is_empty() {
        return Some(Vec::new());
    }
    let mut all = Vec::new();
    for line in rest.split_inclusive('\n') {
        let line = line.strip_suffix('\n')?;
        let mut parts = line.split(' ');
        let vendor = u16::from_str_radix(parts.next()?, 16).ok()?;
        let product = u16::from_str_radix(parts.next()?, 16).ok()?;
        let size = parts.next()?.parse().ok()?;
        if parts.next().is_some() || format!("{vendor:04x} {product:04x} {size}") != line {
            return None;
        }
        all.push(Id {
            vendor,
            product,
            size,
        });
    }
    let mut sorted = all.clone();
    sorted.sort();
    sorted.dedup();
    (sorted == all).then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_not_ours_stores_nothing_and_a_choice_comes_back() {
        let id = Id {
            vendor: 0x0781,
            product: 0x5581,
            size: 16_000_000_000,
        };
        assert_eq!(parse("always 1\n"), Some(vec![]));
        assert_eq!(parse(&text(&[id])), Some(vec![id]));
        assert_eq!(parse("always 1\n0781 5581 16000000000\n"), Some(vec![id]));
        for bad in [
            "",
            "always 2\n",
            "always 1\n",
            "always 1\n0781 5581\n",
            "always 1\n0781 5581 1 extra\n",
            "always 1\nZZZZ 5581 1\n",
            "always 1\n5581 0781 1\n0781 5581 2\n",
        ] {
            if bad == "always 1\n" {
                continue;
            }
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        let dir = std::env::temp_dir().join(format!("abfs-always-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).expect("a directory");
        fs::write(dir.join(FILE), "not ours\n").expect("a file");
        assert_eq!(read(&dir).expect("read"), Vec::new(), "not our file");
        store(&dir, &[id]).expect("write");
        assert_eq!(read(&dir).expect("read back"), vec![id]);
        store(&dir, &[]).expect("clear");
        assert_eq!(read(&dir).expect("empty"), Vec::new());
        let _ = fs::remove_dir_all(&dir);
    }
}
