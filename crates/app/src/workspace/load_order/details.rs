use super::{LoadOrder, Side, rules};
use crate::App;
use rimstack_core::base::locks::Shared;
use rimstack_core::base::sentence::Sentence;
use rimstack_core::mods::describe::{self, Trouble, TroubleKind};
use rimstack_core::mods::details::{self, Clash, Named, OwnRule, Slow};
use rimstack_core::mods::library::{Library, ModId};
use rimstack_core::mods::list::{Category, Mod};
use rimstack_core::mods::tree::folder_tree;
use rimstack_core::rimworld::loadfolders;
use rimstack_core::rimworld::paths::Source;
use rimstack_core::{say, say_n};
use serde::Serialize;

const MOST_PATCHES: usize = 200;

const FIRST_ERRORS: usize = 4;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FixSaid {
    pub action: &'static str,
    pub target: String,
    pub label: &'static str,
    pub page: Option<String>,
}

impl FixSaid {
    fn of(fix: &rimstack_core::mods::describe::Fix) -> Self {
        Self {
            action: fix.action(),
            target: fix.target(),
            label: fix.label(),
            page: fix.page(),
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProblemSaid {
    pub mod_id: Option<ModId>,
    #[serde(skip)]
    pub trust: bool,
    #[serde(skip)]
    kind: TroubleKind,
    pub name: String,
    pub error: bool,
    pub group: &'static str,
    pub words: Sentence,
    pub items: Vec<Sentence>,
    pub short: Sentence,
    pub fix: FixSaid,
    /// With `ignore`, what `App::ignore_problem` is given; empty when it cannot be ignored.
    pub package_id: String,
    pub ignore: String,
}

impl ProblemSaid {
    fn of(m: &Mod, trouble: &Trouble) -> Self {
        Self {
            mod_id: m.installed,
            trust: trouble.fix == rimstack_core::mods::describe::Fix::Trust,
            kind: trouble.kind,
            name: m.name.clone(),
            error: trouble.error,
            group: trouble.kind.heading(),
            words: trouble.words.clone(),
            items: trouble.items.clone(),
            short: trouble.short.clone(),
            fix: FixSaid::of(&trouble.fix),
            package_id: m.id.clone(),
            ignore: trouble.key.clone(),
        }
    }

    /// The problem as text to paste into a report: its mod with the package id, each item a
    /// "- " line.
    pub fn as_text(&self) -> String {
        let named = match (self.name.is_empty(), self.package_id.is_empty()) {
            (true, _) => String::new(),
            (false, true) => format!("{}: ", self.name),
            (false, false) => format!("{} [{}]: ", self.name, self.package_id),
        };
        let items = self
            .items
            .iter()
            .map(|item| format!("- {}", crate::words::put(item)));
        std::iter::once(named + &crate::words::put(&self.words))
            .chain(items)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl ProblemGroup {
    /// The heading with all of its problems; a list ends at a blank line, so the next mod is
    /// not read as part of its last item.
    pub fn as_text(&self) -> String {
        let each = self
            .lines
            .iter()
            .map(|problem| match problem.items.is_empty() {
                true => problem.as_text(),
                false => problem.as_text() + "\n",
            });
        let heading = crate::words::put(&Sentence::said(self.name, Vec::new()));
        let text = std::iter::once(heading)
            .chain(each)
            .collect::<Vec<_>>()
            .join("\n");
        text.trim().to_string()
    }
}

#[derive(Serialize, PartialEq)]
pub struct Detected {
    pub name: String,
    pub why: Sentence,
    pub code: bool,
    /// The rule as a `communityRules.json` entry, to send upstream; shown for `code`.
    pub community: String,
}

#[derive(Serialize, PartialEq)]
pub struct Branch {
    pub folder: String,
    pub files: usize,
}

#[derive(Serialize, Default, PartialEq)]
pub struct Files {
    pub tree: Vec<Branch>,
    pub assemblies: String,
}

#[derive(Serialize, PartialEq)]
pub struct Patched {
    pub method: Sentence,
    pub note: Sentence,
}

#[derive(Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub name: String,
    pub source: &'static str,
    pub workshop: bool,
    pub official: bool,
    pub contains: Sentence,
    pub path: String,
    /// A Git checkout: its repository's page is read off the window's thread, with its commits.
    pub git: bool,
    pub repository: String,
    pub folder: String,
    pub preview: Option<String>,
    /// Its `Mod_*` files of the game's Config.
    pub settings_files: Vec<String>,
    /// DDS textures RimStack made in its folder.
    pub dds_made: usize,
    pub author: String,
    pub package_id: String,
    pub version: String,
    pub game_versions: String,
    pub description: String,
    #[serde(skip)]
    pub description_blocks: Vec<rimstack_core::base::markup::Block>,
    pub url: String,
    pub load_time: String,
    pub unreadable: Option<Sentence>,
    pub tags: String,
    pub note: String,
    pub category_chosen: String,
    pub version_ok: bool,
    /// The commit its Git checkout is kept at; empty where it follows its updates.
    pub frozen: String,
    pub pinned: bool,
    pub problems_ignored: usize,
    pub made_for: Option<String>,
    pub replaced_by: Option<String>,
    pub replaced_by_id: Option<String>,
    pub replaced_by_versions: Option<String>,
    pub replaced_by_installed: bool,
    /// Every installed copy of its package id, this one included; empty for only one.
    pub copies: Vec<Copy>,
    pub updated: Option<u64>,
    pub megabytes: Option<f64>,
    pub requires: Vec<Named>,
    pub needed_by: Vec<Named>,
    /// This mod and the active ones needing it, directly or through another;
    /// empty when no active mod needs it.
    pub off_with: Vec<ModId>,
    /// What a mod holding only translations translates; its name with a note when that mod is
    /// not installed.
    pub translates: Option<Sentence>,
    pub load_folders: Vec<Sentence>,
    pub code: Sentence,
    pub sub: String,
    /// The swatch its row is painted with; empty for none.
    pub colour: String,
    pub patches: Vec<Patched>,
    pub category: Option<&'static str>,
    pub held: Sentence,
    pub problems: Vec<ProblemSaid>,
    pub your_rules: Vec<OwnRule>,
    pub detected: Vec<Detected>,
    pub loses_to: Vec<Clash>,
    pub wins_over: Vec<Clash>,
    pub conflict_marks: std::collections::BTreeMap<ModId, rimstack_core::mods::details::Mark>,
    pub defs_replaced_by: Vec<rimstack_core::mods::defs::DefClash>,
    pub defs_replaces: Vec<rimstack_core::mods::defs::DefClash>,
    /// The active mods it leaves wanting if it goes, each with why; empty for none.
    pub left_wanting: Vec<Named>,
    /// How many those are; `None` for none.
    pub without_it: Option<Sentence>,
    /// The mods not installed that its patches or defs are for; a note, not a problem.
    pub xml_leaves_out: Option<Sentence>,
    /// Removing it mid-save, judged on what it adds; only for a mod in the newest save.
    pub removal: Option<Sentence>,
    pub removal_harms: bool,
    pub loads_after: Vec<Named>,
    pub loads_before: Vec<Named>,
    pub required_above: usize,
    pub placement: Option<Sentence>,
    pub offer_trust: bool,
    pub can_bin: bool,
    pub group_choices: Vec<String>,
    pub workshop_page: Option<String>,
    pub steam_page: Option<String>,
}

/// One installed folder naming this mod's package id.
#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub mod_id: ModId,
    pub source: &'static str,
    pub folder: String,
    pub path: String,
    /// Its `modVersion`; empty when the About.xml names none.
    pub version: String,
    pub megabytes: Option<f64>,
    /// This is the copy the game reads for the load order.
    pub used: bool,
    /// Why the game reads this one; `None` while another is read.
    pub note: Option<Sentence>,
    /// The order entry naming this copy instead, offered as "Use this copy"; `None` while
    /// the game cannot be told.
    pub use_as: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotInstalled {
    pub(super) name: String,
    pub(super) take_off: Sentence,
    pub(super) package_id: String,
    pub(super) fixes: Vec<FixSaid>,
    pub(super) resubscribe: Vec<String>,
}

#[derive(Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Textures {
    pub count: usize,
    pub dds_made: usize,
    pub of_the_game: usize,
}

#[derive(Serialize, PartialEq)]
pub struct ProblemGroup {
    pub name: &'static str,
    /// `TroubleKind::key`.
    pub kind: &'static str,
    pub error: bool,
    /// Whether the mod list marks this kind too, or leaves it to the Problems panel.
    pub listed: bool,
    pub trusted: usize,
    pub shared: bool,
    pub lines: Vec<ProblemSaid>,
}

#[derive(Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub game_version: String,
    pub categories: Vec<&'static str>,
    pub troubles: Vec<ProblemSaid>,
    pub error_count: usize,
    pub first_errors: Vec<ProblemSaid>,
    pub more_errors: usize,
    pub to_get: Vec<ProblemSaid>,
    pub trouble_groups: Vec<ProblemGroup>,
    pub needed: Vec<String>,
    /// In the mod list: the kinds kept to the Problems panel are not counted.
    pub version_only: usize,
    pub other_warnings: usize,
    /// Game version warnings, the mod list's or not: what "Ignore all" sets aside.
    pub trustable: usize,
    /// Mods with a warning, the kinds kept to the Problems panel among them.
    pub warned: usize,
    pub slowest: Vec<Slow>,
    pub load_times: bool,
    pub load_times_how: Sentence,
    pub installed: usize,
    pub missing: usize,
    pub unreadable: usize,
    pub read_ms: u128,
    pub works_on: usize,
    pub trusted: Vec<Named>,
    pub community_mods: Option<usize>,
    pub community_time: Option<i64>,
    pub usage: Usage,
}

/// The lists' bytes on disk, for the summary's On disk card.
#[derive(Serialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub active: u64,
    pub inactive: u64,
    pub workshop: u64,
    pub local: u64,
    pub git: u64,
    /// Inactive mods no save, saved list or remembered order names.
    pub unplayed: u64,
}

impl LoadOrder {
    pub fn not_installed(&self, app: &App, side: Side, index: usize) -> Option<NotInstalled> {
        let m = self.list(side).mods().get(index)?;
        if m.installed.is_some() {
            return None;
        }
        let (name, fix) = describe::missing(&app.workshop_names(), &m.id);
        let resubscribe = match &fix {
            describe::Fix::Subscribe(workshop_id) => vec![workshop_id.clone()],
            _ => Vec::new(),
        };
        Some(NotInstalled {
            name,
            take_off: say!("Remove from list"),
            package_id: m.id.clone(),
            fixes: vec![FixSaid::of(&fix)],
            resubscribe,
        })
    }

    pub fn details(&mut self, app: &App, id: ModId) -> Details {
        let loaded = self.reading(app);
        let Ok((library, _)) = &*loaded else {
            return Details::default();
        };
        let Some(m) = library.get(id) else {
            return Details::default();
        };
        let workshop = m.source == Source::Workshop;
        let note = app.notes().reading().get(&m.note_key()).cloned();
        let note = note.unwrap_or_default();
        let replacements = app.replacements();
        let replaced = replacements.get(&m.folder).filter(|_| workshop);
        let steam_record = app.steam_record();
        let (times, sizes) = (&steam_record.times, &steam_record.sizes);
        let mut said = Details {
            workshop,
            official: m.source == Source::Official,
            name: m.display_name().to_string(),
            source: m.source_label(),
            contains: m.contains(),
            path: m.path.to_string_lossy().into_owned(),
            git: m.git,
            folder: m.folder.clone(),
            preview: m.preview.as_ref().map(|p| p.to_string_lossy().into_owned()),
            tags: note.tags.join(", "),
            colour: note.colour.clone(),
            version_ok: note.version_ok,
            frozen: note.frozen.clone(),
            pinned: note.pinned,
            problems_ignored: note.ignored.len(),
            replaced_by: replaced.map(|new| new.name.clone()),
            replaced_by_id: replaced.map(|new| new.workshop_id.clone()),
            replaced_by_versions: replaced.map(|new| new.versions.join(", ")),
            replaced_by_installed: replaced.is_some_and(|new| {
                library
                    .workshop_mods()
                    .contains_key(new.workshop_id.as_str())
            }),
            updated: times.get(&m.folder).copied().filter(|_| workshop),
            megabytes: sizes
                .get(&m.folder)
                .filter(|_| workshop)
                .map(|bytes| rimstack_core::base::sizes::megabytes(*bytes)),
            requires: details::required(library.requirements(m)),
            needed_by: details::needed_by(library.needed_by_active(m)),
            off_with: self.off_with(library, id),
            translates: library.translated(m).map(|(name, installed)| {
                if installed {
                    Sentence::from(name)
                } else {
                    say!("{} (not installed)", name)
                }
            }),
            load_folders: self.load_folders(library, m),
            code: Sentence::joined("\n", describe::code(&m.code.facts)),
            ..Details::default()
        };
        match &m.about {
            Ok(about) => {
                said.author = about.authors.join(", ");
                said.package_id = about.package_id.clone();
                said.version = about.mod_version.clone().unwrap_or_default();
                said.game_versions = about.supported_versions.join(", ");
                said.description = about.description.clone().unwrap_or_default();
                said.description_blocks = rimstack_core::base::markup::blocks(&said.description);
                said.url = about.url.clone().unwrap_or_default();
                said.load_time =
                    rimstack_core::rimworld::startup::in_words(&app.startup(), &about.package_id);
                said.made_for = details::made_for(&about.supported_versions, &library.game_version);
            }
            Err(reason) => said.unreadable = Some(reason.sentence().clone()),
        }
        said.left_wanting = self.left_wanting(app, library, &[id]);
        let wanting = said.left_wanting.len();
        said.without_it = (wanting > 0)
            .then(|| say_n!(wanting, "{} active mod needs it", "{} active mods need it"));
        if let Some(copies) = library.copies(id) {
            let active: Vec<String> = self.active.mods().iter().map(|x| x.id.clone()).collect();
            let read = library.in_use(&active);
            let entry = copies.all.iter().find_map(|at| read.get(at));
            said.copies = (copies.all.iter().copied())
                .filter_map(|at| {
                    let copy = library.get(at)?;
                    let used = read.contains_key(&at);
                    let written = library.written_for(at);
                    let note = read
                        .get(&at)
                        .and_then(|entry| library.loaded_why(at, entry))
                        .map(rimstack_core::mods::library::Loaded::words);
                    let version = copy
                        .about
                        .as_ref()
                        .ok()
                        .and_then(|about| about.mod_version.clone())
                        .unwrap_or_default();
                    let megabytes = sizes
                        .get(&copy.folder)
                        .filter(|_| copy.source == Source::Workshop)
                        .map(|bytes| *bytes as f64 / 1_048_576.0);
                    Some(Copy {
                        mod_id: at,
                        source: copy.source_label(),
                        folder: copy.folder.clone(),
                        path: copy.path.to_string_lossy().into_owned(),
                        version,
                        megabytes,
                        used,
                        note,
                        use_as: (!used && entry.is_some()).then_some(written).flatten(),
                    })
                })
                .collect();
        }
        let chosen = Category::from_kept(&note.category);
        said.category = chosen.or(library.category_of(id)).map(Category::label);
        said.sub = note.group().to_string();
        said.note = note.text;
        said.category_chosen = chosen.map_or("", Category::label).to_string();
        let listed = [&self.active, &self.inactive]
            .into_iter()
            .find_map(|list| Some((list, list.mods().iter().find(|x| x.installed == Some(id))?)));
        let beside = listed
            .map(|(list, x)| list.subs(x.category))
            .unwrap_or_default();
        let mut choices: Vec<String> = note.tags.iter().cloned().chain(beside).collect();
        choices.dedup();
        let mut seen = std::collections::HashSet::new();
        choices.retain(|tag| *tag != said.sub && seen.insert(tag.clone()));
        said.group_choices = choices;
        said.can_bin = m.source != Source::Official && self.active.position_of(id).is_none();
        said.settings_files = app.mod_settings_files(&m.folder);
        said.dds_made = app.texture_manifest().made_in(&m.path);
        // A local copy has the page of the item it names, of its subscribed twin, or of its
        // package id in the Workshop database.
        let item = match m.source {
            Source::Workshop => Some(m.folder.clone()),
            Source::Official => None,
            _ => rimstack_core::rimworld::about::published_file_id(&m.path)
                .or_else(|| {
                    // A local copy may name the same package id in another folder; its Workshop
                    // sibling answers which item.
                    let twin = library.copies(id)?.all.into_iter().find(|at| {
                        *at != id
                            && library
                                .get(*at)
                                .is_some_and(|c| c.source == Source::Workshop)
                    })?;
                    Some(library.get(twin)?.folder.clone())
                })
                .or_else(|| Some(app.workshop_names().get(&m.key()?)?.workshop_id.clone())),
        };
        if let Some(item) = item {
            said.workshop_page = Some(format!(
                "https://steamcommunity.com/sharedfiles/filedetails/?id={item}"
            ));
            said.steam_page = Some(format!("steam://url/CommunityFilePage/{item}"));
        }
        let others: Vec<(&str, &[rimstack_core::rimworld::code::Aim])> = self
            .active
            .mods()
            .iter()
            .filter_map(|other| other.installed.filter(|&i| i != id))
            .filter_map(|i| library.get(i))
            .map(|other| (other.display_name(), other.code.aims.as_slice()))
            .collect();
        let also = describe::also_patching(&m.code.aims, &others);
        said.patches = describe::aims(&m.code.aims, &also, MOST_PATCHES)
            .into_iter()
            .map(|(method, note)| Patched { method, note })
            .collect();
        if let Some(at) = self.active.position_of(id) {
            let listed = &self.active.mods()[at];
            said.category = Some(listed.filed.label());
            if !listed.held_by.is_empty() {
                said.held = listed.held_said();
            }
            let own = self.troubles.get(at).map(Vec::as_slice).unwrap_or_default();
            said.problems = own.iter().map(|t| ProblemSaid::of(listed, t)).collect();
            said.offer_trust = said.problems.iter().any(|t| t.trust);
            let found = rules::all_rules(app, &mut self.detected, library, self.active.mods());
            let near = details::neighbours(&found, at, self.active.mods());
            let required = |n: &Named| said.requires.iter().any(|r| r.name == n.name);
            let (above, others): (Vec<Named>, Vec<Named>) =
                near.after.into_iter().partition(required);
            said.required_above = above.len();
            said.loads_after = others;
            said.loads_before = near.before;
            said.your_rules = self.own_rules(app, library, at);
            said.detected = self.detected_about(app, library, at);
            let clashes = self.texture_conflicts(app, id);
            said.loses_to = clashes.loses;
            said.wins_over = clashes.wins;
            said.conflict_marks = clashes.marks;
            let defs = self.def_clashes(app, id);
            said.defs_replaced_by = defs.replaced_by;
            said.defs_replaces = defs.replaces;
            said.xml_leaves_out = app
                .conflicts()
                .reading()
                .as_ref()
                .and_then(|known| known.xml_found.get(&id))
                .and_then(rimstack_core::mods::xmlcheck::leaves_out);
            let save_ids = app.newest_save();
            let in_newest_save = m
                .key()
                .zip(save_ids.as_ref().as_ref())
                .is_some_and(|(key, ids)| ids.contains(&key));
            if in_newest_save
                && let Some(verdict) = app
                    .conflicts()
                    .reading()
                    .as_ref()
                    .and_then(|known| known.removal.get(&id))
            {
                said.removal = Some(verdict.said());
                said.removal_harms = verdict.harms();
            }
            said.placement = near.bottom.then(|| say!("Community rules place this mod near the end. Only mods that must load after it follow."));
        } else if let Some((_, listed)) = listed
            && let Some(lack) = describe::lacking(library, listed)
            && !note.ignored.contains(&lack.key)
        {
            said.problems = vec![ProblemSaid::of(listed, &lack)];
        }
        said
    }

    pub fn textures(app: &App, id: ModId) -> Textures {
        let loaded = app.library();
        let Some(m) = loaded.as_ref().as_ref().ok().and_then(|(l, _)| l.get(id)) else {
            return Textures::default();
        };
        Textures {
            count: app.texture_count(&m.path),
            dds_made: app.texture_manifest().made_in(&m.path),
            of_the_game: app.game_textures_replaced(id),
        }
    }

    pub fn files(app: &App, id: ModId) -> Files {
        let loaded = app.library();
        let Some(m) = loaded.as_ref().as_ref().ok().and_then(|(l, _)| l.get(id)) else {
            return Files::default();
        };
        Files {
            tree: folder_tree(&m.path)
                .into_iter()
                .map(|(folder, files)| Branch { folder, files })
                .collect(),
            assemblies: m.assemblies.join(", "),
        }
    }

    fn off_with(&self, library: &rimstack_core::mods::library::Library, id: ModId) -> Vec<ModId> {
        let mods = self.active.mods();
        let Some(at) = self.active.position_of(id) else {
            return Vec::new();
        };
        let mut off = vec![false; mods.len()];
        off[at] = true;
        let off = rimstack_core::mods::library::with_needing(&library.requires_within(mods), off);
        let ids: Vec<ModId> = (mods.iter().zip(off))
            .filter_map(|(m, off)| m.installed.filter(|_| off))
            .collect();
        match ids.len() {
            1 => Vec::new(),
            _ => ids,
        }
    }

    /// Relative to the mod; `(the mod's own folder)` for its root.
    fn load_folders(
        &self,
        library: &rimstack_core::mods::library::Library,
        m: &rimstack_core::mods::library::Installed,
    ) -> Vec<Sentence> {
        let active: std::collections::HashSet<String> = self
            .active
            .mods()
            .iter()
            .filter_map(|x| library.get(x.installed?)?.key())
            .collect();
        let found = loadfolders::folders(&m.path, &library.game_version, &|k| active.contains(k));
        found
            .iter()
            .map(|folder| match folder.strip_prefix(&m.path) {
                Ok(inside) if !inside.as_os_str().is_empty() => {
                    Sentence::Plain(inside.to_string_lossy().into_owned())
                }
                _ => say!("(mod folder)"),
            })
            .collect()
    }

    fn detected_about(
        &mut self,
        app: &App,
        library: &rimstack_core::mods::library::Library,
        at: usize,
    ) -> Vec<Detected> {
        let mods = self.active.mods();
        let found = self.detected.of(app, library, mods);
        found
            .iter()
            .filter(|d| d.then == at)
            .map(|d| Detected {
                name: mods[d.first].name.clone(),
                why: d.why.clone(),
                code: d.code,
                community: rimstack_core::mods::community::entry_for(
                    &mods[d.then].id,
                    &mods[d.first].id,
                    &mods[d.first].name,
                    &d.why.put(&rimstack_core::base::sentence::English),
                ),
            })
            .collect()
    }

    fn own_rules(
        &self,
        app: &App,
        library: &rimstack_core::mods::library::Library,
        at: usize,
    ) -> Vec<OwnRule> {
        let mods = self.active.mods();
        let yours = app.user_rules().reading();
        details::own_rules(&yours.rules(&library.abouts(mods)), at, mods)
    }

    fn texture_conflicts(&self, app: &App, id: ModId) -> details::Clashes {
        let known = app.conflicts().reading();
        let Some(known) = known.as_ref() else {
            return Default::default();
        };
        let listed = |id: ModId| {
            let at = self.active.position_of(id)?;
            Some((at, self.active.mods()[at].name.clone()))
        };
        details::clashes(&known.members, &known.overlaps, id, &listed)
    }

    fn def_clashes(&self, app: &App, id: ModId) -> rimstack_core::mods::defs::DefClashes {
        let known = app.conflicts().reading();
        let Some(known) = known.as_ref() else {
            return Default::default();
        };
        let listed = |id: ModId| {
            let at = self.active.position_of(id)?;
            Some((at, self.active.mods()[at].name.clone()))
        };
        rimstack_core::mods::defs::of_mod(&known.members, &known.def_collisions, id, &listed)
    }

    /// What taking the switched-off mods, still in the newest save, out of it would do; empty
    /// for nothing said. The keys are given, not read of the session: the caller may hold it.
    pub fn left_save(
        &self,
        app: &App,
        library: &rimstack_core::mods::library::Library,
        switched_off: &[String],
    ) -> Sentence {
        let save_ids = app.newest_save();
        let Some(save_ids) = save_ids.as_ref().as_ref() else {
            return Sentence::default();
        };
        let known = app.conflicts().reading();
        let Some(found) = known.as_ref() else {
            return Sentence::default();
        };
        let mut names = Vec::new();
        for id in switched_off {
            let key = rimstack_core::rimworld::id::split_steam(id).0;
            if !save_ids.contains(&key) {
                continue;
            }
            let Some((mod_id, m)) = library
                .ids()
                .find(|(_, m)| m.key().as_deref() == Some(key.as_str()))
            else {
                continue;
            };
            let Some(verdict) = found.removal.get(&mod_id) else {
                continue;
            };
            names.push((m.display_name().to_string(), verdict.harms()));
        }
        let (harms, safe): (Vec<_>, Vec<_>) = names.into_iter().partition(|(_, harms)| *harms);
        let named = |which: Vec<String>| {
            let list = which.join(", ");
            (!list.is_empty()).then_some(list)
        };
        Sentence::joined(
            " ",
            [
                named(harms.into_iter().map(|(name, _)| name).collect()).map(|list| {
                    say!(
                        "Taking {} out of the newest save is likely to damage it.",
                        list
                    )
                }),
                named(safe.into_iter().map(|(name, _)| name).collect())
                    .map(|list| say!("Taking {} out of it is likely safe.", list)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )
    }

    /// The active mods left wanting once the mods `gone` leave, active or not, in list order;
    /// each notes why.
    pub fn left_wanting(&self, app: &App, library: &Library, gone: &[ModId]) -> Vec<Named> {
        let mut mods: Vec<Mod> = self.active.mods().to_vec();
        let mut places = Vec::new();
        for &id in gone {
            if let Some(at) = self.active.position_of(id) {
                places.push(at);
            } else if let Some(row) =
                (self.inactive.mods().iter()).find(|m| m.installed == Some(id))
            {
                mods.push(row.clone());
                places.push(mods.len() - 1);
            }
        }
        if places.is_empty() {
            return Vec::new();
        }
        // A clone: the list with an inactive mod in it is not the one kept. Unread files are not
        // read now: an inactive mod's are read only for the newest save, and whatever builds on
        // them misses them already.
        let mut detected = self.detected.clone();
        let rules = if mods.len() == self.active.mods().len() {
            detected.of(app, library, &mods)
        } else {
            detected.reading(app, library, &mods, 0)
        };
        let requires = library.requires_within(&mods);
        rimstack_core::mods::removal::left_wanting(&places, &requires, &rules)
            .into_iter()
            .map(|wanting| Named {
                name: mods[wanting.at].name.clone(),
                note: Sentence::joined("; ", wanting.why),
                trouble: false,
                mod_id: mods[wanting.at].installed,
            })
            .collect()
    }

    /// "N active mods need it: …" for a confirmation before `gone` leave; empty for none.
    pub fn left_wanting_said(&self, app: &App, gone: &[ModId]) -> Sentence {
        let loaded = app.library();
        let Ok((library, _)) = &*loaded else {
            return Sentence::default();
        };
        let wanting = self.left_wanting(app, library, gone);
        let names: Vec<&str> = wanting.iter().map(|w| w.name.as_str()).collect();
        let names = names.join(", ");
        match (wanting.len(), gone.len()) {
            (0, _) => Sentence::default(),
            (n, 1) => say_n!(
                n,
                "{} active mod needs it: {}",
                "{} active mods need it: {}",
                names
            ),
            (n, _) => say_n!(
                n,
                "{} active mod needs them: {}",
                "{} active mods need them: {}",
                names
            ),
        }
    }

    pub fn overview(&self, app: &App) -> Overview {
        let loaded = self.reading(app);
        let Ok((library, took)) = &*loaded else {
            return Overview::default();
        };
        let mods = self.active.mods();
        let each = mods.iter().zip(&self.troubles);
        let said = |(m, own): (&Mod, &Vec<Trouble>)| -> Vec<ProblemSaid> {
            own.iter().map(|t| ProblemSaid::of(m, t)).collect()
        };
        let troubles: Vec<ProblemSaid> = each.clone().flat_map(said).collect();
        let to_get = each
            .clone()
            .flat_map(|(m, own)| {
                own.iter()
                    .filter(|t| t.fix.brings_a_mod())
                    .map(move |t| ProblemSaid::of(m, t))
            })
            .collect();
        let mut trouble_groups: Vec<ProblemGroup> =
            rimstack_core::base::grouped::by_key(each.flat_map(said), |t| t.kind)
                .into_iter()
                .map(|(kind, lines)| {
                    let trusted = lines.iter().filter(|t| t.trust).count();
                    let error = lines.first().is_some_and(|t| t.error);
                    ProblemGroup {
                        name: kind.heading(),
                        kind: kind.key(),
                        error,
                        listed: error || self.lists_kind(kind),
                        trusted,
                        shared: trusted > 1 && trusted == lines.len(),
                        lines,
                    }
                })
                .collect();
        trouble_groups.sort_by_key(|group| !group.error);
        let trusted = app
            .notes()
            .reading()
            .version_ok()
            .map(|key| {
                let found = library
                    .ids()
                    .find(|(_, m)| m.key().as_deref() == Some(key))
                    .map(|(id, _)| id);
                Named {
                    name: library.name_of(key).unwrap_or_else(|| key.to_string()),
                    note: match found {
                        Some(_) => Sentence::default(),
                        None => say!("not installed"),
                    },
                    trouble: false,
                    mod_id: found,
                }
            })
            .collect();
        let community = app.community();
        let tally = describe::tally(self.listed());
        let trustable = (self.troubles.iter().flatten())
            .filter(|t| t.fix == describe::Fix::Trust)
            .count();
        let warned = (self.troubles.iter())
            .filter(|own| own.iter().any(|t| !t.error))
            .count();
        let load_times = mods.iter().any(|m| m.load_micros.is_some());
        let errors = || troubles.iter().filter(|t| t.error);
        let (error_count, first_errors): (usize, Vec<ProblemSaid>) = (
            errors().count(),
            errors().take(FIRST_ERRORS).cloned().collect(),
        );
        Overview {
            game_version: library.game_version.clone(),
            categories: Category::ALL
                .into_iter()
                .filter(|c| *c != Category::Game)
                .map(Category::label)
                .collect(),
            troubles,
            error_count,
            more_errors: error_count - first_errors.len(),
            first_errors,
            to_get,
            trouble_groups,
            needed: tally.needed,
            version_only: tally.version_only,
            other_warnings: tally.other_warnings,
            warned,
            trustable,
            slowest: details::slowest(mods, 5),
            load_times,
            load_times_how: if load_times {
                Sentence::default()
            } else {
                say!(
                    "In Loading Progress, enable Track startup loading impact and Automatically save startup impact report. Then start RimWorld."
                )
            },
            installed: library.installed.len(),
            missing: library.missing,
            unreadable: library.unreadable,
            read_ms: took.as_millis(),
            works_on: app.works_on().len(),
            trusted,
            community_mods: (*community).as_ref().map(|c| c.len()),
            community_time: (*community).as_ref().and_then(|c| c.timestamp),
            usage: self.usage(app),
        }
    }

    pub fn usage(&self, app: &App) -> Usage {
        let bytes = app.folder_bytes();
        let played = app.played();
        let of = |m: &Mod| {
            m.installed
                .and_then(|i| bytes.get(&i))
                .copied()
                .unwrap_or(0)
        };
        let mut usage = Usage::default();
        for (side, mods) in [
            (Side::Active, self.active.mods()),
            (Side::Inactive, self.inactive.mods()),
        ] {
            for m in mods {
                let b = of(m);
                match side {
                    Side::Active => usage.active += b,
                    Side::Inactive => usage.inactive += b,
                }
                if m.workshop {
                    usage.workshop += b;
                } else if m.git {
                    usage.git += b;
                } else if m.local {
                    usage.local += b;
                }
                let key = rimstack_core::rimworld::id::split_steam(&m.id).0;
                if side == Side::Inactive && !played.contains(&key) {
                    usage.unplayed += b;
                }
            }
        }
        usage
    }
}
