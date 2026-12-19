use std::path::PathBuf;

fn main() {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(comics::library::default_root);
    dfui::run(comics::Comics::new(&root));
}
