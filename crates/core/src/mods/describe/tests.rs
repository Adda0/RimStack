use super::*;

#[test]
fn a_search_fix_has_its_workshop_page_and_its_text_is_encoded() {
    let page = Fix::Search("Ann.Big Roads&co".into()).page().unwrap();
    assert!(page.ends_with("searchtext=Ann.Big%20Roads%26co"));
    assert!(page.contains("appid=294100"));
    assert_eq!(Fix::Trust.page(), None);
    assert_eq!(Fix::Subscribe("1".into()).page(), None);
}

#[test]
fn a_mod_is_warned_for_its_version_when_one_of_its_problems_is_trusted_away() {
    let trouble = |fix| Trouble {
        error: false,
        words: Sentence::default(),
        short: Sentence::default(),
        fix,
        key: String::new(),
        kind: TroubleKind::GameVersion,
        items: Vec::new(),
    };
    assert!(warned_for_version(&[
        trouble(Fix::None),
        trouble(Fix::Trust)
    ]));
    assert!(!warned_for_version(&[trouble(Fix::Search("a".into()))]));
    assert!(!warned_for_version(&[]));
}
use crate::mods::library::{build, scan};
use crate::rimworld::paths::ModRoot;
use std::fs;

fn two_mods() -> (tempfile::TempDir, Library) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Mods");
    let abouts = [
        (
            "old",
            "<ModMetaData><packageId>a.old</packageId><name>Old</name><supportedVersions><li>1.5</li></supportedVersions><modDependencies><li><packageId>gone.lib</packageId></li></modDependencies></ModMetaData>",
        ),
        (
            "fine",
            "<ModMetaData><packageId>a.fine</packageId><name>Fine</name><supportedVersions><li>1.6</li></supportedVersions></ModMetaData>",
        ),
    ];
    for (folder, about) in abouts {
        fs::create_dir_all(root.join(folder).join("About")).unwrap();
        fs::write(root.join(folder).join("About/About.xml"), about).unwrap();
        fs::write(root.join(folder).join("About/PublishedFileId.txt"), "1000").unwrap();
    }
    let roots = [ModRoot {
        path: root,
        source: Source::Local,
    }];
    let active = [
        "a.old".to_string(),
        "a.fine".to_string(),
        "not.here".to_string(),
    ];
    (tmp, build(scan(&roots), &active, "1.6"))
}

#[test]
fn each_mod_s_problems_are_put_in_words_errors_marked() {
    let (_tmp, library) = two_mods();
    let found = troubles(
        &library,
        &library.active,
        Versions::CheckedBut(&HashSet::new()),
        &Names::new(),
        &Replaced::new(),
    );
    let said: Vec<(String, String)> = found[0]
        .iter()
        .map(|t| (t.words.to_string(), t.short.to_string()))
        .collect();
    let old: Vec<(bool, &str, &str, &Fix)> = found[0]
        .iter()
        .zip(&said)
        .map(|(t, (words, short))| (t.error, words.as_str(), short.as_str(), &t.fix))
        .collect();
    assert_eq!(
        old,
        [
            (
                true,
                "Requires gone.lib (not installed)",
                "Missing gone.lib",
                &Fix::Search("gone.lib".to_string())
            ),
            (
                false,
                "Made for RimWorld 1.5. Installed version is 1.6. The mod may still work.",
                "Made for 1.5",
                &Fix::Trust
            ),
        ]
    );
    assert!(found[1].is_empty());
    assert_eq!(found[2][0].short.to_string(), "Not installed");
    assert_eq!(found[2][0].fix, Fix::Search("not.here".to_string()));
}

#[test]
fn a_mod_loaded_against_its_own_rules_is_warned_with_sort_as_the_fix() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Mods");
    let abouts = [
        (
            "switch",
            "<ModMetaData><packageId>a.switch</packageId><name>Switch</name><supportedVersions><li>1.6</li></supportedVersions><modDependencies><li><packageId>a.frame</packageId></li></modDependencies><loadAfter><li>A.Frame</li></loadAfter></ModMetaData>",
        ),
        (
            "frame",
            "<ModMetaData><packageId>a.frame</packageId><name>Frame</name><supportedVersions><li>1.6</li></supportedVersions></ModMetaData>",
        ),
    ];
    for (folder, about) in abouts {
        fs::create_dir_all(root.join(folder).join("About")).unwrap();
        fs::write(root.join(folder).join("About/About.xml"), about).unwrap();
        fs::write(root.join(folder).join("About/PublishedFileId.txt"), "1000").unwrap();
    }
    let roots = [ModRoot {
        path: root,
        source: Source::Local,
    }];
    let check = |order: [&str; 2]| {
        let active = order.map(String::from);
        let library = build(scan(&roots), &active, "1.6");
        troubles(
            &library,
            &library.active,
            Versions::Ignored,
            &Names::new(),
            &Replaced::new(),
        )
    };
    let wrong = check(["a.switch", "a.frame"]);
    let said: Vec<(bool, String, String, &Fix, &str)> = wrong[0]
        .iter()
        .map(|t| {
            (
                t.error,
                t.words.to_string(),
                t.short.to_string(),
                &t.fix,
                t.key.as_str(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [(
            false,
            "Must load after Frame.".to_string(),
            "Load after Frame".to_string(),
            &Fix::Sort,
            "order:a.frame"
        )]
    );
    assert!(wrong[1].is_empty());
    assert!(check(["a.frame", "a.switch"]).iter().all(Vec::is_empty));
}

#[test]
fn a_mod_listing_no_game_version_is_warned_once_not_as_made_for_another() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Mods");
    let abouts = [
        (
            "bare",
            "<ModMetaData><packageId>a.bare</packageId><name>Bare</name><supportedVersions/></ModMetaData>",
        ),
        (
            "none",
            "<ModMetaData><packageId>a.none</packageId><name>None</name></ModMetaData>",
        ),
    ];
    for (folder, about) in abouts {
        fs::create_dir_all(root.join(folder).join("About")).unwrap();
        fs::write(root.join(folder).join("About/About.xml"), about).unwrap();
        fs::write(root.join(folder).join("About/PublishedFileId.txt"), "1000").unwrap();
    }
    let roots = [ModRoot {
        path: root,
        source: Source::Local,
    }];
    let active = ["a.bare".to_string(), "a.none".to_string()];
    let library = build(scan(&roots), &active, "1.6");
    let found = troubles(
        &library,
        &library.active,
        Versions::CheckedBut(&HashSet::new()),
        &Names::new(),
        &Replaced::new(),
    );
    for own in &found {
        let keys: Vec<&str> = own.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["no-versions"], "{own:?}");
    }
}

#[test]
fn an_ignored_problem_is_taken_out_and_an_incompatibility_from_both_sides() {
    let (_tmp, library) = two_mods();
    let mut found = troubles(
        &library,
        &library.active,
        Versions::CheckedBut(&HashSet::new()),
        &Names::new(),
        &Replaced::new(),
    );
    assert_eq!(found[0][0].key, "needs:gone.lib");
    assert_eq!(found[2][0].key, "missing");
    let not_with = |with: usize| Trouble {
        error: true,
        words: Sentence::default(),
        short: Sentence::default(),
        fix: Fix::Deactivate(with),
        key: format!(
            "not-with:{}",
            crate::rimworld::id::fold(&library.active[with].id)
        ),
        kind: TroubleKind::Incompatible,
        items: Vec::new(),
    };
    found[0].push(not_with(1));
    found[1].push(not_with(0));
    let ignored = HashMap::from([
        (
            "a.fine".to_string(),
            HashSet::from(["not-with:a.old".to_string()]),
        ),
        (
            "not.here".to_string(),
            HashSet::from(["missing".to_string()]),
        ),
    ]);
    without_ignored(&mut found, &library.active, &ignored);
    assert_eq!(found[0].len(), 2, "its need and its version stay");
    assert!(found[1].is_empty() && found[2].is_empty());
}

#[test]
fn the_game_s_own_parts_are_not_warned_about_for_the_version_they_list() {
    let tmp = tempfile::tempdir().unwrap();
    let about = "<ModMetaData><packageId>ludeon.rimworld.royalty</packageId><name>Royalty</name><supportedVersions><li>1.6</li></supportedVersions></ModMetaData>";
    let mut roots = Vec::new();
    for (folder, source) in [("Data", Source::Official), ("Mods", Source::Local)] {
        let root = tmp.path().join(folder);
        fs::create_dir_all(root.join("Royalty/About")).unwrap();
        let own = about.replace("ludeon.rimworld.royalty", &format!("a.{folder}"));
        fs::write(root.join("Royalty/About/About.xml"), own).unwrap();
        if source == Source::Local {
            // A copy put in Mods keeps its PublishedFileId.txt, like a redownload.
            fs::write(root.join("Royalty/About/PublishedFileId.txt"), "2941000\n").unwrap();
        }
        roots.push(ModRoot { path: root, source });
    }
    let active = ["a.Data".to_string(), "a.Mods".to_string()];
    let library = build(scan(&roots), &active, "1.7");
    let nobody = HashSet::new();
    let found = troubles(
        &library,
        &library.active,
        Versions::CheckedBut(&nobody),
        &Names::new(),
        &Replaced::new(),
    );
    assert!(found[0].is_empty());
    assert_eq!(found[1].len(), 1);
    assert_eq!(found[1][0].fix, Fix::Trust);
}

#[test]
fn a_fix_has_an_action_a_target_and_a_button() {
    let fix = Fix::Activate("a.fine".to_string());
    assert_eq!(
        (fix.action(), fix.target().as_str()),
        ("activate", "a.fine")
    );
    assert_eq!(TroubleKind::NeededOff.heading(), "Inactive dependencies");
    let other = Fix::Deactivate(3);
    assert_eq!(
        (other.action(), other.target().as_str()),
        ("deactivate", "3")
    );
    assert_eq!(
        (Fix::Trust.action(), Fix::Trust.target().as_str()),
        ("trust", "")
    );
    assert_eq!(Fix::None.label(), "");
}

#[test]
fn problems_are_counted_by_what_solves_them() {
    let trouble = |error: bool, fix: Fix| Trouble {
        error,
        words: Sentence::default(),
        short: Sentence::default(),
        fix,
        key: String::new(),
        kind: TroubleKind::GameVersion,
        items: Vec::new(),
    };
    let needs = |id: &str| trouble(true, Fix::Activate(id.to_string()));
    let counted = tally(&[
        vec![needs("a.lib"), trouble(false, Fix::Trust)],
        vec![needs("a.lib"), needs("b.lib")],
        vec![trouble(false, Fix::None), trouble(false, Fix::None)],
        vec![trouble(false, Fix::Trust)],
        vec![],
    ]);
    assert_eq!(counted.needed, ["a.lib", "b.lib"]);
    assert_eq!(counted.version_only, 2);
    assert_eq!(counted.other_warnings, 1);
}

#[test]
fn a_trusted_mod_gets_no_version_warning_and_keeps_its_other_problems() {
    let (_tmp, library) = two_mods();
    let trusted: HashSet<String> = ["a.old".to_string()].into();
    let none = Names::new();
    let found = troubles(
        &library,
        &library.active,
        Versions::CheckedBut(&trusted),
        &none,
        &Replaced::new(),
    );
    assert_eq!(found[0].len(), 1);
    assert!(found[0][0].error && found[0][0].short.to_string() == "Missing gone.lib");
    let found = troubles(
        &library,
        &library.active,
        Versions::Ignored,
        &none,
        &Replaced::new(),
    );
    assert_eq!(found[0].len(), 1);
    let ignored = version_ignored(&library, &library.active, Versions::Ignored);
    assert_eq!(ignored[..2], [true, false]);
    let nobody = HashSet::new();
    let checked = version_ignored(&library, &library.active, Versions::CheckedBut(&nobody));
    assert!(checked.iter().all(|ignored| !ignored));
    let item = crate::rimworld::workshopdb::Item {
        workshop_id: "42".into(),
        name: "Gone Library".into(),
    };
    let known: Names = [("gone.lib".to_string(), item)].into();
    let found = troubles(
        &library,
        &library.active,
        Versions::Ignored,
        &known,
        &Replaced::new(),
    );
    assert_eq!(
        found[0][0].words.to_string(),
        "Requires Gone Library (not installed)"
    );
    assert_eq!(found[0][0].fix, Fix::Subscribe("42".to_string()));
}

#[test]
fn a_local_copy_naming_no_workshop_item_is_flagged_until_ignored() {
    let (tmp, library) = two_mods();
    let nobody: HashMap<String, HashSet<String>> = HashMap::new();
    // Both local mods name a Workshop item: nothing is missing.
    assert!(library.inactive.iter().all(|m| {
        let installed = library.get(m.installed.expect("installed"));
        !incomplete(installed, &m.id, &nobody)
    }));

    std::fs::remove_file(tmp.path().join("Mods/old/About/PublishedFileId.txt")).unwrap();
    std::fs::remove_file(tmp.path().join("Mods/fine/About/About.xml")).unwrap();
    let root = tmp.path().join("Mods");
    let roots = [ModRoot {
        path: root,
        source: Source::Local,
    }];
    let active = ["a.old".to_string()];
    let library = build(scan(&roots), &active, "1.6");

    let lack = lacking(&library, &library.active[0]).unwrap();
    assert_eq!(lack.short.to_string(), "No Workshop id");
    assert!(!lack.error && lack.key == "no-workshop-id");
    assert!(lack.words.to_string().contains("PublishedFileId.txt"));
    // A copy that names no item is incomplete until its warning is ignored.
    let old = library.active[0].installed.unwrap();
    assert!(incomplete(library.get(old), "a.old", &nobody));
    let ignored: HashMap<String, HashSet<String>> = HashMap::from([(
        "a.old".to_string(),
        HashSet::from(["no-workshop-id".to_string()]),
    )]);
    assert!(!incomplete(library.get(old), "a.old", &ignored));
    // A mod whose About.xml does not read has no id to ignore anything by.
    let unreadable = library
        .inactive
        .iter()
        .find(|m| m.installed.is_some() && m.id.is_empty())
        .unwrap();
    let unreadable_id = unreadable.installed.unwrap();
    assert!(incomplete(library.get(unreadable_id), "", &ignored));
    assert!(lacking(&library, unreadable).is_none());
}

#[test]
fn a_mod_is_outdated_unless_trusted_or_version_warnings_are_off() {
    let (_tmp, library) = two_mods();
    let nobody = HashSet::new();
    let found = outdated(&library, &library.active, Versions::CheckedBut(&nobody));
    assert_eq!(found, [Some("1.5".to_string()), None, None]);
    let trusted: HashSet<String> = ["a.old".to_string()].into();
    let found = outdated(&library, &library.active, Versions::CheckedBut(&trusted));
    assert_eq!(found, [None, None, None]);
    let found = outdated(&library, &library.active, Versions::Ignored);
    assert_eq!(found, [None, None, None]);
}

#[test]
fn code_and_rules_read_as_plain_lines() {
    let code =
        |facts: &Facts| -> Vec<String> { code(facts).iter().map(Sentence::to_string).collect() };
    let aims =
        |aims_of: &[Aim], also: &[Vec<(&str, Does)>], most: usize| -> Vec<(String, String)> {
            aims(aims_of, also, most)
                .iter()
                .map(|(name, note)| (name.to_string(), note.to_string()))
                .collect()
        };
    assert!(code(&Facts::default()).is_empty());
    let facts = Facts {
        types: 1,
        drawing: 1,
        patches: 2,
        on_playing: 1,
        ..Facts::default()
    };
    assert_eq!(
        code(&facts),
        ["1 type: 1 drawing", "2 patched methods: 1 while playing"]
    );
    let aim = |method: &str, when, prefix| Aim {
        target: "Verse.Pawn".into(),
        method: method.into(),
        does: crate::rimworld::dotnet::Does {
            prefix,
            postfix: true,
            ..Default::default()
        },
        when,
    };
    let patched = [
        aim("Tick", Some(When::Playing), true),
        aim("Draw", None, false),
        aim("Kill", Some(When::Playing), false),
    ];
    assert_eq!(
        aims(&patched, &[], 2),
        [
            (
                "Verse.Pawn.Tick".to_string(),
                "while playing, prefix, postfix".to_string()
            ),
            ("Verse.Pawn.Draw".to_string(), "postfix".to_string()),
            ("1 more".to_string(), "".to_string())
        ]
    );
    let unknown = Aim {
        target: String::new(),
        ..aim("", None, true)
    };
    let theirs = [
        aim("Kill", None, true),
        aim("Other", None, true),
        unknown.clone(),
    ];
    assert!(
        also_patching(std::slice::from_ref(&unknown), &[("Second", &theirs)])
            .iter()
            .all(Vec::is_empty)
    );
    assert_eq!(
        aims(&[unknown], &[], 9),
        [(
            "Target named in code".to_string(),
            "prefix, postfix".to_string()
        )]
    );
    let others: [(&str, &[Aim]); 2] = [("Second", &theirs), ("Third", &patched[1..2])];
    let also = also_patching(&patched, &others);
    let named = |also: &[Vec<(&str, Does)>]| {
        also.iter()
            .map(|one| one.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    assert_eq!(named(&also), [vec![], vec!["Third"], vec!["Second"]]);
    assert_eq!(
        aims(&patched, &also, 2),
        [
            (
                "Verse.Pawn.Draw".to_string(),
                "postfix; also Third (unlikely to clash: only adds after)".to_string()
            ),
            (
                "Verse.Pawn.Kill".to_string(),
                "while playing, postfix; also Second (may clash)".to_string()
            ),
            ("1 more".to_string(), "".to_string())
        ]
    );
    let (_tmp, library) = two_mods();
    let mods = &library.active;
    let stated = Rule {
        first: 1,
        then: 0,
        kind: Kind::LoadAfter,
    };
    assert_eq!(
        rule(&stated, mods).to_string(),
        "Old asks to load after Fine"
    );
    let yours = Rule {
        first: 1,
        then: 0,
        kind: Kind::Yours,
    };
    assert_eq!(
        rule(&yours, mods).to_string(),
        "your rule puts Fine before Old"
    );
}

fn library_of(
    mods: &[(&str, &str, &str, &[&str])],
    active: &[&str],
) -> (tempfile::TempDir, Library) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("294100");
    for (folder, id, more, dlls) in mods {
        let own = root.join(folder);
        fs::create_dir_all(own.join("About")).unwrap();
        fs::create_dir_all(own.join("Assemblies")).unwrap();
        let about = format!(
            "<ModMetaData><packageId>{id}</packageId><name>{folder}</name><supportedVersions><li>1.7</li></supportedVersions>{more}</ModMetaData>"
        );
        fs::write(own.join("About/About.xml"), about).unwrap();
        for dll in *dlls {
            fs::write(own.join("Assemblies").join(dll), "").unwrap();
        }
    }
    let roots = [ModRoot {
        path: root,
        source: Source::Workshop,
    }];
    let active: Vec<String> = active.iter().map(|id| id.to_string()).collect();
    let library = build(scan(&roots), &active, "1.7");
    (tmp, library)
}

const NEEDS_HAUL: &str =
    "<modDependencies><li><packageId>old.haul</packageId></li></modDependencies>";

fn first_said(library: &Library, replaced: &Replaced) -> (bool, String, Fix) {
    let none = Names::new();
    let found = troubles(library, &library.active, Versions::Ignored, &none, replaced);
    let first = &found[0][0];
    (first.error, first.words.to_string(), first.fix.clone())
}

#[test]
fn a_need_met_by_an_active_fork_is_a_warning_and_offers_not_the_old_one() {
    let (_tmp, library) = library_of(
        &[
            ("1", "a.waste", NEEDS_HAUL, &["Waste.dll"]),
            ("2", "old.haul", "", &["Haul.dll", "0Harmony.dll"]),
            ("3", "new.haul", "", &["haul.dll", "0Harmony.dll"]),
        ],
        &["a.waste", "new.haul"],
    );
    let said = "Requires 2. 3 is active instead.".to_string();
    assert_eq!(
        first_said(&library, &Replaced::new()),
        (false, said, Fix::None)
    );
}

#[test]
fn a_shared_library_does_not_make_a_mod_a_fork() {
    let (_tmp, library) = library_of(
        &[
            ("1", "a.waste", NEEDS_HAUL, &["Waste.dll", "0Harmony.dll"]),
            ("2", "old.haul", "", &["0Harmony.dll"]),
            ("3", "b.none", "", &[]),
        ],
        &["a.waste", "b.none"],
    );
    let (error, _, fix) = first_said(&library, &Replaced::new());
    assert_eq!((error, fix), (true, Fix::Activate("old.haul".into())));
}

#[test]
fn a_need_met_by_the_mod_said_to_replace_it_offers_not_the_old_one() {
    let mods: &[(&str, &str, &str, &[&str])] = &[
        ("1", "a.waste", NEEDS_HAUL, &[]),
        ("2", "old.haul", "", &[]),
        ("3", "new.haul", "", &[]),
    ];
    let replaced = Replaced::from([("2", "3")]);
    let (_tmp, library) = library_of(mods, &["a.waste", "new.haul"]);
    assert_eq!(first_said(&library, &replaced).2, Fix::None);
    let (_tmp, library) = library_of(mods, &["a.waste"]);
    assert_eq!(
        first_said(&library, &replaced).2,
        Fix::Activate("old.haul".into())
    );
}

#[test]
fn a_mod_active_twice_is_said_once_with_the_second_to_remove() {
    let (_tmp, library) = library_of(
        &[("1", "a.waste", NEEDS_HAUL, &[]), ("2", "b.fine", "", &[])],
        &["a.waste", "b.fine", "A.Waste"],
    );
    let none = Names::new();
    let found = troubles(
        &library,
        &library.active,
        Versions::Ignored,
        &none,
        &Replaced::new(),
    );
    let fixes = |at: usize| -> Vec<Fix> { found[at].iter().map(|t| t.fix.clone()).collect() };
    assert_eq!(fixes(0), [Fix::Repeated(2), Fix::Search("old.haul".into())]);
    assert!(found[0][0].error);
    assert!(found[1].is_empty() && found[2].is_empty());
}

#[test]
fn an_active_mod_says_which_other_installed_one_has_its_package_id() {
    let (_tmp, library) = library_of(
        &[
            ("1", "a.patch", "", &[]),
            ("2", "A.Patch", "", &[]),
            ("3", "b.fine", "", &[]),
        ],
        &["a.patch", "b.fine"],
    );
    let none = Names::new();
    let replaced = Replaced::new();
    let found = troubles(
        &library,
        &library.active,
        Versions::Ignored,
        &none,
        &replaced,
    );
    assert_eq!(found[0].len(), 1);
    assert!(!found[0][0].error);
    assert_eq!(found[0][0].short.to_string(), "Same ID as 2");
    assert!(found[1].is_empty());
}

#[test]
fn a_dlc_not_installed_is_said_as_such_with_no_fix_and_one_inactive_can_be_activated() {
    let tmp = tempfile::tempdir().unwrap();
    let add = |root: &str, folder: &str, about: &str| {
        let at = tmp.path().join(root).join(folder).join("About");
        fs::create_dir_all(&at).unwrap();
        fs::write(at.join("About.xml"), about).unwrap();
        fs::write(at.join("PublishedFileId.txt"), "2941000\n").unwrap();
    };
    add(
        "Data",
        "Royalty",
        "<ModMetaData><packageId>Ludeon.RimWorld.Royalty</packageId><name>Royalty</name></ModMetaData>",
    );
    add(
        "Mods",
        "genes",
        "<ModMetaData><packageId>a.genes</packageId><name>Genes</name><supportedVersions><li>1.6</li></supportedVersions><modDependencies><li><packageId>ludeon.rimworld.biotech</packageId></li><li><packageId>ludeon.rimworld.royalty</packageId></li></modDependencies></ModMetaData>",
    );
    let roots =
        [("Data", Source::Official), ("Mods", Source::Local)].map(|(folder, source)| ModRoot {
            path: tmp.path().join(folder),
            source,
        });
    let library = build(scan(&roots), &["a.genes".to_string()], "1.6");
    let found = troubles(
        &library,
        &library.active,
        Versions::CheckedBut(&HashSet::new()),
        &Names::new(),
        &Replaced::new(),
    );
    let said: Vec<(bool, String, String, &Fix, &str)> = found[0]
        .iter()
        .filter(|t| t.key.starts_with("needs:"))
        .map(|t| {
            let (words, short) = (t.words.to_string(), t.short.to_string());
            (t.error, words, short, &t.fix, t.key.as_str())
        })
        .collect();
    assert_eq!(
        said,
        [
            (
                true,
                "Requires the Biotech DLC (not installed)".to_string(),
                "Missing the Biotech DLC".to_string(),
                &Fix::None,
                "needs:ludeon.rimworld.biotech"
            ),
            (
                true,
                "Requires Royalty (inactive)".to_string(),
                "Needs Royalty".to_string(),
                &Fix::Activate("ludeon.rimworld.royalty".to_string()),
                "needs:ludeon.rimworld.royalty"
            ),
        ]
    );
    let needs = &library.active[0].needs_dlcs;
    assert_eq!(
        needs,
        &["ludeon.rimworld.biotech", "ludeon.rimworld.royalty"]
    );
}

#[test]
fn an_active_mod_of_an_id_installed_twice_is_warned_which_copy_the_game_loads() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [
        (tmp.path().join("Mods"), Source::Local),
        (tmp.path().join("workshop"), Source::Workshop),
    ]
    .map(|(path, source)| ModRoot { path, source });
    let about = |id: &str| format!("<ModMetaData><packageId>{id}</packageId></ModMetaData>");
    let add = |at: usize, folder: &str, id: &str| {
        let abouts = roots[at].path.join(folder).join("About");
        fs::create_dir_all(&abouts).unwrap();
        fs::write(abouts.join("About.xml"), about(id)).unwrap();
    };
    add(0, "hats", "Ann.Hats");
    add(1, "1", "ann.hats");
    add(1, "2", "Ann.Roads");
    add(1, "3", "ann.roads");
    add(1, "4", "ann.free");
    let active = [
        "ann.hats".to_string(),
        "ann.hats_steam".to_string(),
        "ann.roads".to_string(),
        "ann.free".to_string(),
        "gone.mod".to_string(),
    ];
    let library = build(scan(&roots), &active, "1.7");
    let found = duplicates(&library, &library.active);
    let said =
        |own: &[Trouble]| -> Vec<String> { own.iter().map(|t| t.words.to_string()).collect() };
    assert_eq!(
        said(&found[0]),
        [
            "Its id ann.hats is installed more than once: 1 (Workshop). For \"ann.hats\" the game loads this copy — a copy in the game's Mods folder comes before a Workshop one."
        ]
    );
    assert_eq!(found[0][0].short.to_string(), "another copy is installed");
    assert_eq!(
        said(&found[1]),
        [
            "Its id ann.hats is installed more than once: hats (Local). The order reaches \"ann.hats\" first: the game loads hats (Local), and reads nothing of this copy."
        ]
    );
    assert_eq!(found[1][0].short.to_string(), "the game loads another copy");
    assert_eq!(
        said(&found[2]),
        [
            "Its id ann.roads is installed more than once: 3 (Workshop). For \"ann.roads\" the game loads this copy — its folder name sorts first in its folder."
        ]
    );
    assert_eq!(found[2][0].short.to_string(), "another copy is installed");
    assert!(found[2][0].fix == Fix::None);
    assert!(found[3].is_empty());
    assert!(found[4].is_empty());
}

#[test]
fn the_copy_named_by_a_second_entry_of_its_id_is_warned_the_game_never_reads_it() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [
        (tmp.path().join("Mods"), Source::Local),
        (tmp.path().join("workshop"), Source::Workshop),
    ]
    .map(|(path, source)| ModRoot { path, source });
    let about = |id: &str| format!("<ModMetaData><packageId>{id}</packageId></ModMetaData>");
    let add = |at: usize, folder: &str, id: &str| {
        let abouts = roots[at].path.join(folder).join("About");
        fs::create_dir_all(&abouts).unwrap();
        fs::write(abouts.join("About.xml"), about(id)).unwrap();
    };
    add(0, "hats", "Ann.Hats");
    add(1, "1", "ann.hats");
    let active = [
        "ann.hats_steam".to_string(),
        "ann.hats".to_string(),
        "gone.mod".to_string(),
    ];
    let library = build(scan(&roots), &active, "1.7");
    let found = duplicates(&library, &library.active);
    let said =
        |own: &[Trouble]| -> Vec<String> { own.iter().map(|t| t.words.to_string()).collect() };
    assert_eq!(found.len(), 3);
    assert_eq!(
        said(&found[0]),
        [
            "Its id ann.hats is installed more than once: hats (Local). For \"ann.hats_steam\" the game loads this copy — the load order names it with \"_steam\"."
        ]
    );
    assert_eq!(found[0][0].short.to_string(), "another copy is installed");
    assert_eq!(
        said(&found[1]),
        [
            "Its id ann.hats is installed more than once: 1 (Workshop). The order reaches \"ann.hats_steam\" first: the game loads 1 (Workshop), and reads nothing of this copy."
        ]
    );
    assert_eq!(found[1][0].short.to_string(), "the game loads another copy");
    assert!(found[2].is_empty());
}

// Inactive duplicates are found with `is:duplicate`; only the active side's rows get
// this trouble, which `duplicates` is called for.
