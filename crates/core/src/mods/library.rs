use crate::base::aside;
use crate::base::error::Error;
use crate::base::sentence::Sentence;
use crate::base::translate::named;
use crate::base::versions::latest;
use crate::said;

use crate::mods::conflicts;
use crate::mods::list::{Category, Mod};
use crate::rimworld::about::{self, About};
use crate::rimworld::engine::Engine;
use crate::rimworld::gametextures;
use crate::rimworld::id;
use crate::rimworld::loadfolders;
use crate::rimworld::made;
use crate::rimworld::paths::{ModRoot, Paths, Source};
use crate::rimworld::sounds;
use crate::rimworld::workshop::is_id;
use rayon::prelude::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub use crate::mods::classify::Kinds;
use crate::mods::classify::{Standing, classify};
use crate::rimworld::code::Code;
use crate::rimworld::game::Game;
pub use mod_id::{MOST_MODS, ModId};

#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub path: PathBuf,
    pub source: Source,
    /// The Workshop id for Workshop mods.
    pub folder: String,
    pub about: Result<About, Error>,
    pub kinds: Kinds,
    /// The names of its DLLs, in lower case, sorted, whatever the game version.
    pub assemblies: Vec<String>,
    /// Empty until `load` reads it; `scan` alone leaves it so.
    pub code: Code,
    pub preview: Option<PathBuf>,
    pub git: bool,
    /// It names the Workshop item it is a copy of: a Workshop folder, or `PublishedFileId.txt`.
    pub published: bool,
    /// `About/PublishedFileId.txt` as written, when the mod has one; may not be a Workshop id.
    pub named: Option<String>,
    /// When its folder was made, in seconds since 1970: where the system records it.
    pub created: Option<u64>,
    /// A Workshop folder without an About.xml, as Steam can leave one it unsubscribed from.
    /// The game skips it.
    pub leftover: bool,
}

impl Installed {
    pub fn key(&self) -> Option<String> {
        self.about.as_ref().ok().map(|a| id::fold(&a.package_id))
    }

    /// What its tags, note and category are kept under: its package id, or its folder where it
    /// has none. No package id holds a colon.
    pub fn note_key(&self) -> String {
        self.key()
            .unwrap_or_else(|| format!("folder:{}", id::fold(&self.folder)))
    }

    pub fn source_label(&self) -> &'static str {
        match self.source {
            Source::Official => "Ludeon",
            Source::Local => "Local",
            Source::Workshop => "Workshop",
        }
    }

    pub fn contains(&self) -> Sentence {
        let k = self.kinds;
        let words = [
            (k.defs, named("defs")),
            (k.patches, named("patches")),
            (k.assemblies, named("code")),
            (k.textures, named("textures")),
            (k.languages, named("languages")),
        ]
        .iter()
        .filter(|(present, _)| *present)
        .map(|(_, word)| Sentence::named(word))
        .collect::<Vec<_>>();
        Sentence::listed(words)
    }

    /// The package id, as written, of what a mod holding only translations translates: a mod
    /// it depends on or loads after, else an expansion it names, else the game. RimSort reads
    /// Steam's Translation tag and the dependencies; the tag is not on disk, a lone Languages
    /// folder is.
    pub fn translates(&self, game_version: &str) -> Option<&str> {
        if !self.kinds.only_languages() {
            return None;
        }
        let about = self.about.as_ref().ok()?;
        let named = || {
            (about.dependencies.for_version(game_version).iter())
                .chain(about.load_after.for_version(game_version))
                .chain(&about.force_load_after)
                .map(String::as_str)
        };
        let official = |id: &str| id::fold(id).starts_with("ludeon.rimworld");
        let named_mod = named().find(|id| !official(id));
        Some(named_mod.or(named().next()).unwrap_or("Ludeon.RimWorld"))
    }

    pub fn display_name(&self) -> &str {
        match &self.about {
            Ok(About {
                name: Some(name), ..
            }) => name,
            // The game and its expansions carry no name; their folders do.
            Ok(a) if self.source != Source::Official => &a.package_id,
            _ => &self.folder,
        }
    }
}

/// At any depth, as a mod may keep its content where its `LoadFolders.xml` points,
/// such as `1.7/Base`; a content folder is not looked inside.
fn content_folders(mod_root: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut pending = vec![mod_root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            match name.as_str() {
                "defs" | "patches" | "assemblies" | "textures" | "languages" => {
                    found.push((name, entry.path()))
                }
                "about" | "source" | "sounds" | ".git" => {}
                _ => pending.push(entry.path()),
            }
        }
    }
    found
}

/// A `.git` folder holding a `HEAD`, or a pointer file naming one: Workshop mods often ship
/// only `.git/objects`, or a pointer to a folder on their author's machine.
fn is_checkout(mod_root: &Path) -> bool {
    let dot_git = mod_root.join(".git");
    let repository = match std::fs::read_to_string(&dot_git) {
        Ok(pointer) => match pointer.trim().strip_prefix("gitdir:") {
            Some(dir) => mod_root.join(dir.trim()),
            None => return false,
        },
        Err(_) => dot_git,
    };
    repository.join("HEAD").is_file()
}

fn kinds(mod_root: &Path) -> (Kinds, Vec<String>) {
    let mut found = Kinds::default();
    let mut dlls = BTreeSet::new();
    for (name, dir) in content_folders(mod_root) {
        match name.as_str() {
            "defs" => found.defs = true,
            "patches" => found.patches = true,
            "assemblies" => dlls.extend(
                loadfolders::dlls(&dir)
                    .iter()
                    .filter_map(|p| Some(p.file_stem()?.to_string_lossy().to_lowercase())),
            ),
            "languages" => found.languages = true,
            "languages" => found.languages = true,
            _ => found.textures = true,
        }
    }
    found.assemblies = !dlls.is_empty();
    (found, dlls.into_iter().collect())
}

fn created(path: &Path) -> Option<u64> {
    let made = std::fs::metadata(path).and_then(|m| m.created()).ok()?;
    let since = made.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_secs())
}

fn read_about(file: &Path) -> Result<About, Error> {
    std::fs::read(file)
        .map_err(|e| Error::file(file, e))
        .and_then(|bytes| about::parse(&bytes))
}

fn read_mod(path: PathBuf, source: Source, kept: &mut Entry, tally: &Tally) -> Installed {
    let about::Located {
        about: located,
        preview,
    } = about::located(&path);
    let leftover = located.is_none() && source == Source::Workshop;
    let about = kept.about(located.as_deref(), tally, read_about);
    let about = about.unwrap_or_else(|| Err(Error::format(said!("no About.xml"))));
    // The PublishedFileId.txt a local copy may carry is kept with the About.xml read.
    let named_file = about::published_file_id_file(&path);
    let named = kept.named(named_file.as_deref(), tally, about::published_file_id_in);
    let published = match source {
        Source::Official | Source::Workshop => true,
        Source::Local => named
            .as_deref()
            .is_some_and(crate::rimworld::workshop::is_id),
    };
    let (kinds, assemblies) = kinds(&path);
    Installed {
    folder: path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned(),
    kinds,
    assemblies,
    code: Code::default(),
    preview,
    git: is_checkout(&path),
    published,
    created: created(&path),
    leftover,
        named,
    about,
    source,
    path,
}
}

/// Sorted by source, then folder name.
pub fn scan(roots: &[ModRoot]) -> Vec<Installed> {
    let read = scan_kept(roots, &mut Remembered::fresh(""), &Tally::default());
    read.into_iter().map(|(m, _)| m).collect()
}

/// Files whose stamps match what `kept` holds are not read again.
fn scan_kept(roots: &[ModRoot], kept: &mut Remembered, tally: &Tally) -> Vec<(Installed, Entry)> {
    let folders: Vec<(PathBuf, Source, Entry)> = roots
        .iter()
        .flat_map(|root| {
            std::fs::read_dir(&root.path)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().is_dir() && aside::left_beside(&e.file_name()).is_none())
                .map(|e| {
                    // Steam names each item's folder by its id.
                    let by_hand = !e.file_name().to_str().is_some_and(is_id);
                    let source = match root.source {
                        Source::Workshop if by_hand => Source::Local,
                        source => source,
                    };
                    (e.path(), source)
                })
        })
        .map(|(path, source)| {
            let entry = kept.take(&path);
            (path, source, entry)
        })
        .collect();
    let mut mods: Vec<(Installed, Entry)> = folders
        .into_par_iter()
        .map(|(path, source, mut entry)| (read_mod(path, source, &mut entry, tally), entry))
        .collect();
    mods.sort_by(|(a, _), (b, _)| (a.source, &a.folder).cmp(&(b.source, &b.folder)));
    mods
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resolved<'a> {
    Found(&'a Installed),
    Missing(&'a str),
}

/// When several installed mods share an id, the official one wins, then local, then Workshop.
/// An id ending in `_steam` picks the Workshop copy.
pub fn resolve_active<'a>(active: &'a [String], mods: &'a [Installed]) -> Vec<Resolved<'a>> {
    let mut by_key: HashMap<String, Vec<&Installed>> = HashMap::new();
    for m in mods {
        if let Some(key) = m.key() {
            by_key.entry(key).or_default().push(m);
        }
    }
    active
        .iter()
        .map(|written| {
            let (key, steam) = id::split_steam(written);
            let copies = by_key.get(&key).map(Vec::as_slice).unwrap_or_default();
            let chosen = if steam {
                copies.iter().find(|m| m.source == Source::Workshop)
            } else {
                copies.iter().min_by_key(|m| m.source)
            };
            match chosen {
                Some(m) => Resolved::Found(m),
                // "x_steam" may also simply be a mod's real id.
                None => match by_key.get(&id::fold(written)).and_then(|c| c.first()) {
                    Some(m) => Resolved::Found(m),
                    None => Resolved::Missing(written),
                },
            }
        })
        .collect()
}

/// `game` is the game's folder: up to 1.6 its textures cannot be read, and none counts.
fn read_textures(mods: &mut [Installed], game: &Path, game_version: &str) {
    let of_game = gametextures::packed(game);
    if of_game.is_empty() {
        return;
    }
    mods.par_iter_mut()
        .filter(|m| m.kinds.textures && m.source != Source::Official)
        .for_each(|m| {
            let folders = loadfolders::every_folder(&m.path, game_version);
            let own = conflicts::files_with_hidden(&folders);
            let same = own.keys().filter(|name| of_game.contains_key(*name));
            m.kinds.retextured = Some(same.count())
                .filter(|same| same * 2 >= own.len())
                .unwrap_or_default();
        });
}

fn read_sounds(mods: &mut [Installed], game_version: &str) {
    mods.par_iter_mut()
        .filter(|m| m.source != Source::Official)
        .for_each(|m| {
            let folders = loadfolders::every_folder(&m.path, game_version);
            m.kinds.sounds = sounds::mostly(&folders);
        });
}

fn has_code(m: &Installed) -> bool {
    m.kinds.assemblies && m.source != Source::Official
}

/// Each mod's code, taking what `kept` holds for dlls whose stamps did not change. `game` is
/// read only when some mod's code is; without it no code is read.
fn read_code_kept(
    mods: &mut [(Installed, Entry)],
    game: &(impl std::ops::Deref<Target = Option<Game>> + Sync),
    keep: bool,
    game_version: &str,
    tally: &Tally,
) {
    mods.par_iter_mut().for_each(|(m, entry)| {
        if !has_code(m) {
            entry.forget_code(tally);
            return;
        }
        let dlls = crate::rimworld::code::dlls(&m.path, game_version);
        let stamped = keep.then(|| remembered::stamps(&dlls)).flatten();
        if let Some(code) = entry.kept_code(stamped.as_deref()) {
            m.code = code.clone();
            return;
        }
        match &**game {
            Some(game) => {
                m.code = crate::rimworld::code::read(&m.path, game_version, game);
                entry.keep_code(stamped, &m.code, tally);
            }
            None => entry.forget_code(tally),
        }
    });
    // The texture and sound patches a mod makes are judged on its code, cached or read now.
    mods.par_iter_mut().for_each(|(m, _)| {
        let Some(game) = &**game else { return };
        if m.source != Source::Official && m.code.facts.types == 0 {
            let may_load = loadfolders::every_folder(&m.path, game_version);
            m.kinds.made = made::read(&may_load, game);
        }
    });
}

fn before_game(mods: &[Installed], game_version: &str) -> std::collections::HashSet<String> {
    let official = |m: &&Installed| m.source == Source::Official;
    let mut ahead: std::collections::HashSet<String> = mods
        .iter()
        .filter(official)
        .filter_map(Installed::key)
        .collect();
    let game: std::collections::HashSet<String> = ahead.clone();
    loop {
        let more: Vec<String> = mods
            .iter()
            .filter_map(|m| Some((m.key()?, m.about.as_ref().ok()?)))
            .filter(|(key, _)| !ahead.contains(key))
            .filter(|(_, about)| {
                let asks = about.load_before.for_version(game_version);
                let asks = asks.iter().chain(&about.force_load_before);
                asks.into_iter().any(|id| ahead.contains(&id::fold(id)))
            })
            .map(|(key, _)| key)
            .collect();
        if more.is_empty() {
            break;
        }
        ahead.extend(more);
    }
    ahead.retain(|key| !game.contains(key));
    ahead
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Library {
    pub installed: Vec<Installed>,
    reading: u32,
    pub game_version: String,
    pub active: Vec<Mod>,
    pub inactive: Vec<Mod>,
    pub missing: usize,
    pub unreadable: usize,
    names: HashMap<String, String>,
    pub categories: Vec<Category>,
    /// What each would be filed under if no mod needed it.
    unneeded: Vec<Category>,
    pub game_assemblies: HashSet<String>,
}

impl Library {
    pub fn engine(&self) -> Engine {
        Engine::of(&self.game_version)
    }

    pub fn get(&self, id: ModId) -> Option<&Installed> {
        let ours = id.reading() == self.reading;
        ours.then(|| self.installed.get(id.index())).flatten()
    }

    pub fn category_of(&self, id: ModId) -> Option<Category> {
        let ours = id.reading() == self.reading;
        ours.then(|| self.categories.get(id.index()).copied())
            .flatten()
    }

    /// Its category by what it holds, whatever mods need it.
    pub fn category_unneeded(&self, id: ModId) -> Option<Category> {
        let ours = id.reading() == self.reading;
        ours.then(|| self.unneeded.get(id.index()).copied())
            .flatten()
    }

    fn id_at(&self, index: usize) -> ModId {
        ModId::new(self.reading, index)
    }

    pub fn ids(&self) -> impl Iterator<Item = (ModId, &Installed)> {
        let ids = (0..self.installed.len()).map(|index| self.id_at(index));
        ids.zip(&self.installed)
    }

    pub fn name_of(&self, key: &str) -> Option<String> {
        self.names.get(key).cloned()
    }

    pub fn abouts(&self, mods: &[Mod]) -> Vec<Option<&About>> {
        mods.iter()
            .map(|m| self.get(m.installed?)?.about.as_ref().ok())
            .collect()
    }

    /// Name, or the id when not installed.
    pub fn requirements(&self, m: &Installed) -> Vec<(String, bool)> {
        let Ok(about) = &m.about else {
            return Vec::new();
        };
        about
            .dependencies
            .for_version(&self.game_version)
            .iter()
            .map(|dep| self.named(dep))
            .collect()
    }

    /// What `m` translates, named as `requirements` names.
    pub fn translated(&self, m: &Installed) -> Option<(String, bool)> {
        m.translates(&self.game_version).map(|id| self.named(id))
    }

    fn named(&self, package_id: &str) -> (String, bool) {
        let key = id::fold(package_id);
        match self
            .installed
            .iter()
            .find(|x| x.key().as_deref() == Some(&key))
        {
            Some(found) => (found.display_name().to_string(), true),
            None => (package_id.to_string(), false),
        }
    }

    /// The installed mods requiring `m` on this game version: name and library id.
    pub fn needed_by(&self, m: &Installed) -> Vec<(String, ModId)> {
        let Some(key) = m.key() else {
            return Vec::new();
        };
        let needs = |about: &About| {
            let deps = about.dependencies.for_version(&self.game_version);
            deps.iter()
                .any(|dep| id::fold(&id::split_steam(dep).0) == key)
        };
        self.ids()
            .filter(|(_, other)| other.about.as_ref().is_ok_and(needs))
            .map(|(at, other)| (other.display_name().to_string(), at))
            .collect()
    }

    /// The active mods requiring `m` on this game version: name and library id.
    pub fn needed_by_active(&self, m: &Installed) -> Vec<(String, ModId)> {
        let mine = self
            .ids()
            .find(|(_, other)| std::ptr::eq(*other, m))
            .map(|(at, _)| at);
        let active = |at: ModId| self.active.iter().any(|m| m.installed == Some(at));
        self.needed_by(m)
            .into_iter()
            .filter(|(_, at)| Some(*at) != mine && active(*at))
            .collect()
    }

    /// For each of `mods`, the places in `mods` of the ones it requires on this game version.
    pub fn requires_within(&self, mods: &[Mod]) -> Vec<Vec<usize>> {
        let abouts = self.abouts(mods);
        let position = crate::mods::rules::positions(&abouts);
        let place = |dep: &String| position.get(&id::split_steam(dep).0).copied();
        abouts
            .iter()
            .map(|about| match about {
                Some(a) => (a.dependencies.for_version(&self.game_version).iter())
                    .filter_map(place)
                    .collect(),
                None => Vec::new(),
            })
            .collect()
    }
}

/// `off` grown by every mod needing one in it, directly or through another;
/// `requires` as [`Library::requires_within`] gives it. Places past `off` are left out.
pub fn with_needing(requires: &[Vec<usize>], mut off: Vec<bool>) -> Vec<bool> {
    let needing = needing(requires, off.len());
    let mut todo: Vec<usize> = (0..off.len()).filter(|at| off[*at]).collect();
    while let Some(at) = todo.pop() {
        for &by in &needing[at] {
            if !off[by] {
                off[by] = true;
                todo.push(by);
            }
        }
    }
    off
}

/// For each of the first `count` mods, those of them that need it directly.
pub fn needing(requires: &[Vec<usize>], count: usize) -> Vec<Vec<usize>> {
    let mut needing = vec![Vec::new(); count];
    for (at, needs) in requires.iter().enumerate().take(count) {
        for &need in needs {
            if let Some(by) = needing.get_mut(need) {
                by.push(at);
            }
        }
    }
    needing
}

fn patched(aim: &crate::rimworld::code::Aim) -> String {
    format!("{}.{}", aim.target, aim.method).to_lowercase()
}

/// Folded package ids of the official DLCs it depends on, for any game version, sorted.
fn official_dlcs(about: Option<&About>) -> Vec<String> {
    let Some(about) = about else {
        return Vec::new();
    };
    let deps = &about.dependencies;
    let mut dlcs: Vec<String> = (deps.base.iter())
        .chain(deps.by_version.values().flatten())
        .map(|dep| id::fold(&id::split_steam(dep).0))
        .filter(|folded| crate::rimworld::official::dlc_name(folded).is_some())
        .collect();
    dlcs.sort();
    dlcs.dedup();
    dlcs
}

fn row(m: &Installed, id: String, category: Category, installed: ModId, game_version: &str) -> Mod {
    let about = m.about.as_ref().ok();
    Mod {
        id,
        tags: Vec::new(),
        local: m.source == Source::Local,
        workshop: m.source == Source::Workshop,
        git: m.git,
        leftover: m.leftover,
        code: m.kinds.assemblies,
        patched: m.code.aims.iter().map(patched).collect(),
        sub: String::new(),
        colour: String::new(),
        load_micros: None,
        updated: None,
        size: None,
        downloaded: m.created.filter(|_| m.source != Source::Official),
        activated: None,
        filed: category,
        chosen: false,
        held_by: String::new(),
        pinned: false,
        translation: m.translates(game_version).is_some(),
        needs_dlcs: official_dlcs(about),
        name: m.display_name().to_string(),
        author: about.map(|a| a.authors.join(", ")).unwrap_or_default(),
        version: about
            .and_then(|a| a.mod_version.clone())
            .unwrap_or_default(),
        latest_game: about
            .and_then(|a| latest(&a.supported_versions))
            .unwrap_or_default()
            .to_string(),
        category,
        installed: Some(installed),
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arranged {
    pub active: Vec<Mod>,
    pub inactive: Vec<Mod>,
    /// Ids with no installed mod stay in `active` as placeholders.
    pub missing: usize,
}

impl Library {
    pub fn find(&self, text: &str, most: usize) -> Vec<ModId> {
        let text = text.trim().to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(bool, usize, String, ModId)> = Vec::new();
        for (i, m) in self.ids() {
            let name = m.display_name().to_lowercase();
            let by_id = m.key().is_some_and(|key| key.contains(&text));
            if words.iter().all(|w| name.contains(w)) || by_id {
                found.push((!name.starts_with(&text), name.chars().count(), name, i));
            }
        }
        found.sort();
        found.into_iter().take(most).map(|f| f.3).collect()
    }

    /// Every installed mod but the leftovers.
    pub fn loadable(&self) -> impl Iterator<Item = (ModId, &Installed)> {
        self.ids().filter(|(_, m)| !m.leftover)
    }

    pub fn workshop_mods(&self) -> HashMap<&str, ModId> {
        self.loadable()
            .filter(|(_, m)| m.source == Source::Workshop)
            .map(|(i, m)| (m.folder.as_str(), i))
            .collect()
    }

    pub fn active_ids(&self, ids: &[String]) -> std::collections::HashSet<ModId> {
        let index_of = self.index_of();
        resolve_active(ids, &self.installed)
            .into_iter()
            .filter_map(|entry| match entry {
                Resolved::Found(m) => Some(self.id_at(index_of[m.path.as_path()])),
                Resolved::Missing(_) => None,
            })
            .collect()
    }

    fn index_of(&self) -> HashMap<&Path, usize> {
        let indexed = self.installed.iter().enumerate();
        indexed.map(|(i, m)| (m.path.as_path(), i)).collect()
    }

    pub fn arrange(&self, ids: &[String]) -> Arranged {
        let index_of = self.index_of();
        let mut arranged = Arranged::default();
        let mut is_active = vec![false; self.installed.len()];
        for (written, entry) in ids.iter().zip(resolve_active(ids, &self.installed)) {
            match entry {
                Resolved::Found(m) => {
                    let i = index_of[m.path.as_path()];
                    is_active[i] = true;
                    arranged.active.push(row(
                        m,
                        written.clone(),
                        self.categories[i],
                        self.id_at(i),
                        &self.game_version,
                    ));
                }
                Resolved::Missing(written) => {
                    arranged.missing += 1;
                    arranged.active.push(Mod {
                        id: written.to_string(),
                        tags: Vec::new(),
                        local: false,
                        workshop: false,
                        git: false,
                        leftover: false,
                        code: false,
                        patched: Default::default(),
                        sub: String::new(),
                        colour: String::new(),
                        load_micros: None,
                        updated: None,
                        size: None,
                        downloaded: None,
                        activated: None,
                        filed: Category::Content,
                        chosen: false,
                        held_by: String::new(),
                        pinned: false,
                        needs_dlcs: Vec::new(),
                        translation: false,
                        name: written.to_string(),
                        author: String::new(),
                        version: String::new(),
                        latest_game: String::new(),
                        category: Category::Content,
                        installed: None,
                    });
                }
            }
        }
        let elsewhere = self.keys_outside_workshop();
        for (i, m) in self.installed.iter().enumerate() {
            // The game lets only one of the two be active.
            if !is_active[i] {
                arranged.inactive.push(row(
                    m,
                    self.written_id(i, &elsewhere),
                    self.categories[i],
                    self.id_at(i),
                    &self.game_version,
                ));
            }
        }
        arranged
            .inactive
            .sort_by_cached_key(|m| (m.category, m.name.to_lowercase()));
        arranged
    }

    fn keys_outside_workshop(&self) -> HashSet<String> {
        let outside = self
            .installed
            .iter()
            .filter(|m| m.source != Source::Workshop);
        outside.filter_map(Installed::key).collect()
    }

    /// Its package id, with `_steam` for a Workshop copy of a mod also installed elsewhere.
    /// Empty for a folder that cannot be read as a mod.
    /// `elsewhere`: `keys_outside_workshop`.
    fn written_id(&self, i: usize, elsewhere: &HashSet<String>) -> String {
        let m = &self.installed[i];
        let Some(key) = m.key() else {
            return String::new();
        };
        if m.source == Source::Workshop && elsewhere.contains(&key) {
            format!("{key}_steam")
        } else {
            key
        }
    }
}

pub fn build(mods: Vec<Installed>, active: &[String], game_version: &str) -> Library {
    let mut dependents: HashMap<String, usize> = HashMap::new();
    for about in mods.iter().filter_map(|m| m.about.as_ref().ok()) {
        for dep in about.dependencies.for_version(game_version) {
            *dependents.entry(id::fold(dep)).or_default() += 1;
        }
    }
    let ahead = before_game(&mods, game_version);
    let official: HashSet<String> = mods
        .iter()
        .filter(|m| m.source == Source::Official)
        .filter_map(Installed::key)
        .collect();
    let standing = |m: &Installed| {
        let key = m.key();
        let translates_another = m.about.as_ref().is_ok_and(|about| {
            let mut named = about
                .dependencies
                .for_version(game_version)
                .iter()
                .chain(about.load_after.for_version(game_version));
            named.any(|dep| {
                let dep = id::fold(dep);
                key.as_ref() != Some(&dep) && !official.contains(&dep)
            })
        });
        Standing {
            official: m.source == Source::Official,
            before_game: key.as_ref().is_some_and(|k| ahead.contains(k)),
            dependents: key.and_then(|k| dependents.get(&k).copied()).unwrap_or(0),
            translates_another,
        }
    };
    let category = |m: &Installed| classify(m.kinds, &m.code.facts, standing(m));
    let unneeded = |m: &Installed| {
        let standing = Standing {
            dependents: 0,
            ..standing(m)
        };
        classify(m.kinds, &m.code.facts, standing)
    };
    if mods.len() > MOST_MODS {
        crate::problem!(
            "{} mods: past {MOST_MODS} the window cannot name them",
            mods.len()
        );
    }
    let mut library = Library {
        reading: mod_id::next_reading(),
        game_version: game_version.to_string(),
        categories: mods.iter().map(category).collect(),
        unneeded: mods.iter().map(unneeded).collect(),
        unreadable: mods.iter().filter(|m| m.about.is_err()).count(),
        ..Library::default()
    };
    for m in &mods {
        if let Some(key) = m.key() {
            let name = || m.display_name().to_string();
            library.names.entry(key).or_insert_with(name);
        }
    }
    library.installed = mods;
    let arranged = library.arrange(active);
    library.active = arranged.active;
    library.inactive = arranged.inactive;
    library.missing = arranged.missing;
    library
}

/// `kept`: the file that keeps what this scan read for the next; `None` reads everything.
pub fn load(paths: &Paths, kept: Option<&Path>) -> Result<Library, Error> {
    load_counted(paths, kept, &Tally::default())
}

pub(crate) fn load_counted(
    paths: &Paths,
    kept: Option<&Path>,
    tally: &Tally,) -> Result<Library, Error> {
    let roots = paths.roots();
    if roots.is_empty() {
        return Err(Error::refused(said!(
            "RimWorld was not found. Set RIMSTACK_GAME to its folder."
        )));
    }
    let config = paths.mods_config().ok_or_else(|| {
        Error::refused(said!(
            "RimWorld settings folder not found. Set RIMSTACK_CONFIG to the folder path."
        ))
    })?;
    let active = crate::rimworld::modsconfig::read(&config)?.active;
    let version = paths.game_version.as_deref().unwrap_or_default();
    let mut remembered = match kept {
        Some(file) => Remembered::read(file, version),
        None => Remembered::fresh(version),
    };
    let game_dll = paths.game.as_deref().and_then(Game::locate);
    let find_game = || paths.game.as_deref().and_then(Game::find);
    let same_game = remembered.same_game(game_dll.as_deref(), tally);
    let keep = kept.is_some() && remembered.game_known();
    // Another game reads every mod's code: its own is read beside the scan.
    let (mut mods, found) = match same_game {
        true => (scan_kept(&roots, &mut remembered, tally), None),
        false => {
            let (mods, found) =
                rayon::join(|| scan_kept(&roots, &mut remembered, tally), find_game);
            (mods, Some(found))
        }
    };
    let game = LazyLock::new(|| found.unwrap_or_else(find_game));
    read_code_kept(&mut mods, &game, keep, version, tally);
    if let Some(file) = kept {
        crate::note!(
            "mods_read about={} code={} of {}",
            tally.about(),
            tally.code(),
            mods.len()
        );
        let entries = mods
            .iter_mut()
            .map(|(m, e)| (m.path.as_path(), std::mem::take(e)));
        let remembered = remembered.next(entries, tally);
        if tally.changed()
            && let Err(problem) = remembered.write(file)
        {
            crate::problem!("{problem}");
        }
    }
    let mods = mods.into_iter().map(|(m, _)| m).collect();
    read_sounds(&mut mods, version);
    if let Some(folder) = &paths.game {
        read_textures(&mut mods, folder, version);
    }
    let mut library = build(mods, &active, version);
    library.game_assemblies = game.as_ref().map(|g| g.ships().clone()).unwrap_or_default();
    Ok(library)
}

pub mod remembered;
use remembered::{Entry, Remembered, Tally};

mod copies;
mod mod_id;
pub use copies::{Copies, Loaded};
#[cfg(test)]
mod real;
#[cfg(test)]
mod tests;
