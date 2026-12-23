//! What the last scan read of each mod's `About.xml` and `PublishedFileId.txt`, kept so the next
//! start reads again only files whose size or time changed. Any doubt reads afresh: no file, a
//! damaged one, another format, a file written too recently to be told apart. Code is kept by
//! `code_kept`.

use crate::base::error::Error;
use crate::rimworld::about::About;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

/// Raised whenever what is kept changes shape or meaning.
const FORMAT: u32 = 2;

/// A write this recent may be followed by another within the time's precision, unseen.
const SETTLED: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    size: u64,
    secs: u64,
    nanos: u32,
}

impl Stamp {
    /// `None` for a file not there, or written too recently to trust its time.
    pub fn of(file: &Path) -> Option<Self> {
        let meta = std::fs::metadata(file).ok()?;
        let modified = meta.modified().ok()?;
        let age = SystemTime::now().duration_since(modified);
        if age.is_ok_and(|age| age >= SETTLED) {
            let since = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
            return Some(Self {
                size: meta.len(),
                secs: since.as_secs(),
                nanos: since.subsec_nanos(),
            });
        }
        None
    }
}

/// What was read from `file`, stamped just before it was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Stamped<T> {
    file: String,
    stamp: Stamp,
    read: T,
}

impl<T: Clone> Stamped<T> {
    fn new(file: &Path, stamp: Option<Stamp>, read: &T) -> Option<Self> {
        Some(Self {
            file: file.to_str()?.to_string(),
            stamp: stamp?,
            read: read.clone(),
        })
    }

    fn fits(&self, file: &Path, stamp: Option<Stamp>) -> bool {
        Some(self.file.as_str()) == file.to_str() && Some(self.stamp) == stamp
    }
}

#[derive(Debug, Default)]
pub struct Tally {
    about: AtomicUsize,
    changed: AtomicBool,
}

impl Tally {
    /// About.xml files read and parsed.
    pub fn about(&self) -> usize {
        self.about.load(Ordering::Relaxed)
    }

    /// Something kept differs from what was kept before.
    pub fn changed(&self) -> bool {
        self.changed.load(Ordering::Relaxed)
    }

    fn change(&self) {
        self.changed.store(true, Ordering::Relaxed);
    }
}

/// One mod folder's files. A broken About.xml is not kept: it is read again each time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    about: Option<Stamped<About>>,
    named: Option<Stamped<Option<String>>>,
}

fn replace<T: PartialEq>(slot: &mut Option<T>, now: Option<T>, tally: &Tally) {
    if *slot != now {
        tally.change();
        *slot = now;
    }
}

impl Entry {
    /// `None` for a mod with no About.xml.
    pub fn about(
        &mut self,
        file: Option<&Path>,
        tally: &Tally,
        read: impl FnOnce(&Path) -> Result<About, Error>,
    ) -> Option<Result<About, Error>> {
        let Some(file) = file else {
            replace(&mut self.about, None, tally);
            return None;
        };
        let stamp = Stamp::of(file);
        if let Some(kept) = self.about.as_ref().filter(|k| k.fits(file, stamp)) {
            return Some(Ok(kept.read.clone()));
        }
        tally.about.fetch_add(1, Ordering::Relaxed);
        let about = read(file);
        let now = about
            .as_ref()
            .ok()
            .and_then(|a| Stamped::new(file, stamp, a));
        replace(&mut self.about, now, tally);
        Some(about)
    }

    /// What `About/PublishedFileId.txt` says; `None` without one.
    pub fn named(
        &mut self,
        file: Option<&Path>,
        tally: &Tally,
        read: impl FnOnce(&Path) -> Option<String>,
    ) -> Option<String> {
        let Some(file) = file else {
            replace(&mut self.named, None, tally);
            return None;
        };
        let stamp = Stamp::of(file);
        if let Some(kept) = self.named.as_ref().filter(|k| k.fits(file, stamp)) {
            return kept.read.clone();
        }
        let named = read(file);
        replace(&mut self.named, Stamped::new(file, stamp, &named), tally);
        named
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Remembered {
    format: u32,
    /// By mod folder.
    mods: HashMap<String, Entry>,
}

/// Nothing kept.
impl Default for Remembered {
    fn default() -> Self {
        Self {
            format: FORMAT,
            mods: HashMap::new(),
        }
    }
}

impl Remembered {
    /// Whole or not at all: anything amiss with the file reads every mod afresh.
    pub fn read(file: &Path) -> Self {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    crate::problem!("{}: {e}; mods read afresh", file.display());
                }
                return Self::default();
            }
        };
        // Its format first: another one need not fit `Self`.
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        let read = serde_json::from_slice::<Format>(&bytes).and_then(|of| match of.format {
            FORMAT => serde_json::from_slice(&bytes),
            _ => Ok(Self::default()),
        });
        read.unwrap_or_else(|e| {
            crate::problem!("{}: {e}; mods read afresh", file.display());
            Self::default()
        })
    }

    pub fn write(&self, file: &Path) -> Result<(), Error> {
        let json = serde_json::to_vec(self).map_err(|e| Error::file(file, e))?;
        crate::base::atomic_file::write(file, json)
    }

    pub fn take(&mut self, folder: &Path) -> Entry {
        let kept = folder.to_str().and_then(|key| self.mods.remove(key));
        kept.unwrap_or_default()
    }

    /// What to keep for the next start: these folders' entries. Folders not taken are gone.
    pub fn next<'a>(
        mut self,
        entries: impl IntoIterator<Item = (&'a Path, Entry)>,
        tally: &Tally,
    ) -> Self {
        if !self.mods.is_empty() {
            tally.change();
        }
        self.mods = (entries.into_iter())
            .filter_map(|(folder, entry)| Some((folder.to_str()?.to_string(), entry)))
            .collect();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::library::{CodeKept, Library};
    use crate::rimworld::paths::Paths;
    use std::fs;
    use std::path::PathBuf;

    /// Written a minute ago: older than `SETTLED`.
    fn put(file: &Path, contents: impl AsRef<[u8]>) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
        let earlier = SystemTime::now() - Duration::from_secs(60);
        let opened = fs::File::options().write(true).open(file).unwrap();
        opened.set_modified(earlier).unwrap();
    }

    fn about(id: &str, name: &str) -> String {
        format!("<ModMetaData><packageId>{id}</packageId><name>{name}</name></ModMetaData>")
    }

    /// A game's Core, a local mod and a Workshop mod.
    fn installed() -> (tempfile::TempDir, Paths, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        put(
            &root.join("game/Data/Core/About/About.xml"),
            about("Ludeon.RimWorld", "Core"),
        );
        put(
            &root.join("game/Mods/guns/About/About.xml"),
            about("Ann.Guns", "Guns"),
        );
        put(
            &root.join("shop/700/About/About.xml"),
            about("Ann.Hats", "Hats"),
        );
        put(&root.join("shop/700/About/PublishedFileId.txt"), "700\n");
        put(
            &root.join("config/Config/ModsConfig.xml"),
            "<ModsConfigData><activeMods><li>ludeon.rimworld</li></activeMods></ModsConfigData>",
        );
        let paths = Paths {
            game: Some(root.join("game")),
            config: Some(root.join("config")),
            workshop: Some(root.join("shop")),
            steam: false,
            full_game_version: None,
            game_version: Some("1.6".into()),
        };
        let kept = root.join("data/mods-read.json");
        (tmp, paths, kept)
    }

    /// What the files said, by mod folder in the library's order.
    type Read = Vec<(String, Result<About, Error>, Option<String>)>;

    fn read(library: &Library) -> Read {
        let each = library.installed.iter();
        each.map(|m| (m.folder.clone(), m.about.clone(), m.named.clone()))
            .collect()
    }

    fn loaded(paths: &Paths, kept: Option<&Path>) -> (Library, Tally) {
        let tally = Tally::default();
        (
            super::super::load_counted(paths, &CodeKept::default(), kept, &tally).unwrap(),
            tally,
        )
    }

    #[test]
    fn a_second_scan_reads_nothing_unchanged_and_finds_the_same() {
        let (_tmp, paths, kept) = installed();
        let fresh = loaded(&paths, None).0;
        let (first, tally) = loaded(&paths, Some(&kept));
        assert_eq!(tally.about(), 3);
        assert!(kept.is_file());
        let (again, tally) = loaded(&paths, Some(&kept));
        assert_eq!((tally.about(), tally.changed()), (0, false));
        assert_eq!(read(&again), read(&fresh));
        assert_eq!(read(&first), read(&fresh));
    }

    #[test]
    fn a_changed_file_is_read_again_and_only_it() {
        let (tmp, paths, kept) = installed();
        loaded(&paths, Some(&kept));
        put(
            &tmp.path().join("shop/700/About/About.xml"),
            about("Ann.Hats", "Hats Two"),
        );
        put(
            &tmp.path().join("shop/700/About/PublishedFileId.txt"),
            "701\n",
        );
        let (library, tally) = loaded(&paths, Some(&kept));
        assert_eq!(tally.about(), 1);
        let hats = library
            .installed
            .iter()
            .find(|m| m.folder == "700")
            .unwrap();
        assert_eq!(hats.display_name(), "Hats Two");
        let remembered = Remembered::read(&kept);
        let entry = remembered
            .mods
            .values()
            .find(|e| {
                e.named
                    .as_ref()
                    .is_some_and(|n| n.read.as_deref() == Some("701"))
            })
            .unwrap();
        assert!(
            entry
                .named
                .as_ref()
                .is_some_and(|n| n.file.ends_with("PublishedFileId.txt"))
        );
        assert_eq!(read(&library), read(&loaded(&paths, None).0));
    }

    #[test]
    fn a_file_just_written_is_never_taken_from_what_was_kept() {
        let (tmp, paths, kept) = installed();
        loaded(&paths, Some(&kept));
        // Same size, and a time the file system may not tell apart from the last.
        let file = tmp.path().join("shop/700/About/About.xml");
        fs::write(&file, about("Ann.Hats", "Hats 2")).unwrap();
        let (library, tally) = loaded(&paths, Some(&kept));
        assert_eq!(tally.about(), 1);
        let hats = library
            .installed
            .iter()
            .find(|m| m.folder == "700")
            .unwrap();
        assert_eq!(hats.display_name(), "Hats 2");
    }

    #[test]
    fn a_damaged_or_foreign_file_is_set_aside_whole() {
        let (_tmp, paths, kept) = installed();
        let fresh = read(&loaded(&paths, None).0);
        loaded(&paths, Some(&kept));
        let whole = fs::read_to_string(&kept).unwrap();
        let older = whole.replacen(&format!("\"format\":{FORMAT}"), "\"format\":0", 1);
        assert_ne!(older, whole);
        for damaged in ["", "{", "[1,2]", &whole[..whole.len() / 2], &older] {
            fs::write(&kept, damaged).unwrap();
            let (library, tally) = loaded(&paths, Some(&kept));
            assert_eq!(tally.about(), 3, "{damaged:.20}");
            assert_eq!(read(&library), fresh);
            assert_eq!(Remembered::read(&kept).mods.len(), 3, "written whole again");
        }
    }

    #[test]
    fn a_broken_about_is_read_each_time_and_a_gone_folder_is_forgotten() {
        let (tmp, paths, kept) = installed();
        put(
            &tmp.path().join("game/Mods/guns/About/About.xml"),
            "<ModMetaData><name>",
        );
        loaded(&paths, Some(&kept));
        let (library, tally) = loaded(&paths, Some(&kept));
        assert_eq!(tally.about(), 1);
        assert_eq!(library.unreadable, 1);
        fs::remove_dir_all(tmp.path().join("shop/700")).unwrap();
        loaded(&paths, Some(&kept));
        let remembered = Remembered::read(&kept);
        assert_eq!(remembered.mods.len(), 2);
    }
}
