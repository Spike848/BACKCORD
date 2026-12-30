//! Installed Steam games supply native Linux/macOS names even when Discord's
//! catalogue only has a Windows executable. Manifests are looked at at most
//! once a minute, and only those that changed are read ([`Manifests`]); no
//! installed game files are walked.

use super::catalog::{Catalog, GameInfo, normalize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

/// Steamworks Common Redistributables, which Steam installs beside games.
const REDISTRIBUTABLES: u64 = 228980;

/// How many looks at the manifests until each is read again, changed or not:
/// ten minutes' worth, for a game's folder moved without its manifest.
const ALL_AGAIN: u8 = 10;
/// A manifest changed this lately may change again without its date telling:
/// it's read at the next look too.
const SETTLED: Duration = Duration::from_secs(3);

/// A game a manifest lists: its Steam id, where it's installed and its
/// manifest's name.
type Listed = (u64, String, Box<str>);

/// A manifest file's size and when it was last written.
type Stamp = (u64, SystemTime);

/// What the manifests said when last read, by file, so that a look reads
/// only those written since.
#[derive(Default)]
pub(super) struct Manifests {
    /// None for one that lists no game: a tool's, or one that isn't whole.
    files: HashMap<PathBuf, (Stamp, Option<Arc<Listed>>)>,
    looks: u8,
    /// How many files were opened.
    #[cfg(test)]
    opened: usize,
}

impl Manifests {
    /// Whether this look reads every manifest.
    fn all_again(&mut self) -> bool {
        let again = self.looks == 0;
        self.looks = (self.looks + 1) % ALL_AGAIN;
        again
    }
}

/// The size and date of a manifest as its folder lists them, without
/// opening it; none where they can't tell whether it changed: a symbolic
/// link, whose own they are, or one written a moment ago.
fn stamp(file: &fs::DirEntry) -> Option<Stamp> {
    let about = file.metadata().ok().filter(fs::Metadata::is_file)?;
    let written = about.modified().ok()?;
    (written.elapsed().ok()? >= SETTLED).then_some((about.len(), written))
}

/// What the manifest of the game `id` in `library` lists, and whether that
/// stands until it's written again: a game whose folder isn't there yet is
/// looked for again. None when it couldn't be read.
fn read_manifest(id: u64, library: &Path, file: &Path) -> Option<(Option<Arc<Listed>>, bool)> {
    const NO_GAME: (Option<Arc<Listed>>, bool) = (None, true);
    let pairs = pairs(&read_small(file)?);
    let Some((_, directory)) = pairs.iter().find(|(key, _)| key == "installdir") else {
        return Some(NO_GAME);
    };
    // A manifest must not turn an arbitrary parent directory into
    // a game match. Install directories are single path components.
    if directory.is_empty()
        || directory == "."
        || directory == ".."
        || directory.contains(['/', '\\'])
    {
        return Some(NO_GAME);
    }
    let Some((_, name)) = pairs.iter().find(|(key, _)| key == "name") else {
        return Some(NO_GAME);
    };
    if name.trim().is_empty() || name.chars().count() > 128 {
        return Some(NO_GAME);
    }
    let path = library.join("steamapps/common").join(directory);
    // Proton and the Steam Linux Runtime install as apps too, and
    // their processes outlive a game's launch. Each has a
    // toolmanifest.vdf, which no game has.
    if path.join("toolmanifest.vdf").exists() {
        return Some(NO_GAME);
    }
    let (path, there) = match path.canonicalize() {
        Ok(path) => (path, true),
        Err(_) => (path, false),
    };
    let listed = (
        id,
        normalize(&path.to_string_lossy(), cfg!(target_os = "windows")),
        name.as_str().into(),
    );
    Some((Some(Arc::new(listed)), there))
}

#[derive(Default, PartialEq, Eq)]
pub(super) struct Steam {
    /// The games the manifests list.
    manifests: Vec<Arc<Listed>>,
    /// Where each is installed and the game it is, the most specific first.
    installed: Vec<(String, Arc<GameInfo>)>,
}

fn read_small(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 256 * 1024 {
        return None;
    }
    let mut content = String::new();
    file.take(256 * 1024 + 1)
        .read_to_string(&mut content)
        .ok()?;
    (content.len() <= 256 * 1024).then_some(content)
}

/// Valve's text KeyValues: consume quoted key/value pairs without interpreting
/// strings as code, and handle the escaped paths Windows manifests use.
fn pairs(text: &str) -> Vec<(String, String)> {
    let mut chars = text.chars().peekable();
    let mut key = None;
    let mut result = Vec::new();
    while let Some(ch) = chars.next() {
        match ch {
            '{' | '}' => key = None,
            '/' if chars.peek() == Some(&'/') => {
                for ch in chars.by_ref() {
                    if ch == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut value = String::new();
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = chars.next() {
                                if next != '\\' && next != '"' {
                                    value.push('\\');
                                }
                                value.push(next);
                            }
                        }
                        _ => value.push(ch),
                    }
                }
                if let Some(key) = key.take() {
                    result.push((key, value));
                } else {
                    key = Some(value);
                }
            }
            _ => {}
        }
    }
    result
}

pub(super) fn roots() -> Vec<PathBuf> {
    if let Some(root) = std::env::var_os("BACKCORD_STEAM_DIR") {
        return vec![root.into()];
    }
    let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    if cfg!(target_os = "windows") {
        [
            std::env::var_os("ProgramFiles(x86)"),
            std::env::var_os("ProgramFiles"),
        ]
        .into_iter()
        .flatten()
        .map(|path| PathBuf::from(path).join("Steam"))
        .collect()
    } else if cfg!(target_os = "macos") {
        vec![home.join("Library/Application Support/Steam")]
    } else {
        vec![
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        ]
    }
}

impl Steam {
    /// The games installed now, unless they're those of `earlier`. Only a
    /// change has the catalogue read, for the games Discord knows by id, and
    /// only the manifests written since `known` are read.
    pub(super) fn load(
        roots: &[PathBuf],
        catalog: &Catalog,
        earlier: &Self,
        known: &mut Manifests,
    ) -> Option<Self> {
        let all_again = known.all_again();
        let mut libraries = Vec::new();
        for root in roots {
            libraries.push(root.clone());
            if let Some(vdf) = read_small(&root.join("steamapps/libraryfolders.vdf")) {
                for (key, value) in pairs(&vdf) {
                    if key == "path" {
                        libraries.push(value.into());
                    }
                }
            }
        }
        libraries = libraries
            .into_iter()
            .filter_map(|p| p.canonicalize().ok())
            .collect();
        libraries.sort();
        libraries.dedup();
        let mut manifests: Vec<Arc<Listed>> = Vec::new();
        // Those of files gone since are left behind.
        let mut files = HashMap::with_capacity(known.files.len());
        for library in libraries {
            let Ok(entries) = fs::read_dir(library.join("steamapps")) else {
                continue;
            };
            for file in entries.flatten().take(10_000) {
                let name = file.file_name();
                let name = name.to_string_lossy();
                let Some(id) = name
                    .strip_prefix("appmanifest_")
                    .and_then(|s| s.strip_suffix(".acf"))
                else {
                    continue;
                };
                let Some(id) = id.parse::<u64>().ok().filter(|&id| id != REDISTRIBUTABLES) else {
                    continue;
                };
                let path = file.path();
                // Taken before it's read: written meanwhile, it's read again.
                let stamp = stamp(&file);
                let kept = known
                    .files
                    .remove(&path)
                    .filter(|(at, _)| !all_again && Some(*at) == stamp);
                let (listed, lasts) = if let Some((_, listed)) = kept {
                    (listed, true)
                } else {
                    #[cfg(test)]
                    {
                        known.opened += 1;
                    }
                    let Some(read) = read_manifest(id, &library, &path) else {
                        continue;
                    };
                    read
                };
                manifests.extend(listed.clone());
                if let Some(stamp) = stamp.filter(|_| lasts) {
                    files.insert(path, (stamp, listed));
                }
            }
        }
        known.files = files;
        // If a library has nested installation directories, the most specific
        // matching installation wins; directories are still few and bounded.
        manifests.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.1.cmp(&b.1)));
        if manifests == earlier.manifests {
            return None;
        }
        let ids: HashSet<u64> = manifests.iter().map(|listed| listed.0).collect();
        let known = catalog.steam_games(&ids);
        let installed = manifests
            .iter()
            .map(|listed| {
                let (id, path, name) = &**listed;
                let game = known.get(id).cloned().unwrap_or_else(|| {
                    Arc::new(GameInfo {
                        id: None,
                        name: name.clone(),
                    })
                });
                (path.clone(), game)
            })
            .collect();
        Some(Self {
            manifests,
            installed,
        })
    }

    pub(super) fn matches(&self, path: &str) -> Option<Arc<GameInfo>> {
        let path = normalize(path, cfg!(target_os = "windows"));
        let path = if cfg!(target_os = "linux") {
            path.strip_prefix("Z:")
                .or_else(|| path.strip_prefix("z:"))
                .unwrap_or(&path)
        } else {
            &path
        };
        self.installed
            .iter()
            .find(|(root, _)| {
                path == root
                    || path
                        .strip_prefix(root)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .map(|(_, game)| game.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valve_paths_and_ignores_commented_entries() {
        assert_eq!(
            pairs(
                r#""libraryfolders" { "0" { "path" "C:\\Games\\Steam" } // "path" "wrong"
        "1" { "path" "/mnt/Games" } }"#
            ),
            vec![
                ("path".into(), "C:\\Games\\Steam".into()),
                ("path".into(), "/mnt/Games".into())
            ]
        );
    }

    #[test]
    fn steam_matches_only_inside_a_games_installation() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("steamapps")).unwrap();
        fs::write(
            dir.path().join("steamapps/appmanifest_42.acf"),
            r#""AppState" { "name" "Unknown Steam Game" "installdir" "Fixture" }"#,
        )
        .unwrap();
        for (id, name, directory) in [
            ("1493710", "Proton Experimental", "Proton"),
            (
                "1628350",
                "Steam Linux Runtime 3.0 (sniper)",
                "SteamLinuxRuntime_sniper",
            ),
        ] {
            fs::write(
                dir.path().join(format!("steamapps/appmanifest_{id}.acf")),
                format!(r#""AppState" {{ "name" "{name}" "installdir" "{directory}" }}"#),
            )
            .unwrap();
            let tool = dir.path().join("steamapps/common").join(directory);
            fs::create_dir_all(&tool).unwrap();
            fs::write(tool.join("toolmanifest.vdf"), r#""manifest" {}"#).unwrap();
        }
        fs::write(
            dir.path().join("steamapps/appmanifest_228980.acf"),
            r#""AppState" { "name" "Steamworks Common Redistributables" "installdir" "Steamworks Shared" }"#,
        )
        .unwrap();
        let mut known = Manifests::default();
        let mut load = |earlier: &Steam| {
            Steam::load(
                &[dir.path().into()],
                &Catalog::default(),
                earlier,
                &mut known,
            )
        };
        let steam = load(&Steam::default()).unwrap();
        assert!(
            load(&steam).is_none(),
            "nothing to do while the same games are installed"
        );
        assert_eq!(
            steam.installed.len(),
            1,
            "only the game, none of Steam's tools"
        );
        // Paths, not text: a join onto a canonicalised Windows path writes its
        // separators its own way, which a replacement over the text would miss.
        let common = dir
            .path()
            .canonicalize()
            .unwrap()
            .join("steamapps")
            .join("common");
        let path = common.join("Fixture").join("game");
        assert_eq!(
            &*steam.matches(&path.to_string_lossy()).unwrap().name,
            "Unknown Steam Game"
        );
        assert!(
            steam
                .matches(&common.join("FixtureOther").join("game").to_string_lossy())
                .is_none()
        );
        assert!(
            steam
                .matches(
                    &common
                        .join("Proton")
                        .join("files")
                        .join("bin")
                        .join("wine")
                        .to_string_lossy()
                )
                .is_none()
        );
    }

    /// Writes the manifest of game `id`, last changed `ago` seconds ago.
    fn manifest(library: &Path, id: u64, name: &str, directory: &str, ago: u64) {
        let path = library.join(format!("steamapps/appmanifest_{id}.acf"));
        fs::write(
            &path,
            format!(r#""AppState" {{ "name" "{name}" "installdir" "{directory}" }}"#),
        )
        .unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(ago))
            .unwrap();
    }

    /// A Steam folder of `games` games, each installed.
    fn library(games: u64) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for id in 1..=games {
            let folder = format!("Game{id}");
            fs::create_dir_all(dir.path().join("steamapps/common").join(&folder)).unwrap();
            manifest(dir.path(), id, &format!("Game {id}"), &folder, 60 + id);
        }
        dir
    }

    fn names(steam: &Steam) -> Vec<String> {
        let games = steam.manifests.iter().map(|listed| listed.2.to_string());
        let mut names: Vec<String> = games.collect();
        names.sort();
        names
    }

    #[test]
    fn only_manifests_written_since_are_read_again() {
        let dir = library(3);
        let mut known = Manifests::default();
        let mut steam = Steam::default();
        // How many files a look opens. What it finds is what reading every
        // manifest anew finds.
        let mut look = |steam: &mut Steam| {
            let roots = [dir.path().to_owned()];
            let before = known.opened;
            if let Some(found) = Steam::load(&roots, &Catalog::default(), steam, &mut known) {
                *steam = found;
            }
            let anew = Steam::load(
                &roots,
                &Catalog::default(),
                &Steam::default(),
                &mut Manifests::default(),
            );
            assert!(*steam == anew.unwrap_or_default());
            known.opened - before
        };
        assert_eq!(look(&mut steam), 3);
        assert_eq!(look(&mut steam), 0);
        assert_eq!(names(&steam), ["Game 1", "Game 2", "Game 3"]);
        // Renamed: it alone is read.
        manifest(dir.path(), 2, "Second", "Game2", 30);
        assert_eq!(look(&mut steam), 1);
        assert_eq!(names(&steam), ["Game 1", "Game 3", "Second"]);
        // Same size, only its date tells.
        manifest(dir.path(), 2, "2econd", "Game2", 20);
        assert_eq!(look(&mut steam), 1);
        assert_eq!(names(&steam), ["2econd", "Game 1", "Game 3"]);
        // Uninstalled.
        fs::remove_file(dir.path().join("steamapps/appmanifest_1.acf")).unwrap();
        assert_eq!(look(&mut steam), 0);
        assert_eq!(names(&steam), ["2econd", "Game 3"]);
        // One written just now, and one whose folder isn't there yet, are
        // read at each look.
        manifest(dir.path(), 1, "Game 1", "Game1", 0);
        manifest(dir.path(), 4, "Game 4", "Game4", 60);
        assert_eq!(look(&mut steam), 2);
        assert_eq!(look(&mut steam), 2);
        assert_eq!(names(&steam), ["2econd", "Game 1", "Game 3", "Game 4"]);
    }

    #[test]
    fn every_manifest_is_read_again_now_and_then() {
        let dir = library(2);
        let mut known = Manifests::default();
        for _ in 0..=ALL_AGAIN {
            Steam::load(
                &[dir.path().to_owned()],
                &Catalog::default(),
                &Steam::default(),
                &mut known,
            );
        }
        assert_eq!(known.opened, 4, "at the first look, and ten later");
    }

    /// A minute's look at the manifests of 100 games: every one read, as it
    /// was, and none, as nothing changed.
    #[test]
    #[ignore = "measures what a look at Steam's manifests costs; run it by name with --ignored --nocapture"]
    fn steam_look_cost() {
        let dir = library(100);
        let roots = [dir.path().to_owned()];
        let catalog = Catalog::default();
        let mut kept = Manifests::default();
        let steam = Steam::load(&roots, &catalog, &Steam::default(), &mut kept).unwrap();
        let mut times = [Vec::new(), Vec::new()];
        for _ in 0..50 {
            let started = std::time::Instant::now();
            assert!(Steam::load(&roots, &catalog, &steam, &mut Manifests::default()).is_none());
            times[0].push(started.elapsed());
            // Not the look that reads them all.
            kept.looks = 1;
            let started = std::time::Instant::now();
            assert!(Steam::load(&roots, &catalog, &steam, &mut kept).is_none());
            times[1].push(started.elapsed());
        }
        let [before, now] = times.map(|mut times| {
            times.sort();
            times[times.len() / 2]
        });
        eprintln!("a look at 100 Steam manifests (median): {before:?} before, {now:?} now");
    }
}
