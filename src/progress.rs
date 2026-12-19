//! The last page read in each book, one `page\tcount\tpath` line per book.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::library::config_dir;

#[derive(Clone, Default)]
pub struct Progress(Rc<RefCell<HashMap<PathBuf, (u32, u32)>>>);

fn file() -> PathBuf {
    config_dir().join("progress.txt")
}

impl Progress {
    pub fn load() -> Self {
        let text = std::fs::read_to_string(file()).unwrap_or_default();
        let map = text
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, '\t');
                let page = f.next()?.parse().ok()?;
                let count = f.next()?.parse().ok()?;
                Some((PathBuf::from(f.next()?), (page, count)))
            })
            .collect();
        Progress(Rc::new(RefCell::new(map)))
    }

    pub fn page(&self, path: &Path) -> u32 {
        self.0.borrow().get(path).map_or(0, |p| p.0)
    }

    /// How far into the book, once it has been opened.
    pub fn fraction(&self, path: &Path) -> Option<f32> {
        let (page, count) = *self.0.borrow().get(path)?;
        (count > 1 && page > 0).then(|| (page + 1) as f32 / count as f32)
    }

    pub fn set(&self, path: &Path, page: u32, count: u32) {
        let mut map = self.0.borrow_mut();
        if map.get(path) == Some(&(page, count)) {
            return;
        }
        map.insert(path.into(), (page, count));
        let text: String = map
            .iter()
            .map(|(p, (page, count))| format!("{page}\t{count}\t{}\n", p.display()))
            .collect();
        let _ = std::fs::create_dir_all(config_dir());
        if let Err(e) = std::fs::write(file(), text) {
            eprintln!("can't save progress: {e}");
        }
    }
}
