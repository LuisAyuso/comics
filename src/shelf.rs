//! The folders to look for comics in, and the books found there. The list is
//! kept in `folders.txt` in the config directory, one path per line.

use std::cell::{Ref, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::library::{Book, config_dir, default_root, home, scan};

#[derive(Clone)]
pub struct Shelf {
    folders: Rc<RefCell<Vec<PathBuf>>>,
    books: Rc<RefCell<Vec<Book>>>,
    /// False for folders given on the command line: changes last only for
    /// this run.
    persist: bool,
}

fn file() -> PathBuf {
    config_dir().join("folders.txt")
}

/// `~` and `~/…` become the home folder.
pub fn expand(s: &str) -> PathBuf {
    let s = s.trim();
    match s.strip_prefix('~') {
        Some("") => home(),
        Some(rest) if rest.starts_with('/') => home().join(&rest[1..]),
        _ => PathBuf::from(s),
    }
}

fn parse(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(PathBuf::from)
        .collect()
}

impl Shelf {
    /// The saved folders, or the default one before anything was saved.
    pub fn load() -> Self {
        let folders = match std::fs::read_to_string(file()) {
            Ok(text) => parse(&text),
            Err(_) => vec![default_root()],
        };
        Self::new(folders, true)
    }

    /// These folders for this run only, e.g. from the command line.
    pub fn temporary(folders: Vec<PathBuf>) -> Self {
        Self::new(folders, false)
    }

    fn new(folders: Vec<PathBuf>, persist: bool) -> Self {
        let shelf = Shelf {
            folders: Rc::new(RefCell::new(folders)),
            books: Rc::default(),
            persist,
        };
        shelf.rescan();
        shelf
    }

    pub fn folders(&self) -> Ref<'_, Vec<PathBuf>> {
        self.folders.borrow()
    }

    pub fn books(&self) -> Ref<'_, Vec<Book>> {
        self.books.borrow()
    }

    pub fn persistent(&self) -> bool {
        self.persist
    }

    pub fn rescan(&self) {
        let mut books: Vec<Book> = self.folders().iter().flat_map(|f| scan(f)).collect();
        books.sort_by(|a, b| {
            crate::library::natural_cmp(&a.title.to_lowercase(), &b.title.to_lowercase())
        });
        // Folders inside other folders would list their comics twice.
        let mut seen = std::collections::HashSet::new();
        books.retain(|b| seen.insert(b.path.clone()));
        *self.books.borrow_mut() = books;
    }

    /// Adds a folder typed by the user; the message says why not.
    pub fn add(&self, typed: &str) -> Result<(), String> {
        if typed.trim().is_empty() {
            return Err("Type the path of a folder.".into());
        }
        let path = expand(typed);
        if !path.is_dir() {
            return Err(format!("{} is not a folder.", path.display()));
        }
        let same = |a: &Path, b: &Path| a == b || a.canonicalize().ok() == b.canonicalize().ok();
        if self.folders().iter().any(|f| same(f, &path)) {
            return Err(format!("{} is already in the list.", path.display()));
        }
        self.folders.borrow_mut().push(path);
        self.changed();
        Ok(())
    }

    pub fn remove(&self, i: usize) {
        let mut f = self.folders.borrow_mut();
        if i < f.len() {
            f.remove(i);
        }
        drop(f);
        self.changed();
    }

    fn changed(&self) {
        self.rescan();
        if !self.persist {
            return;
        }
        let text: String = self
            .folders()
            .iter()
            .map(|f| format!("{}\n", f.display()))
            .collect();
        let _ = std::fs::create_dir_all(config_dir());
        if let Err(e) = std::fs::write(file(), text) {
            eprintln!("can't save folders: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_one_folder_per_line() {
        let f = parse("/a/b\n\n  /c d  \n# note\n");
        assert_eq!(f, [PathBuf::from("/a/b"), PathBuf::from("/c d")]);
    }

    #[test]
    fn expands_home() {
        assert_eq!(expand("~"), home());
        assert_eq!(expand(" ~/x/y "), home().join("x/y"));
        assert_eq!(expand("/abs"), PathBuf::from("/abs"));
        assert_eq!(expand("~other"), PathBuf::from("~other"));
    }

    #[test]
    fn add_checks_and_remove_rescans() {
        let dir = std::env::temp_dir().join(format!("comics-shelf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("one")).unwrap();
        std::fs::create_dir_all(dir.join("two")).unwrap();
        std::fs::write(dir.join("one/a.pdf"), b"").unwrap();
        std::fs::write(dir.join("two/b.cbz"), b"").unwrap();

        let s = Shelf::temporary(vec![dir.join("one")]);
        assert_eq!(s.books().len(), 1);
        assert!(s.add(dir.join("missing").to_str().unwrap()).is_err());
        assert!(
            s.add(dir.join("one").to_str().unwrap()).is_err(),
            "duplicate"
        );
        s.add(dir.join("two").to_str().unwrap()).unwrap();
        assert_eq!(s.books().len(), 2);
        // A parent of both lists each book once.
        s.add(dir.to_str().unwrap()).unwrap();
        assert_eq!(s.books().len(), 2);
        s.remove(2);
        s.remove(0);
        assert_eq!(s.books().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
