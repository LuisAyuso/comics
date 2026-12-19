//! The last page read in each book, one `page\tcount\tpath` line per book.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::library::config_dir;

#[derive(Clone, Default)]
pub struct Progress(
    Rc<RefCell<HashMap<PathBuf, (u32, u32)>>>,
    /// Where it was loaded from and saves to; `None` keeps it in memory.
    Option<Rc<PathBuf>>,
);

impl Progress {
    pub fn load() -> Self {
        Self::load_from(config_dir().join("progress.txt"))
    }

    /// Progress kept in `file` instead of the config directory.
    pub fn load_from(file: PathBuf) -> Self {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let map = text
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, '\t');
                let page = f.next()?.parse().ok()?;
                let count = f.next()?.parse().ok()?;
                Some((PathBuf::from(f.next()?), (page, count)))
            })
            .collect();
        Progress(Rc::new(RefCell::new(map)), Some(Rc::new(file)))
    }

    pub fn page(&self, path: &Path) -> u32 {
        self.0.borrow().get(path).map_or(0, |p| p.0)
    }

    /// Unread, part read (how far), or read to the last page.
    pub fn status(&self, path: &Path) -> Status {
        match self.0.borrow().get(path) {
            Some(&(page, count)) if count > 0 && page + 1 >= count => Status::Read,
            Some(&(page, count)) if page > 0 => Status::Reading((page + 1) as f32 / count as f32),
            _ => Status::Unread,
        }
    }

    pub fn set(&self, path: &Path, page: u32, count: u32) {
        if self.0.borrow().get(path) == Some(&(page, count)) {
            return;
        }
        self.0.borrow_mut().insert(path.into(), (page, count));
        self.save();
    }

    /// Back to unread: the book opens on its first page again.
    pub fn reset(&self, path: &Path) {
        if self.0.borrow_mut().remove(path).is_some() {
            self.save();
        }
    }

    fn save(&self) {
        let Some(file) = &self.1 else { return };
        let text: String = self
            .0
            .borrow()
            .iter()
            .map(|(p, (page, count))| format!("{page}\t{count}\t{}\n", p.display()))
            .collect();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(file.as_path(), text) {
            eprintln!("can't save progress: {e}");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Unread,
    Reading(f32),
    Read,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_follows_the_last_page_seen() {
        let p = Progress::default();
        let book = Path::new("/nowhere/book.pdf");
        assert_eq!(p.status(book), Status::Unread);
        p.0.borrow_mut().insert(book.into(), (4, 10));
        assert_eq!(p.status(book), Status::Reading(0.5));
        p.0.borrow_mut().insert(book.into(), (9, 10));
        assert_eq!(p.status(book), Status::Read);
        p.0.borrow_mut().remove(book);
        assert_eq!(p.status(book), Status::Unread);
    }
}
