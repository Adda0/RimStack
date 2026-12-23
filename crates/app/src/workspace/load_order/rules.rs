use crate::App;
use rimstack_core::base::locks::Shared;
use rimstack_core::kept::settings::Switch;
use rimstack_core::mods::describe::{self, Trouble};
use rimstack_core::mods::infer;
use rimstack_core::mods::library::{Library, ModId};
use rimstack_core::mods::list::Mod;
use rimstack_core::mods::ordering::{self, Sources};
use rimstack_core::mods::rules::Rule;
use rimstack_core::mods::sort;
use rimstack_core::mods::sort_reasons;
use rimstack_core::rimworld::{loadfolders, paths::Source};
use std::collections::{HashMap, HashSet};

type Kept = (Vec<Option<ModId>>, Vec<ModId>, Vec<infer::Inferred>);

#[derive(Default, Clone, PartialEq)]
pub struct Detected {
    kept: Option<Kept>,
}

/// More than this freezes the window.
const MOST_READ_NOW: usize = 3;

impl Detected {
    /// Empty until the active mods' files were first read.
    pub fn of(&mut self, app: &App, library: &Library, mods: &[Mod]) -> Vec<infer::Inferred> {
        self.reading(app, library, mods, MOST_READ_NOW)
    }

    /// `of`, reading at most `most` of the mods not yet read now; the others add nothing.
    pub fn reading(
        &mut self,
        app: &App,
        library: &Library,
        mods: &[Mod],
        most: usize,
    ) -> Vec<infer::Inferred> {
        let known = app.conflicts().reading();
        let Some(read) = known.as_ref() else {
            return Vec::new();
        };
        let list: Vec<Option<ModId>> = mods.iter().map(|m| m.installed).collect();
        if let Some((for_list, for_read, rules)) = &self.kept
            && *for_list == list
            && *for_read == read.members
        {
            return rules.clone();
        }
        let active: HashSet<String> = mods
            .iter()
            .filter_map(|m| library.get(m.installed?)?.key())
            .collect();
        let installed = |m: &Mod| m.installed.and_then(|i| library.get(i));
        let mut read_now: Vec<(usize, infer::Scanned)> = Vec::new();
        let mut left_unread = false;
        for (at, m) in mods.iter().enumerate() {
            let unread = m.installed.is_some_and(|i| !read.scanned.contains_key(&i));
            let Some(found) = installed(m).filter(|_| unread) else {
                continue;
            };
            if read_now.len() == most {
                left_unread = true;
                continue;
            }
            let loaded =
                loadfolders::folders(&found.path, &library.game_version, &|k| active.contains(k));
            read_now.push((at, infer::scan(&loaded, &library.game_assemblies)));
        }
        let nothing = infer::Scanned::default();
        let scanned: Vec<&infer::Scanned> = mods
            .iter()
            .enumerate()
            .map(|(at, m)| {
                let fresh = read_now
                    .iter()
                    .find(|(place, _)| *place == at)
                    .map(|(_, s)| s);
                let kept = m
                    .installed
                    .and_then(|i| Some(&read.scanned.get(&i)?.scanned));
                fresh.or(kept).unwrap_or(&nothing)
            })
            .collect();
        let names: Vec<String> = mods.iter().map(|m| m.name.clone()).collect();
        let official: Vec<bool> = mods
            .iter()
            .map(|m| installed(m).is_some_and(|i| i.source == Source::Official))
            .collect();
        let roots: Vec<std::path::PathBuf> = mods
            .iter()
            .map(|m| installed(m).map(|i| i.path.clone()).unwrap_or_default())
            .collect();
        let rules = infer::infer(&scanned, &names, &official, &roots);
        if read_now.is_empty() && !left_unread {
            self.kept = Some((list, read.members.clone(), rules.clone()));
        }
        rules
    }
}

fn with_sources<T>(
    app: &App,
    from_files: &[infer::Inferred],
    with: impl FnOnce(Sources) -> T,
) -> T {
    let yours = app.user_rules().reading();
    let community = app.community();
    let settings = app.settings();
    with(Sources {
        yours: &yours,
        community: (*community)
            .as_ref()
            .filter(|_| settings.switch(Switch::CommunityRules)),
        from_files,
        hints: settings.switch(Switch::FileHints),
    })
}

pub fn all_rules(app: &App, detected: &mut Detected, library: &Library, mods: &[Mod]) -> Vec<Rule> {
    let from_files = detected.of(app, library, mods);
    with_sources(app, &from_files, |sources| {
        ordering::all_rules(library, mods, sources)
    })
}

pub fn sorted_by_category(
    app: &App,
    detected: &mut Detected,
    library: &Library,
    mods: Vec<Mod>,
) -> (Vec<Mod>, sort::Sorted) {
    let from_files = detected.of(app, library, &mods);
    with_sources(app, &from_files, |sources| {
        ordering::sorted_by_category(library, mods, sources)
    })
}

/// Read once for both lists, so a mod is marked the same on either side.
pub struct Trust {
    off: bool,
    /// Yours and the community's.
    trusted: HashSet<String>,
    /// Yours alone: the community's word is not an ignored warning.
    excused: HashSet<String>,
}

impl Trust {
    pub fn read(app: &App, library: &Library) -> Self {
        let settings = app.settings();
        let off = !rimstack_core::mods::checks::version_warnings_shown(
            !settings.switch(Switch::VersionWarnings),
            settings.get("versionAsideFor"),
            &library.game_version,
        );
        let excused: HashSet<String> = app
            .notes()
            .reading()
            .version_ok()
            .map(String::from)
            .collect();
        let mut trusted = (*app.works_on()).clone();
        trusted.extend(excused.iter().cloned());
        Self {
            off,
            trusted,
            excused,
        }
    }

    fn versions<'a>(&'a self, of: &'a HashSet<String>) -> describe::Versions<'a> {
        match self.off {
            true => describe::Versions::Ignored,
            false => describe::Versions::CheckedBut(of),
        }
    }
}

pub fn outdated(library: &Library, mods: &[Mod], trust: &Trust) -> Vec<Option<String>> {
    describe::outdated(library, mods, trust.versions(&trust.trusted))
}

/// Whether each of `mods` is made for another game version, as `is:outdated` asks, which
/// holds with version warnings off too; `known` is what `outdated` found, empty then.
pub fn unfit(
    library: &Library,
    mods: &[Mod],
    trust: &Trust,
    known: &[Option<String>],
) -> Vec<bool> {
    if !trust.off {
        return known.iter().map(Option::is_some).collect();
    }
    let found = describe::outdated(
        library,
        mods,
        describe::Versions::CheckedBut(&trust.trusted),
    );
    found.iter().map(Option::is_some).collect()
}
/// The problem keys ignored for each mod, by folded package id.
pub fn ignored(app: &App) -> HashMap<String, HashSet<String>> {
    let notes = app.notes().reading();
    let ignored = notes
        .ignored()
        .map(|(id, keys)| (id.to_string(), keys.iter().cloned().collect()));
    ignored.collect()
}

pub fn troubles(
    app: &App,
    detected: &mut Detected,
    library: &Library,
    mods: &[Mod],
    trust: &Trust,
) -> (Vec<Vec<Trouble>>, Vec<bool>) {
    let ignored = ignored(app);
    let workshop = app.workshop_names();
    let replacements = app.replacements();
    let replaced = replacements
        .iter()
        .map(|(old, new)| (old.as_str(), new.workshop_id.as_str()))
        .collect();
    let mut found = describe::troubles(
        library,
        mods,
        trust.versions(&trust.trusted),
        &workshop,
        &replaced,
    );
    let removed = app.removed().reading();
    if let Some(gone) = removed.as_ref() {
        for (m, own) in mods.iter().zip(&mut found) {
            let folder = m.installed.and_then(|i| library.get(i));
            if folder.is_some_and(|i| gone.contains(&i.folder)) {
                own.push(Trouble {
                    error: false,
                    words: rimstack_core::say!(
                        "Removed from the Workshop or made private: Steam keeps no updates for it; keep a local copy"
                    ),
                    items: Vec::new(),
                    short: rimstack_core::say!("gone from the Workshop"),
                    fix: describe::Fix::None,
                    key: String::new(),
                    kind: describe::TroubleKind::GoneFromWorkshop,
                });
            }
        }
    }
    let known = app.conflicts().reading();
    if let Some(read) = known.as_ref() {
        for (m, own) in mods.iter().zip(&mut found) {
            let said = m
                .installed
                .and_then(|i| read.xml_found.get(&i))
                .map(rimstack_core::mods::xmlcheck::troubles)
                .unwrap_or_default();
            own.extend(said);
            let said = m
                .installed
                .and_then(|i| read.assemblies.get(&i))
                .map(rimstack_core::mods::assemblies::troubles)
                .unwrap_or_default();
            own.extend(said);
            let said = m
                .installed
                .and_then(|i| read.miscased.get(&i))
                .map(|miscased| rimstack_core::mods::casing::troubles(miscased.as_slice()))
                .unwrap_or_default();
            own.extend(said);
        }
    }
    for (own, duplicate) in found.iter_mut().zip(describe::duplicates(library, mods)) {
        own.extend(duplicate);
    }
    let ids = rimstack_core::mods::integrity::package_ids(&library.installed);
    for (m, own) in mods.iter().zip(&mut found) {
        let Some(installed) = m.installed.and_then(|i| library.get(i)) else {
            continue;
        };
        let files = [rimstack_core::mods::integrity::Files::kept(installed)];
        let said = rimstack_core::mods::integrity::troubles(&files, &ids);
        // A mod already told apart from its copies needs no second line about the shared id.
        let copied = own.iter().any(|t| t.key == "duplicate");
        own.extend(
            said.into_iter()
                .flatten()
                .filter(|t| t.key != "duplicate-id" || !copied),
        );
    }
    for (own, order) in found
        .iter_mut()
        .zip(order_troubles(app, detected, library, mods))
    {
        // The same broken rule warns once, with the single move as the fix.
        let keys: Vec<&str> = order.iter().map(|t| t.key.as_str()).collect();
        own.retain(|t| !keys.contains(&t.key.as_str()));
        own.extend(order);
    }
    describe::without_ignored(&mut found, mods, &ignored);
    let by_you = trust.versions(&trust.excused);
    (found, describe::version_ignored(library, mods, by_you))
}

/// Each active mod whose place breaks a load order rule, as RimWorld's Mods screen warns it:
/// "Should load after X, by its own rule." The strongest rule wins; hints only ever sort.
/// The fix puts the mod right next to the one its rule names, in a single undo step.
pub fn order_troubles(
    app: &App,
    detected: &mut Detected,
    library: &Library,
    mods: &[Mod],
) -> Vec<Vec<Trouble>> {
    let rules = all_rules(app, detected, library, mods);
    let names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
    (0..mods.len())
        .map(|at| {
            let Some((words, other, after)) = sort_reasons::broken_against(at, &rules, &names)
            else {
                return Vec::new();
            };
            let key = mods
                .get(other)
                .map(|m| {
                    let (base, _) = rimstack_core::rimworld::id::split_steam(&m.id);
                    format!("order:{}", rimstack_core::rimworld::id::fold(&base))
                })
                .unwrap_or_else(|| "order".to_string());
            vec![Trouble {
                error: false,
                words: rimstack_core::say!("Should load {}.", words.inside()),
                items: Vec::new(),
                short: rimstack_core::say!("Should load {}.", words.inside()),
                fix: describe::Fix::Move(other, after),
                key,
                kind: describe::TroubleKind::OutOfOrder,
            }]
        })
        .collect()
}
