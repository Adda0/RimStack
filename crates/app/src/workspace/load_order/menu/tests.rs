use super::*;
use crate::workspace::tests::installed;

fn mod_at(root: &std::path::Path, folder: &str, id: &str) {
    let about = root.join(folder).join("About");
    std::fs::create_dir_all(&about).unwrap();
    let xml = format!("<ModMetaData><packageId>{id}</packageId><name>{id}</name></ModMetaData>");
    std::fs::write(about.join("About.xml"), xml).unwrap();
}

fn id_of(order: &LoadOrder, key: &str) -> (Side, usize, ModId) {
    [Side::Active, Side::Inactive]
        .into_iter()
        .find_map(|side| {
            let at = order.list(side).mods().iter().position(|m| m.id == key)?;
            Some((side, at, order.list(side).mods()[at].installed?))
        })
        .unwrap()
}

fn shown(entries: &[Entry]) -> Vec<String> {
    let each = |e: &Entry| match (&e.title, &e.text, e.line) {
        (Some(title), _, _) => format!("# {title}"),
        (_, Some(text), _) => text.to_string(),
        _ => "-".to_string(),
    };
    entries.iter().map(each).collect()
}

fn menu(order: &mut LoadOrder, app: &App, key: &str, selected: &[&str]) -> Vec<Entry> {
    menu_with(order, app, key, selected, "")
}

fn menu_with(
    order: &mut LoadOrder,
    app: &App,
    key: &str,
    selected: &[&str],
    copied: &str,
) -> Vec<Entry> {
    let (side, index, id) = id_of(order, key);
    let chosen: Vec<ModId> = selected.iter().map(|k| id_of(order, k).2).collect();
    let at = Clicked {
        active: side == Side::Active,
        index,
        id: Some(id),
        selected: &chosen,
        searches: true,
    };
    order.row_menu(app, &at, copied)
}

#[test]
fn a_local_mod_offers_its_folder_a_tag_and_the_bin() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let entries = menu(&mut order, &app, "ann.roads", &["ann.roads"]);
    let wanted: Vec<String> = [
        "Activate",
        "-",
        "Open folder",
        "Copy name",
        "Copy package ID",
        "-",
        "Category…",
        "Group under a tag",
        "-",
        "Colour",
        "-",
        "Move to the bin…",
        "Delete its files, but keep the .dds textures…",
    ]
    .iter()
    .map(|text| text.to_string())
    .collect();
    assert_eq!(shown(&entries), wanted);
    assert!(entries.last().unwrap().danger);
    assert!(matches!(
        entries[0].action,
        Some(Action::MoveAcross {
            active: false,
            index: 0
        })
    ));
}

#[test]
fn copy_tags_takes_the_mods_tags_and_paste_and_add_come_alive_once_some_are_copied() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let id = id_of(&order, "ann.roads").2;
    let _ = app.add_tags(&[id], "Maps, trade");
    let entries = order.group_menu(&app, id, "");
    let copy = find(&entries, "Copy tags");
    assert!(!copy.off);
    assert!(matches!(
        &copy.action,
        Some(Action::CopyTags { tags }) if tags == "Maps, trade"
    ));
    assert!(find(&entries, "Paste tags").off);
    assert!(find(&entries, "Add copied tags").off);
    let entries = order.group_menu(&app, id, "Maps, trade");
    let paste = find(&entries, "Paste tags");
    assert!(!paste.off);
    assert!(matches!(
        &paste.action,
        Some(Action::PasteTags { ids, add: false }) if ids == &[id]
    ));
}

#[test]
fn a_workshop_mod_offers_steam_and_can_be_unsubscribed_only_while_inactive() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "workshop/900002", "Ann.Shop");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let entries = menu(&mut order, &app, "ann.shop", &["ann.shop"]);
    let texts = shown(&entries);
    assert!(texts.contains(&"# Steam Workshop".to_string()));
    assert!(texts.contains(&"Open in Steam".to_string()));
    assert!(texts.contains(&"Unsubscribe…".to_string()));
    assert!(!texts.contains(&"Download again with SteamCMD…".to_string()));
    let copy = entries
        .iter()
        .find(|e| matches!(e.action, Some(Action::CopyToLocal { .. })))
        .unwrap();
    assert!(!copy.off);
    let unsubscribe = entries
        .iter()
        .find(|e| matches!(e.action, Some(Action::Unsubscribe { .. })))
        .unwrap();
    assert!(unsubscribe.danger);
}

#[test]
fn unsubscribing_a_mixed_selection_queues_every_workshop_mod_and_hides_it_across_reads() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "workshop/900002", "Ann.Shop");
    mod_at(tmp.path(), "workshop/900003", "Ann.More");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let first = id_of(&order, "ann.shop").2;
    let second = id_of(&order, "ann.more").2;
    let local = id_of(&order, "ann.roads").2;
    let entries = menu(
        &mut order,
        &app,
        "ann.roads",
        &["ann.roads", "ann.shop", "ann.more"],
    );
    let ids = entries
        .iter()
        .find_map(|entry| match &entry.action {
            Some(Action::UnsubscribeMany { ids, .. }) => Some(ids),
            _ => None,
        })
        .unwrap();
    assert_eq!(ids, &[local, first, second]);

    assert_eq!(
        app.queue_unsubscribe(app.unsubscribe_targets(&[first, second, first, local]))
            .len(),
        2
    );
    assert!(
        app.queue_unsubscribe(app.unsubscribe_targets(ids))
            .is_empty()
    );
    assert!(tmp.path().join("workshop/900002").is_dir());
    app.rescan();
    let reread = LoadOrder::read(&app, true, None);
    let shown: Vec<_> = reread
        .rows(&app, Side::Inactive)
        .into_iter()
        .filter_map(|row| row.mod_id)
        .collect();
    assert!(!shown.contains(&id_of(&reread, "ann.shop").2));
    assert!(!shown.contains(&id_of(&reread, "ann.more").2));
    assert!(shown.contains(&id_of(&reread, "ann.roads").2));
}

#[test]
fn a_git_mod_offers_its_repository_and_an_update() {
    let (tmp, app) = installed();
    let root = tmp.path().join("game/Mods/roads");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(
        root.join(".git/config"),
        "[remote \"origin\"]\n\turl = https://github.com/ann/roads.git\n",
    )
    .unwrap();
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let entries = menu(&mut order, &app, "ann.roads", &["ann.roads"]);
    let texts = shown(&entries);
    let at = texts.iter().position(|t| t == "# Git").unwrap();
    assert_eq!(
        texts[at + 1..at + 4],
        ["Repository", "Update", "Freeze at this commit"]
    );
    let id = order
        .list(Side::Active)
        .mods()
        .iter()
        .chain(order.list(Side::Inactive).mods());
    let id = id
        .filter_map(|m| m.installed)
        .find(|&id| app.mod_path(id).is_some_and(|p| p.ends_with("roads")));
    app.change_notes(&[id.unwrap()], crate::changes::Changes::NOTES, |note| {
        note.frozen = "0123456789".into()
    });
    let frozen = shown(&menu(&mut order, &app, "ann.roads", &["ann.roads"]));
    assert_eq!(frozen[at + 1..at + 3], ["Repository", "Unfreeze"]);
    assert!(matches!(
        &entries[at + 1].action,
        Some(Action::OpenUrl { url }) if url == "https://github.com/ann/roads"
    ));
}

#[test]
fn an_active_mod_offers_the_search_for_what_conflicts_with_it() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "game/Mods/hats", "Ann.Hats");
    app.rescan();
    let list = ["ludeon.rimworld", "ann.roads", "ann.hats"].map(String::from);
    app.session().record(list.to_vec());
    let mut order = LoadOrder::read(&app, true, None);
    let kept = |entries: &[Entry]| {
        entries.iter().find_map(|e| match &e.action {
            Some(Action::FindConflicting { kept }) => {
                Some((e.text.as_ref().unwrap().to_string(), kept.clone()))
            }
            _ => None,
        })
    };
    let one = menu(&mut order, &app, "ann.roads", &["ann.roads"]);
    assert_eq!(
        kept(&one),
        Some((
            "Find what conflicts with this mod".to_string(),
            vec!["ann.roads".to_string()]
        ))
    );
    let every = ["ludeon.rimworld", "ann.roads", "ann.hats"];
    let several = menu(&mut order, &app, "ann.roads", &every);
    assert_eq!(
        kept(&several),
        Some((
            "Find what conflicts with 2 mods".to_string(),
            vec!["ann.roads".to_string(), "ann.hats".to_string()]
        ))
    );
    let game = menu(&mut order, &app, "ludeon.rimworld", &["ludeon.rimworld"]);
    assert_eq!(kept(&game), None);
}

#[test]
fn a_mod_among_several_chosen_moves_them_all() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "game/Mods/hats", "Ann.Hats");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let entries = menu(&mut order, &app, "ann.roads", &["ann.roads", "ann.hats"]);
    assert_eq!(
        entries[0].text.as_ref().unwrap().to_string(),
        "Activate 2 mods"
    );
    assert!(matches!(entries[0].action, Some(Action::MoveSelected)));
}

fn find<'a>(entries: &'a [Entry], text: &str) -> &'a Entry {
    let named = |e: &&Entry| e.text.as_ref().is_some_and(|t| t.to_string() == text);
    entries.iter().find(named).unwrap()
}

#[test]
fn several_chosen_offer_bulk_cleanup_with_their_total_size() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "game/Mods/hats", "Ann.Hats");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let ids: Vec<ModId> = order
        .list(Side::Inactive)
        .mods()
        .iter()
        .filter_map(|m| m.installed)
        .take(2)
        .collect();
    let at = Clicked {
        active: false,
        index: 0,
        id: ids.first().copied(),
        selected: &ids,
        searches: true,
    };
    let entries = order.row_menu(&app, &at, "");
    let bin = entries
        .iter()
        .find(|entry| matches!(entry.action, Some(Action::BinMany { .. })))
        .unwrap();
    assert!(bin.danger);
    assert!(bin.text.as_ref().unwrap().to_string().contains("2 mods"));
    assert!(
        matches!(bin.action, Some(Action::BinMany { megabytes: 0, .. })),
        "the small folders round down to zero MB, not a missing total"
    );
}

#[test]
fn several_chosen_mods_are_moved_to_the_bin_together() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "game/Mods/hats", "Ann.Hats");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let entries = menu(&mut order, &app, "ann.roads", &["ann.roads", "ann.hats"]);
    let bin = find(&entries, "Delete 2 mods…");
    assert!(bin.danger);
    let Some(Action::BinMany { ids, megabytes }) = &bin.action else {
        panic!("not a bulk bin action");
    };
    let (_, _, roads) = id_of(&order, "ann.roads");
    let (_, _, hats) = id_of(&order, "ann.hats");
    assert_eq!(ids, &[roads, hats]);
    assert_eq!(*megabytes, 0);
}

#[test]
fn the_game_s_own_mods_are_left_out_of_the_bin_action() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let entries = menu(
        &mut order,
        &app,
        "ludeon.rimworld",
        &["ludeon.rimworld", "ann.roads"],
    );
    let Some(Action::BinMany { ids, .. }) = &find(&entries, "Delete 1 mod…").action else {
        panic!("not a bulk bin action");
    };
    let (_, _, roads) = id_of(&order, "ann.roads");
    assert_eq!(ids, &[roads]);
}

#[test]
fn several_chosen_mods_are_grouped_under_a_tag_together() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "game/Mods/hats", "Ann.Hats");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let (_, _, roads) = id_of(&order, "ann.roads");
    let (_, _, hats) = id_of(&order, "ann.hats");
    app.set_group(&[roads], "Stone");
    order.sync(&app);
    let row = menu(&mut order, &app, "ann.roads", &["ann.roads", "ann.hats"]);
    let entries = group_menu(&mut order, &app, &row);
    let texts = shown(&entries);
    let at = texts
        .iter()
        .position(|t| t == "# Group under a tag")
        .unwrap();
    assert_eq!(texts[at + 1], "Stone");
    let Some(Action::PutInSub { ids, tag }) = &entries[at + 1].action else {
        panic!("not a group action");
    };
    assert_eq!(
        (ids.as_slice(), tag.as_str()),
        (&[roads, hats][..], "Stone")
    );
    let Some(Action::NewSub { ids }) = &find(&entries, "New tag…").action else {
        panic!("not a new tag action");
    };
    assert_eq!(ids, &[roads, hats]);
}

#[test]
fn the_tag_is_removed_only_from_the_chosen_mods_in_that_group() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "game/Mods/hats", "Ann.Hats");
    mod_at(tmp.path(), "game/Mods/boots", "Ann.Boots");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let (_, _, roads) = id_of(&order, "ann.roads");
    let (_, _, hats) = id_of(&order, "ann.hats");
    app.set_group(&[roads], "Stone");
    app.set_group(&[hats], "Felt");
    order.sync(&app);
    let chosen = ["ann.roads", "ann.hats", "ann.boots"];
    let row = menu(&mut order, &app, "ann.roads", &chosen);
    let entries = group_menu(&mut order, &app, &row);
    let Some(Action::PutInSub { ids, tag }) = &find(&entries, "Remove the tag Stone").action else {
        panic!("not a group action");
    };
    assert_eq!((ids.as_slice(), tag.as_str()), (&[roads][..], ""));
}

fn group_menu(order: &mut LoadOrder, app: &App, row: &[Entry]) -> Vec<Entry> {
    let Some(Action::GroupMenu { ids, tagged }) = &find(row, "Group under a tag").action else {
        panic!("opens the groups");
    };
    order.group_menu_for(app, ids, tagged, "")
}

#[test]
fn the_row_menu_holds_the_groups_in_one_entry() {
    let (tmp, app) = installed();
    mod_at(tmp.path(), "game/Mods/hats", "Ann.Hats");
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let (_, _, roads) = id_of(&order, "ann.roads");
    app.set_group(&[roads], "Stone");
    order.sync(&app);
    let entries = menu(&mut order, &app, "ann.roads", &["ann.roads"]);
    let texts = shown(&entries);
    assert_eq!(
        texts
            .iter()
            .filter(|t| t.as_str() == "Group under a tag")
            .count(),
        1,
        "one entry, not a title with a Group under for every tag"
    );
    assert!(!texts.contains(&"New tag…".to_string()));
    let group = find(&entries, "Group under a tag");
    assert_eq!(group.icon, "tag");
    let Action::GroupMenu { ids, tagged } = group.action.as_ref().unwrap() else {
        panic!("opens the groups");
    };
    assert_eq!((ids.as_slice(), tagged.as_slice()), (&[roads][..], &[][..]));
    // The same entries the About tab's Change button opens: the bare tag names, narrowed
    // by a search field. The mod's own tag is offered too: grouping it under Stone again
    // is a no-op that keeps it there.
    let mut wanted = vec!["# Group under a tag".to_string()];
    let choices = order.details(&app, roads).group_choices;
    for tag in &choices {
        wanted.push(tag.clone());
    }
    wanted.extend([
        "New tag…".to_string(),
        "Remove the tag Stone".to_string(),
        "Delete the group Stone…".to_string(),
        "Copy tags".to_string(),
        "Paste tags".to_string(),
        "Add copied tags".to_string(),
    ]);
    assert_eq!(shown(&group_menu(&mut order, &app, &entries)), wanted);
    assert_eq!(shown(&order.group_menu(&app, roads, "")), wanted);
    let picks = order
        .group_menu(&app, roads, "")
        .into_iter()
        .filter(|e| e.pick)
        .map(|e| e.text.unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(picks, choices, "the groups alone are the picks");
}

#[test]
fn a_tag_heading_offers_to_fold_and_to_untag() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let (_, _, roads) = id_of(&order, "ann.roads");
    app.set_group(&[roads], "Stone");
    order.sync(&app);
    let row = order
        .list(Side::Inactive)
        .rows()
        .iter()
        .position(|row| matches!(row, Row::Sub { .. }))
        .unwrap();
    assert_eq!(
        shown(&order.sub_menu(false, row)),
        ["Collapse group", "Remove tag from selected mods"]
    );
    order.toggle_sub(&app, Side::Inactive, row);
    assert_eq!(shown(&order.sub_menu(false, row))[0], "Expand group");
    assert!(order.sub_menu(false, 99).is_empty());
}

#[test]
fn a_mods_menu_paints_the_chosen_mods_with_a_swatch() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let entries = menu(&mut order, &app, "ann.roads", &["ann.roads"]);
    let texts = shown(&entries);
    let at = texts.iter().position(|t| t == "Colour").unwrap();
    let swatches: Vec<String> = SWATCHES
        .iter()
        .map(|(name, _, _)| name.to_string())
        .collect();
    let painting = |entry: &Entry| -> (Vec<ModId>, String) {
        match &entry.action {
            Some(Action::Paint { ids, name }) => (ids.clone(), name.clone()),
            _ => panic!("paints"),
        }
    };
    let (_, _, roads) = id_of(&order, "ann.roads");
    let Some(Action::ColourMenu { mod_id, ids }) = &entries[at].action else {
        panic!("opens the swatches in a menu of their own");
    };
    assert_eq!(
        mod_id, &roads,
        "the colour entry tells whose colour is in use"
    );
    assert_eq!(ids, &vec![roads], "the selected mods, none more");
    assert!(
        entries[at].swatch.is_empty(),
        "no colour in use, no swatch shown"
    );
    let opened = order.colour_menu(&app, *mod_id, ids);
    let texts = shown(&opened);
    assert_eq!(texts[0], "# Colour");
    assert_eq!(
        texts[1..1 + swatches.len()].to_vec(),
        swatches[..],
        "the swatches live in the menu of their own"
    );
    assert!(
        opened[1..1 + swatches.len()].iter().all(|e| e.pick),
        "the swatches alone are narrowed by the search field"
    );
    let none = 1 + swatches.len();
    assert_eq!(texts[none], "No colour");
    assert!(opened[none].off);
    assert!(!opened[none].pick);
    let rose = find(&opened, "Rose");
    assert!(!rose.ticked);
    let (ids, name) = painting(rose);
    assert_eq!(name, "Rose");
    app.set_colour(&ids, &name);
    order.sync(&app);
    let entries = menu(&mut order, &app, "ann.roads", &["ann.roads"]);
    assert_eq!(order.details(&app, roads).colour, "Rose");
    assert_eq!(
        find(&entries, "Colour").swatch,
        "Rose",
        "the entry shows the colour in use"
    );
    let opened = order.colour_menu(&app, roads, &[roads]);
    assert!(find(&opened, "Rose").ticked);
    let none = find(&opened, "No colour");
    assert!(!none.off);
    let (ids, name) = painting(none);
    assert!(name.is_empty());
    app.set_colour(&ids, &name);
    order.sync(&app);
    assert_eq!(order.details(&app, roads).colour, "");
}
