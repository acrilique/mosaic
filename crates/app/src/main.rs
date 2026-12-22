mod i18n;
mod images;
mod model;
mod state;
mod tray;
mod ui;
mod update;

use std::path::PathBuf;

rust_i18n::i18n!("locales", fallback = "en");

/// Where exports go until another place is chosen, inside the system's
/// Pictures folder: apart from the photos, as Picasa's `Picasa/Exports`
/// was. Not translated, or a change of language would start a second one.
const EXPORTS: &str = "Mosaic/Exports";
/// Beside it, what is made from the photos: as Picasa kept its
/// `Collages` and `Movies` in a `Picasa` folder there.
const PROJECTS: &str = "Mosaic";

fn main() {
    // Folders given on the command line are shown for this run only;
    // otherwise the remembered ones are used and changes to them are saved.
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let config_dir = dirs::config_dir().map(|dir| dir.join("mosaic"));
    let roots_file = config_dir.as_ref().map(|dir| dir.join("folders.txt"));
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("mosaic");

    let (roots, roots_file) = if args.is_empty() {
        (
            roots_file.as_deref().map_or_default(state::load_roots),
            roots_file,
        )
    } else {
        let always = |path| state::Root {
            path,
            mode: state::Mode::Always,
        };
        (args.into_iter().map(always).collect(), None)
    };
    i18n::init();
    ui::run(ui::Config {
        roots,
        roots_file,
        state_dir: config_dir,
        cache_dir,
        picasa_dirs: model::find_picasa_dirs(),
        watch: true,
        export_dir: dirs::picture_dir()
            .or_else(dirs::home_dir)
            .map(|pictures| pictures.join(EXPORTS)),
        projects_dir: dirs::picture_dir()
            .or_else(dirs::home_dir)
            .map(|pictures| pictures.join(PROJECTS)),
        outside: std::sync::Arc::new(ui::System),
    });
}
