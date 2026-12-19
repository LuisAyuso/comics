use std::path::PathBuf;

use comics::shelf::Shelf;

/// Folders given on the command line are used for this run only; without
/// any, the ones chosen in Settings.
fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let shelf = if args.is_empty() {
        Shelf::load()
    } else {
        Shelf::temporary(args)
    };
    dfui::run(comics::Comics::new(shelf));
}
