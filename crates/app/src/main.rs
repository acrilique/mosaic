mod i18n;
mod images;
mod model;
mod ui;

use std::path::PathBuf;

rust_i18n::i18n!("locales", fallback = "en");

fn main() {
    // Folders given on the command line are shown for this run only;
    // otherwise the remembered ones are used and changes to them are saved.
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let roots_file = dirs::config_dir().map(|dir| dir.join("mosaic/folders.txt"));
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("mosaic/thumbnails");

    let (roots, roots_file) = if args.is_empty() {
        (
            roots_file.as_deref().map_or_default(model::load_roots),
            roots_file,
        )
    } else {
        (args, None)
    };
    i18n::init();
    ui::run(ui::Config {
        roots,
        roots_file,
        cache_dir,
        picasa_dirs: model::find_picasa_dirs(),
    });
}
