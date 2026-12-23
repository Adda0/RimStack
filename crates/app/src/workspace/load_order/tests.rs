use super::*;
use crate::workspace::tests::installed;

mod together;

fn keys(order: &LoadOrder, side: Side) -> Vec<String> {
    order
        .list(side)
        .mods()
        .iter()
        .map(|m| m.id.clone())
        .collect()
}

fn roads_made_for_an_older_game(tmp: &tempfile::TempDir) {
    let about = "<ModMetaData><packageId>Ann.Roads</packageId><name>Ann.Roads</name><supportedVersions><li>1.5</li></supportedVersions></ModMetaData>";
    std::fs::write(tmp.path().join("game/Mods/roads/About/About.xml"), about).unwrap();
}

fn roads(order: &LoadOrder, side: Side) -> ModId {
    let list = order.list(side);
    let m = list.mods().iter().find(|m| m.id == "ann.roads").unwrap();
    m.installed.unwrap()
}

#[test]
fn the_two_lists_are_the_load_order_and_the_rest() {
    let (_tmp, app) = installed();
    let order = LoadOrder::read(&app, true, None);
    assert!(order.problem.is_empty() && order.is_installed());
    let ids = |side| -> Vec<String> {
        order
            .list(side)
            .mods()
            .iter()
            .map(|m| m.id.clone())
            .collect()
    };
    assert_eq!(ids(Side::Active), ["ludeon.rimworld"]);
    assert_eq!(ids(Side::Inactive), ["ann.roads"]);
    assert!(order.status[0].to_string().contains('1'));
}

#[test]
fn a_side_term_filters_its_own_list_and_leaves_the_other_whole() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let state = |order: &LoadOrder| {
        let side = |side| {
            let list = order.list(side);
            (list.matching(), list.beyond_filter())
        };
        (side(Side::Active), side(Side::Inactive))
    };
    order.set_filter("is:inactive");
    assert_eq!(state(&order), ((1, true), (1, false)));
    order.set_filter("is:active");
    assert_eq!(state(&order), ((1, false), (1, true)));
    order.set_filter("");
    assert_eq!(state(&order), ((1, false), (1, false)));
}

#[test]
fn the_list_left_out_is_dimmed_or_hidden_as_the_setting_says() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let left_out = |order: &LoadOrder| order.list(Side::Active).left_out();
    let shown = |order: &LoadOrder| order.rows(&app, Side::Active).len();
    order.set_filter("zzzz-nobody");
    assert_eq!(left_out(&order), Some(LeftOut::Dimmed));
    assert!(shown(&order) > 0);
    app.keep_setting("dimLeftOut", "off").unwrap();
    order.follow_left_out(&app);
    assert_eq!(left_out(&order), Some(LeftOut::Hidden));
    assert_eq!(shown(&order), 0);
    let mut order = LoadOrder::read(&app, true, None);
    order.set_filter("zzzz-nobody");
    assert_eq!(left_out(&order), Some(LeftOut::Hidden));
}

#[test]
fn a_row_shows_what_its_list_is_ordered_by() {
    let (tmp, app) = installed();
    let core = tmp.path().join("game/Data/Core/About/About.xml");
    let about = "<ModMetaData><packageId>Ludeon.RimWorld</packageId><name>Core</name><modVersion>1.0</modVersion></ModMetaData>";
    std::fs::write(core, about).unwrap();
    let mut order = LoadOrder::read(&app, true, Some((SortKey::PackageId, false)));
    let shown = |order: &LoadOrder, side| -> Vec<String> {
        let rows = order.rows(&app, side).into_iter();
        let mods = rows.filter(|r| !r.is_header);
        mods.map(|r| r.ordered_by.to_string()).collect()
    };
    assert_eq!(shown(&order, Side::Inactive), ["ann.roads"]);
    assert_eq!(shown(&order, Side::Active), [""]);
    order.set_active_by(Some((SortKey::PackageId, false)));
    assert_eq!(shown(&order, Side::Active), ["ludeon.rimworld"]);
    order.set_active_by(Some((SortKey::Version, false)));
    assert_eq!(shown(&order, Side::Active), ["1.0"]);
    order.set_active_by(Some((SortKey::Name, false)));
    order.set_inactive_by(&app, None);
    assert_eq!(shown(&order, Side::Active), [""]);
    assert_eq!(shown(&order, Side::Inactive), [""]);
}

#[test]
fn an_inactive_mod_ordered_by_game_version_shows_the_newest_it_supports() {
    let (tmp, app) = installed();
    roads_made_for_an_older_game(&tmp);
    let order = LoadOrder::read(&app, true, Some((SortKey::Game, true)));
    let rows = order.rows(&app, Side::Inactive).into_iter();
    let shown: Vec<String> = rows
        .filter(|r| !r.is_header)
        .map(|r| r.ordered_by.to_string())
        .collect();
    assert_eq!(shown, ["1.5"]);
}

#[test]
fn workshop_mods_go_by_the_time_and_size_steam_records() {
    let (tmp, _) = installed();
    let root = tmp.path();
    let steam = root.join("steamapps/workshop");
    let content = steam.join("content/294100");
    for (folder, id) in [("111", "Old.Mod"), ("222", "New.Mod")] {
        let about = content.join(folder).join("About");
        std::fs::create_dir_all(&about).unwrap();
        let xml =
            format!("<ModMetaData><packageId>{id}</packageId><name>{id}</name></ModMetaData>");
        std::fs::write(about.join("About.xml"), xml).unwrap();
    }
    let now = crate::workspace::now_secs();
    let item = |id: &str, size: u64, ago: u64| {
        format!(
            "\"{id}\" {{ \"size\" \"{size}\" \"timeupdated\" \"{}\" }}",
            now - ago
        )
    };
    let acf = format!(
        "\"AppWorkshop\" {{ \"WorkshopItemsInstalled\" {{ {} {} }} }}",
        item("111", 2 * 1_048_576, 10 * 86_400),
        item("222", 1024, 3 * 3600)
    );
    std::fs::write(steam.join("appworkshop_294100.acf"), acf).unwrap();
    let given = rimstack_core::rimworld::paths::Overrides {
        game: Some(root.join("game")),
        config: Some(root.join("config")),
        workshop: Some(content),
    };
    let app = App::new(
        root.join("home"),
        &root.join("settings"),
        &root.join("data"),
        given,
    );
    let mut order = LoadOrder::read(&app, true, Some((SortKey::Updated, true)));
    let shown = |order: &LoadOrder| -> Vec<(String, String)> {
        let rows = order.rows(&app, Side::Inactive).into_iter();
        let mods = rows.filter(|r| !r.is_header);
        mods.map(|r| (r.name.to_string(), r.ordered_by.to_string()))
            .collect()
    };
    let pair = |name: &str, value: &str| (name.to_string(), value.to_string());
    assert_eq!(
        shown(&order),
        [
            pair("New.Mod", "3 hours ago"),
            pair("Old.Mod", "10 days ago"),
            pair("Ann.Roads", "")
        ]
    );
    order.set_inactive_by(&app, Some((SortKey::Size, false)));
    assert_eq!(
        shown(&order),
        [
            pair("New.Mod", "1.0 KB"),
            pair("Old.Mod", "2.0 MB"),
            pair("Ann.Roads", "")
        ]
    );
}

#[test]
fn a_mod_is_dated_when_its_activation_is_saved_and_forgotten_when_it_leaves() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let kept = || {
        app.settle_writes();
        rimstack_core::kept::activated::read(&app.activated_file()).unwrap()
    };
    assert_eq!(kept().keys().collect::<Vec<_>>(), ["ludeon.rimworld"]);
    order.take(&app, Side::Inactive, 0, None);
    assert!(!kept().contains_key("ann.roads"), "not before it is saved");
    order.save(&app).unwrap();
    assert!(kept().contains_key("ann.roads"));
    let at = |order: &LoadOrder, id: &str| {
        let rows = order.rows(&app, Side::Active).into_iter();
        let mut mods = rows.filter(|r| !r.is_header);
        let row = mods
            .find(|r| r.name.to_string().to_lowercase() == id)
            .unwrap();
        row.activated_ago.to_string()
    };
    assert_eq!(at(&order, "ann.roads"), "just now");
    let roads = order
        .list(Side::Active)
        .mods()
        .iter()
        .position(|m| m.id == "ann.roads");
    order.take(&app, Side::Active, roads.unwrap(), None);
    order.save(&app).unwrap();
    assert!(!kept().contains_key("ann.roads"));
}

#[test]
fn a_list_the_game_emptied_to_its_own_mods_dates_nothing() {
    let (_tmp, app) = installed();
    let since = rimstack_core::kept::activated::Since::from([("ann.roads".into(), 7)]);
    rimstack_core::kept::activated::write(&app.activated_file(), &since).unwrap();
    let before = ["ludeon.rimworld".to_string(), "ann.roads".to_string()];
    launches::record(&app.launches_file(), &before, 5).unwrap();
    LoadOrder::read(&app, true, None);
    let kept = rimstack_core::kept::activated::read(&app.activated_file());
    assert_eq!(kept, Some(since));
}

#[test]
fn mods_that_could_not_be_read_give_empty_lists_and_the_reason() {
    let (tmp, app) = installed();
    std::fs::remove_dir_all(tmp.path().join("game")).unwrap();
    let order = LoadOrder::read(&app, true, None);
    assert!(!order.problem.is_empty() && !order.is_installed());
    assert!(order.list(Side::Active).mods().is_empty());
}

#[test]
fn a_mod_taken_across_is_one_step_that_undo_takes_back() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    order.take_all(&app, Side::Inactive, &[id], None);
    assert_eq!(app.session().current(), ["ludeon.rimworld", "ann.roads"]);
    assert!(order.list(Side::Inactive).mods().is_empty());
    assert!(app.session().is_dirty());
    assert!(order.undo(&app));
    assert_eq!(app.session().current(), ["ludeon.rimworld"]);
    assert_eq!(order.list(Side::Inactive).mods().len(), 1);
    assert!(order.redo(&app));
    assert_eq!(order.list(Side::Active).mods().len(), 2);
}

#[test]
fn a_rule_the_order_breaks_is_a_warning_its_fix_moves_the_mod_for() {
    use rimstack_core::mods::describe::Fix;
    let (tmp, app) = installed();
    let jeep = tmp.path().join("game/Mods/jeep/About");
    std::fs::create_dir_all(&jeep).unwrap();
    let about = "<ModMetaData><packageId>ann.jeep</packageId><name>Jeep</name><loadAfter><li>Ann.Roads</li></loadAfter></ModMetaData>";
    std::fs::write(jeep.join("About.xml"), about).unwrap();
    app.rescan();
    app.session().record(vec![
        "ludeon.rimworld".into(),
        "ann.jeep".into(),
        "ann.roads".into(),
    ]);
    let mut order = LoadOrder::read(&app, true, None);
    // [Core, Jeep, Roads]: Jeep's own rule wants it after Roads, so it warns.
    let trouble_at = |order: &LoadOrder, at: usize| {
        order.troubles()[at]
            .iter()
            .find(|t| t.key == "order:ann.roads")
            .cloned()
    };
    let Some(t) = trouble_at(&order, 1) else {
        panic!("{:?}", order.troubles()[1])
    };
    assert!(!t.error);
    assert_eq!(
        t.words.to_string(),
        "Should load after Ann.Roads, by its own rule."
    );
    // The fix names the other mod's place and the side; one move settles it.
    let jeep_id = order.list(Side::Active).mods()[1].installed.unwrap();
    assert_eq!(t.fix, Fix::Move(2, true));
    order.move_next_to(&app, jeep_id, 2, true);
    assert_eq!(
        order.list(Side::Active).mods()[2].id,
        "ann.jeep",
        "{:?}",
        order.list(Side::Active).mods()
    );
    assert!(trouble_at(&order, 2).is_none());
    // And it is one undo step, not a move for each rule.
    assert!(order.undo(&app));
    assert_eq!(order.list(Side::Active).mods()[1].id, "ann.jeep");
    assert!(trouble_at(&order, 1).is_some());
    // A rule no longer broken stops warning even before the next move.
    app.ignore_problem("Ann.Jeep", "order:ann.roads", true);
    order.recheck(&app);
    assert!(trouble_at(&order, 1).is_none());
}

#[test]
fn an_error_ignored_is_gone_until_warned_again() {
    let (tmp, app) = installed();
    let about = "<ModMetaData><packageId>Ann.Roads</packageId><name>Ann.Roads</name><modDependencies><li><packageId>gone.lib</packageId></li></modDependencies></ModMetaData>";
    std::fs::write(tmp.path().join("game/Mods/roads/About/About.xml"), about).unwrap();
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    order.take(&app, Side::Inactive, 0, None);
    let errors = |order: &LoadOrder| {
        order
            .troubles()
            .iter()
            .flatten()
            .filter(|t| t.error)
            .count()
    };
    assert_eq!(errors(&order), 1);
    let key = order.troubles()[1][0].key.clone();
    app.ignore_problem("Ann.Roads", &key, true);
    order.recheck(&app);
    assert_eq!(errors(&order), 0);
    let details = serde_json::to_value(order.details(&app, id)).unwrap();
    assert_eq!(details["problemsIgnored"], 1);
    app.warn_again(&[id]);
    order.recheck(&app);
    assert_eq!(errors(&order), 1);
}

#[test]
fn a_local_mod_naming_no_workshop_item_is_flagged_until_its_warning_is_ignored() {
    let (tmp, app) = installed();
    // The fixture's local mod has no About/PublishedFileId.txt.
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    order.set_filter("is:incomplete");
    assert_eq!(order.list(Side::Inactive).matching(), 1);
    // In its details it is a problem that can be ignored by the same page.
    let details = serde_json::to_value(order.details(&app, id)).unwrap();
    assert_eq!(details["problems"][0]["ignore"], "no-workshop-id");
    // Once active, the missing property is a warning of its own until ignored.
    order.take(&app, Side::Inactive, 0, None);
    let own = &order.troubles()[1];
    assert_eq!(own.len(), 1, "{own:?}");
    assert_eq!(own[0].key, "no-workshop-id");
    assert_eq!(order.list(Side::Active).flagged(flag::INCOMPLETE), 1);
    app.ignore_problem("Ann.Roads", "no-workshop-id", true);
    order.recheck(&app);
    assert!(order.troubles()[1].is_empty(), "{:?}", order.troubles()[1]);
    assert_eq!(order.list(Side::Active).flagged(flag::INCOMPLETE), 0);
    // The ignore is kept in RimStack's notes: a new app on the same folder stays quiet.
    app.settle_writes();
    drop(order);
    drop(app);
    let again = installed_app_again(&tmp);
    let mut order = LoadOrder::read(&again, true, None);
    order.set_filter("is:incomplete");
    assert_eq!(
        order.list(Side::Active).matching() + order.list(Side::Inactive).matching(),
        0
    );
}

fn installed_app_again(tmp: &tempfile::TempDir) -> App {
    App::new(
        tmp.path().join("home"),
        &tmp.path().join("settings"),
        &tmp.path().join("data"),
        rimstack_core::rimworld::paths::Overrides {
            game: Some(tmp.path().join("game")),
            config: Some(tmp.path().join("config")),
            workshop: Some(tmp.path().join("workshop")),
        },
    )
}

#[test]
fn a_kind_of_warning_kept_to_the_problems_panel_leaves_the_rows_and_errors_stay_marked() {
    let (tmp, app) = installed();
    // A need nothing installed meets is an error; no PublishedFileId.txt, a warning.
    let about = "<ModMetaData><packageId>Ann.Roads</packageId><name>Ann.Roads</name><supportedVersions><li>1.6</li></supportedVersions><modDependencies><li><packageId>gone.lib</packageId></li></modDependencies></ModMetaData>";
    std::fs::write(tmp.path().join("game/Mods/roads/About/About.xml"), about).unwrap();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let kinds: Vec<&str> = order.troubles()[1].iter().map(|t| t.kind.key()).collect();
    assert_eq!(kinds, ["needed-missing", "no-workshop-id"]);
    let warned = |order: &mut LoadOrder| {
        order.set_filter("is:warning");
        let matching = order.list(Side::Active).matching();
        order.set_filter("");
        matching
    };
    assert_eq!(order.errors_and_warnings(), (1, 1));
    assert_eq!(warned(&mut order), 1);
    app.show_in_list("no-workshop-id", false).unwrap();
    // An error kind named by hand is marked all the same.
    app.show_in_list("needed-missing", false).unwrap();
    order.recheck(&app);
    assert_eq!(order.errors_and_warnings(), (1, 0));
    assert_eq!(warned(&mut order), 0);
    let rows = order.rows(&app, Side::Active);
    let row = rows.iter().find(|r| r.mod_index == Some(1)).unwrap();
    assert_eq!(row.trouble, crate::workspace::load_order::Level::Error);
    assert_eq!(
        row.trouble_tip.to_string(),
        "Requires gone.lib (not installed)"
    );
    // The panel lists both, and says which one the rows leave out.
    let overview = serde_json::to_value(order.overview(&app)).unwrap();
    let groups: Vec<(&str, bool, usize)> = (overview["troubleGroups"].as_array().unwrap())
        .iter()
        .map(|g| {
            let lines = g["lines"].as_array().unwrap().len();
            (g["kind"].as_str().unwrap(), g["listed"] == true, lines)
        })
        .collect();
    assert_eq!(
        groups,
        [("needed-missing", true, 1), ("no-workshop-id", false, 1)]
    );
    assert_eq!(overview["warned"], 1);
    // Kept in the settings: a new app on the same folders leaves it out too.
    app.settle_writes();
    drop(order);
    drop(app);
    let again = installed_app_again(&tmp);
    let mut order = LoadOrder::read(&again, true, None);
    order.take(&again, Side::Inactive, 0, None);
    assert_eq!(order.errors_and_warnings(), (1, 0));
    again.show_in_list("no-workshop-id", true).unwrap();
    order.recheck(&again);
    assert_eq!(order.errors_and_warnings(), (1, 1));
}

#[test]
fn a_mod_made_for_another_game_version_offers_to_trust_it_once_active() {
    let (tmp, app) = installed();
    roads_made_for_an_older_game(&tmp);
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    let shown = |order: &mut LoadOrder| serde_json::to_value(order.details(&app, id)).unwrap();
    assert_eq!(shown(&mut order)["offerTrust"], false);
    order.take(&app, Side::Inactive, 0, None);
    let details = shown(&mut order);
    assert_eq!(details["offerTrust"], true, "{}", details["problems"]);
    assert_eq!(details["name"], "Ann.Roads");
}

#[test]
fn a_mod_made_for_another_game_version_is_marked_on_either_side_until_trusted() {
    let (tmp, app) = installed();
    roads_made_for_an_older_game(&tmp);
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    let marked = |order: &LoadOrder| {
        let rows = order.rows(&app, Side::Inactive);
        rows.iter()
            .any(|r| r.mod_id == Some(id) && r.outdated && r.made_for == "1.5")
    };
    assert!(marked(&order));
    app.set_version_ok(&[id], true);
    order.recheck(&app);
    assert!(!marked(&order));
    app.set_version_ok(&[id], false);
    order.recheck(&app);
    order.take(&app, Side::Inactive, 0, None);
    let active = order.rows(&app, Side::Active);
    assert!(
        active
            .iter()
            .any(|r| r.mod_id == Some(id) && r.made_for == "1.5")
    );
}

#[test]
fn the_outdated_flag_leaves_out_the_trusted_and_holds_with_version_warnings_off() {
    let (tmp, app) = installed();
    roads_made_for_an_older_game(&tmp);
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    let flagged = |order: &LoadOrder| order.list(Side::Inactive).flagged(flag::OUTDATED);
    assert_eq!(flagged(&order), 1);
    app.set_version_ok(&[id], true);
    order.recheck(&app);
    assert_eq!(flagged(&order), 0);
    app.set_version_ok(&[id], false);
    app.version_warnings(2).unwrap();
    order.recheck(&app);
    let marked = order.rows(&app, Side::Inactive);
    assert!(marked.iter().all(|r| !r.outdated), "no warning is shown");
    assert_eq!(flagged(&order), 1, "yet it is still not made for this game");
    assert_eq!(order.list(Side::Active).flagged(flag::OUTDATED), 0);
}

#[test]
fn saving_writes_the_load_order_and_marks_it_saved() {
    let (tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    order.save(&app).unwrap();
    let written = std::fs::read_to_string(tmp.path().join("config/Config/ModsConfig.xml")).unwrap();
    assert!(written.contains("<li>ann.roads</li>"));
    assert!(!app.session().is_dirty());
}

#[test]
fn a_list_saved_here_is_never_taken_for_one_written_outside() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let saving = order.to_save(&app).unwrap();

    app.write_list(&saving.file, &saving.written, &saving.expected)
        .unwrap();
    assert_eq!(app.stamps().mods_config, 0);
    let activated = app.dated(&saving.list, crate::workspace::now_secs());
    order.saved(&app, saving.list, activated);

    assert_eq!(app.stamps().mods_config, 0);
}

fn written_outside(tmp: &tempfile::TempDir, ids: &str) -> (std::path::PathBuf, String) {
    let file = tmp.path().join("config/Config/ModsConfig.xml");
    let text = format!("<ModsConfigData><activeMods>{ids}</activeMods></ModsConfigData>");
    std::fs::write(&file, &text).unwrap();
    (file, text)
}

#[test]
fn a_file_written_outside_is_not_saved_over_until_its_list_or_ours_is_kept() {
    let (tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let (file, text) = written_outside(&tmp, "<li>ludeon.rimworld</li><li>other.mod</li>");

    let refused = order.save(&app).unwrap_err();

    assert_eq!(
        refused,
        rimstack_core::rimworld::modsconfig::changed_outside()
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    assert!(app.session().is_dirty());

    order.keep_file(&app, false, app.list_on_disk());
    assert_eq!(app.session().current(), ["ludeon.rimworld", "ann.roads"]);
    order.save(&app).unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.contains("ann.roads") && !written.contains("other.mod"));
}

#[test]
fn taking_the_list_of_a_file_written_outside_leaves_nothing_to_save() {
    let (tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let (file, text) = written_outside(&tmp, "<li>ludeon.rimworld</li><li>other.mod</li>");

    assert_ne!(app.stamps().mods_config, 0);

    order.keep_file(&app, true, app.list_on_disk());

    assert_eq!(app.session().current(), ["ludeon.rimworld", "other.mod"]);
    assert!(!app.session().is_dirty());
    assert_eq!(app.stamps().mods_config, 0);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn every_row_has_a_key_of_its_own_and_a_mod_row_its_id() {
    let (tmp, app) = installed();
    roads_made_for_an_older_game(&tmp);
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let rows = order.rows(&app, Side::Active);
    let keys: std::collections::HashSet<_> = rows.iter().map(|r| r.key.clone()).collect();
    assert_eq!(keys.len(), rows.len());
    let roads = rows
        .iter()
        .find(|r| r.name.to_string() == "Ann.Roads")
        .unwrap();
    assert!(roads.mod_id.is_some() && roads.number == 2 && roads.outdated);
}

#[test]
fn a_mod_row_keeps_its_key_over_a_rescan_shown_or_not_and_each_copy_has_its_own() {
    let (tmp, app) = installed();
    std::fs::create_dir_all(tmp.path().join("workshop/123/About")).unwrap();
    std::fs::write(
        tmp.path().join("workshop/123/About/About.xml"),
        "<ModMetaData><packageId>Ann.Roads</packageId></ModMetaData>",
    )
    .unwrap();
    app.rescan();
    let keys = |order: &LoadOrder| {
        [Side::Active, Side::Inactive].map(|side| {
            let rows = order.rows(&app, side).into_iter();
            rows.map(|r| r.key).collect::<Vec<_>>()
        })
    };
    let shown = LoadOrder::read(&app, true, None);
    let before = keys(&shown);
    let folders = before[1].iter();
    let folders = folders.filter(|key| matches!(key, rows::RowKey::Installed(_, 0)));
    assert_eq!(folders.count(), 2);
    app.rescan();
    assert_eq!(keys(&shown), before);
    assert_eq!(keys(&LoadOrder::read(&app, true, None)), before);
}

#[test]
fn a_sort_of_a_list_in_order_moves_nothing_and_says_so() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    order.preview_sort(&app);
    assert!(!order.previewing());
    assert!(!order.sort_note.is_empty());
    let counted = order.sort_count().map(|count| count.count(&app));
    assert_eq!(counted.map(|counted| order.counted(counted)), Some(0));
}

#[test]
fn a_mod_of_the_newest_save_switched_off_says_what_removal_would_do() {
    let (tmp, app) = installed();
    // A mod defining things, and a textures-only one, both active and in the newest save.
    std::fs::create_dir_all(tmp.path().join("game/Mods/roads/Defs")).unwrap();
    std::fs::write(
        tmp.path().join("game/Mods/roads/Defs/Things.xml"),
        "<Defs><ThingDef><defName>Rock</defName></ThingDef></Defs>",
    )
    .unwrap();
    let about = "<ModMetaData><packageId>Ann.Pale</packageId><name>Pale</name></ModMetaData>";
    std::fs::create_dir_all(tmp.path().join("game/Mods/pale/About")).unwrap();
    std::fs::create_dir_all(tmp.path().join("game/Mods/pale/Textures")).unwrap();
    std::fs::write(tmp.path().join("game/Mods/pale/About/About.xml"), about).unwrap();
    std::fs::write(
        tmp.path().join("game/Mods/pale/Textures/rock.png"),
        [0, 0, 0, 0],
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("config/Config/ModsConfig.xml"),
        "<ModsConfigData><activeMods><li>ludeon.rimworld</li><li>ann.roads</li><li>ann.pale</li></activeMods></ModsConfigData>",
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("config/Saves")).unwrap();
    std::fs::write(
        tmp.path().join("config/Saves/Colony.rws"),
        "<savegame><meta><gameVersion>1.6.4871 rev600</gameVersion><modIds><li>ludeon.rimworld</li><li>ann.roads</li><li>ann.pale</li></modIds><modNames><li>Core</li><li>Ann.Roads</li><li>Pale</li></modNames></meta><game/></savegame>",
    )
    .unwrap();
    let mut order = LoadOrder::read(&app, true, None);
    order.settle(&app);
    let members = order.files_to_read(&app).unwrap();
    app.read_active_files(members);
    // While it stands on the active list its details say what removing it would do.
    use rimstack_core::mods::removal::Removal;
    let roads = (app.library().as_ref().as_ref().unwrap().0.ids())
        .find(|(_, m)| m.key().as_deref() == Some("ann.roads"))
        .unwrap()
        .0;
    let pale = (app.library().as_ref().as_ref().unwrap().0.ids())
        .find(|(_, m)| m.key().as_deref() == Some("ann.pale"))
        .unwrap()
        .0;
    assert_eq!(
        app.conflicts()
            .reading()
            .as_ref()
            .map(|found| found.removal.get(&roads)),
        Some(Some(&Removal::Defs(vec!["ThingDef".to_string()]))),
    );
    let said = order.details(&app, roads);
    assert_eq!(
        said.removal.as_ref().map(|s| s.to_string()),
        Some(
            "Removing it mid-save likely damages the save, which keeps what it defines: ThingDef"
                .to_string()
        ),
    );
    assert!(said.removal_harms);
    assert_eq!(
        order
            .details(&app, pale)
            .removal
            .as_ref()
            .map(|s| s.to_string()),
        Some(
            "Likely safe to remove mid-save: it changes how things look, not what they are."
                .to_string()
        ),
    );
    // Switched off, taking both out of the save is put in words, the damage first.
    let all: Vec<ModId> = (order.list(Side::Active).mods().iter())
        .filter(|m| m.id != "ludeon.rimworld")
        .filter_map(|m| m.installed)
        .collect();
    order.take_all(&app, Side::Active, &all, None);
    if let Some(members) = order.files_to_read(&app) {
        app.read_active_files(members);
    }
    let library = app.library();
    let (library, _) = library.as_ref().as_ref().unwrap();
    let switched_off: Vec<String> = app
        .session()
        .changes()
        .deactivated
        .iter()
        .map(|id| id.to_string())
        .collect();
    assert_eq!(
        order.left_save(&app, library, &switched_off).to_string(),
        "Taking Ann.Roads out of the newest save is likely to damage it. Taking Pale out of it is likely safe.",
    );
}

fn nothing_found() -> crate::workspace::Conflicts {
    crate::workspace::Conflicts {
        members: Vec::new(),
        overlaps: rimstack_core::mods::conflicts::overlaps(&[]),
        def_collisions: Vec::new(),
        scanned: Default::default(),
        xml_found: Default::default(),
        removal: Default::default(),
        assemblies: Default::default(),
        miscased: Default::default(),
    }
}

#[test]
fn a_scan_is_kept_unless_a_change_of_textures_overtook_it() {
    let (_tmp, app) = installed();
    app.keep_files_read(app.conflicts_generation(), nothing_found());
    assert!(app.conflicts().reading().is_some());
    let (_tmp, app) = installed();
    let generation = app.conflicts_generation();
    app.textures_changed();
    app.keep_files_read(generation, nothing_found());
    assert!(app.conflicts().reading().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn nothing_is_saved_while_the_game_runs() {
    let (tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let game = tmp.path().join("game/RimWorld");
    // A script: NixOS has no /bin/sleep. Its path stays on the shell's command line.
    std::fs::write(&game, "#!/bin/sh\nwhile :; do sleep 1; done\n").unwrap();
    let mut mode = std::fs::metadata(&game).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o755);
    std::fs::set_permissions(&game, mode).unwrap();
    let mut running = (0..50)
        .find_map(
            |_| match std::process::Command::new(&game).arg("30").spawn() {
                Err(e) if e.raw_os_error() == Some(26) => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    None
                }
                other => Some(other.unwrap()),
            },
        )
        .unwrap();
    let file = tmp.path().join("config/Config/ModsConfig.xml");
    let before = std::fs::read_to_string(&file).unwrap();

    let refused = order.save(&app);

    running.kill().unwrap();
    running.wait().unwrap();
    assert_eq!(
        refused.unwrap_err().kind(),
        rimstack_core::base::error::Kind::Refused
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    order.save(&app).unwrap();
}

fn with_a_mod_gone(workshop_names: &str) -> (tempfile::TempDir, App, LoadOrder) {
    let (tmp, app) = installed();
    std::fs::write(
        tmp.path().join("config/Config/ModsConfig.xml"),
        "<ModsConfigData><activeMods><li>gone.mod</li><li>ludeon.rimworld</li></activeMods></ModsConfigData>",
    )
    .unwrap();
    std::fs::create_dir_all(app.data_dir()).unwrap();
    let names = rimstack_core::rimworld::workshopdb::file_in(app.data_dir());
    std::fs::write(names, workshop_names).unwrap();
    let order = LoadOrder::read(&app, true, None);
    assert_eq!(order.list(Side::Active).mods()[0].id, "gone.mod");
    (tmp, app, order)
}

#[test]
fn a_mod_on_the_list_but_not_installed_gives_its_menu_its_id() {
    let (_tmp, app, order) = with_a_mod_gone("");
    let said = serde_json::to_value(order.not_installed(&app, Side::Active, 0)).unwrap();
    assert_eq!(said["packageId"], "gone.mod");
    assert_eq!(said["fixes"][0]["action"], "search");
    assert_eq!(said["resubscribe"], serde_json::json!([]));
    assert!(order.not_installed(&app, Side::Active, 1).is_none());
    assert!(order.not_installed(&app, Side::Inactive, 0).is_none());
}

#[test]
fn a_mod_not_installed_the_workshop_knows_offers_its_page_and_to_subscribe_again() {
    let (_tmp, app, order) = with_a_mod_gone("gone.mod\t123\tGone");
    let said = serde_json::to_value(order.not_installed(&app, Side::Active, 0)).unwrap();
    assert_eq!(said["name"], "Gone");
    assert_eq!(said["fixes"][0]["action"], "subscribe");
    assert_eq!(said["fixes"][0]["target"], "123");
    assert_eq!(said["resubscribe"], serde_json::json!(["123"]));
}

#[test]
fn a_mod_not_installed_taken_off_the_list_is_gone_from_both() {
    let (_tmp, app, mut order) = with_a_mod_gone("");
    order.take(&app, Side::Active, 0, None);
    assert_eq!(app.session().current(), ["ludeon.rimworld"]);
    let inactive: Vec<&str> = order
        .list(Side::Inactive)
        .mods()
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(inactive, ["ann.roads"]);
    assert!(order.undo(&app));
    assert_eq!(app.session().current(), ["gone.mod", "ludeon.rimworld"]);
}

#[test]
fn a_selection_is_carried_over_a_rescan_by_folder_and_a_mod_gone_leaves_it() {
    let (tmp, app) = installed();
    let old = LoadOrder::read(&app, true, None);
    let core = old.list(Side::Active).mods()[0].installed.unwrap();
    let was = roads(&old, Side::Inactive);
    app.rescan();
    let new = LoadOrder::read(&app, true, None);
    let same = old.same_mods_in(&new);
    let carried = new.carried(&same, &[was, core]);
    let (core_now, roads_now) = (same[&core], same[&was]);
    assert!(core_now != core && roads_now == roads(&new, Side::Inactive));
    assert_eq!(carried.ids.first(), Some(&roads_now));
    assert!(!carried.active);
    assert_eq!(carried.ids[1..], [core_now]);
    std::fs::remove_dir_all(tmp.path().join("game/Mods/roads")).unwrap();
    app.rescan();
    let newest = LoadOrder::read(&app, true, None);
    let gone = newest.carried(&new.same_mods_in(&newest), &[roads_now]);
    assert!(gone.ids.is_empty());
}

#[test]
#[ignore = "reads this machine's own install; RIMSTACK_TIME_HOME names a scratch folder"]
fn times_the_mods_tab_on_this_machines_install() {
    let Ok(scratch) = std::env::var("RIMSTACK_TIME_HOME") else {
        return;
    };
    let scratch = std::path::PathBuf::from(scratch);
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());
    let app = App::new(
        home,
        &scratch.join("settings"),
        &scratch.join("data"),
        Default::default(),
    );
    let time = |what: &str, f: &mut dyn FnMut()| {
        let runs = 5;
        let started = std::time::Instant::now();
        for _ in 0..runs {
            f();
        }
        eprintln!("{what}: {:?}", started.elapsed() / runs);
    };
    let started = std::time::Instant::now();
    let mut order = LoadOrder::read(&app, true, None);
    eprintln!("read: {:?}", started.elapsed());
    eprintln!(
        "mods: {} active, {} inactive",
        order.rows(&app, Side::Active).len(),
        order.rows(&app, Side::Inactive).len()
    );
    if std::env::var("RIMSTACK_TIME_ALL").is_ok() {
        let ids: Vec<ModId> = order
            .rows(&app, Side::Inactive)
            .iter()
            .filter(|r| !r.is_header)
            .filter_map(|r| r.mod_id)
            .collect();
        let started = std::time::Instant::now();
        order.take_all(&app, Side::Inactive, &ids, None);
        eprintln!("take_all {}: {:?}", ids.len(), started.elapsed());
        eprintln!("now {} active", order.rows(&app, Side::Active).len());
    }
    time("recheck", &mut || order.recheck(&app));
    time("refile", &mut || order.refile(&app));
    time("settle", &mut || order.settle(&app));
    time("rows both", &mut || {
        let _ = order.rows(&app, Side::Active);
        let _ = order.rows(&app, Side::Inactive);
    });
    time("overview", &mut || {
        let _ = order.overview(&app);
    });
    time("fresh", &mut || {
        let _ = order.fresh(&app, Side::Inactive);
    });
    time("in_conflict", &mut || {
        let _ = order.in_conflict(&app);
    });
    time("orders", &mut || {
        let _ = order.orders();
    });
    time("set_filter a", &mut || order.set_filter("a"));
    time("set_filter ''", &mut || order.set_filter(""));
    time("sync", &mut || order.sync(&app));
    let read_files = |what: &str, order: &LoadOrder| {
        let members = order.files_to_read(&app).unwrap_or_default();
        let started = std::time::Instant::now();
        app.read_active_files(members);
        eprintln!("{what}: {:?}", started.elapsed());
    };
    read_files("files read, first", &order);
    let added: Vec<ModId> = order
        .rows(&app, Side::Inactive)
        .iter()
        .filter(|r| !r.is_header)
        .filter_map(|r| r.mod_id)
        .take(5)
        .collect();
    order.take_all(&app, Side::Inactive, &added, None);
    read_files("files read, 5 mods added", &order);
    time("sort count", &mut || {
        let counted = order.sort_count().map(|count| count.count(&app));
        let _ = counted.map(|counted| order.counted(counted));
    });
    let preview = |what: &str, order: &mut LoadOrder| {
        let started = std::time::Instant::now();
        order.preview_sort(&app);
        eprintln!("{what}: {:?}", started.elapsed());
        order.drop_sort(&app);
    };
    preview("sort preview after the count", &mut order);
    preview("sort preview again", &mut order);
    time("rescan", &mut || app.rescan());
}

#[test]
fn tag_headings_can_be_hidden_and_the_tags_stay() {
    let (_tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    app.set_tags(&[id], "Travel, keep");
    order.sync(&app);
    let headings = |order: &LoadOrder| {
        let rows = order.rows(&app, Side::Inactive);
        rows.iter().filter(|row| row.is_sub).count()
    };
    assert_eq!(headings(&order), 1);
    let read = LoadOrder::settings_read(&app);
    app.keep_setting("tagHeadings", "off").unwrap();
    assert_ne!(LoadOrder::settings_read(&app), read);
    order.sync(&app);
    assert_eq!(headings(&order), 0);
    let roads = &order.list(Side::Inactive).mods()[0];
    assert_eq!(roads.tags, ["Travel", "keep"]);
    let category = roads.category;
    assert_eq!(order.list(Side::Inactive).subs(category), ["Travel"]);
    assert_eq!(order.details(&app, id).sub, "Travel");
}

#[test]
fn only_the_settings_the_lists_read_count_as_read() {
    let tmp = tempfile::tempdir().unwrap();
    let app = App::new(
        tmp.path().into(),
        &tmp.path().join("s"),
        &tmp.path().join("d"),
        Default::default(),
    );
    let before = LoadOrder::settings_read(&app);
    app.keep_setting("autoUpdates", "on").unwrap();
    assert_eq!(LoadOrder::settings_read(&app), before);
    app.keep_setting("replacementsIgnored", "111").unwrap();
    assert_ne!(LoadOrder::settings_read(&app), before);
    app.keep_setting("replacementsIgnored", "").unwrap();
    assert_eq!(LoadOrder::settings_read(&app), before);
    let dimmed = app.settings().switch(Switch::DimLeftOut);
    app.keep_setting("dimLeftOut", if dimmed { "off" } else { "on" })
        .unwrap();
    assert_ne!(LoadOrder::settings_read(&app), before);
}

#[test]
fn a_mod_the_games_list_has_twice_is_read_once_and_saved_once() {
    let (tmp, app) = installed();
    let file = tmp.path().join("config/Config/ModsConfig.xml");
    let twice = "<ModsConfigData><activeMods><li>ludeon.rimworld</li><li>ann.roads</li><li>ann.roads</li></activeMods></ModsConfigData>";
    std::fs::write(&file, twice).unwrap();
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    assert_eq!(keys(&order, Side::Active), ["ludeon.rimworld", "ann.roads"]);
    assert!(order.inactive.mods().is_empty());
    let mut troubles = order.troubles().iter().flatten();
    assert!(troubles.all(|t| t.key == "no-workshop-id"));
    assert!(app.session().is_dirty());
    order.save(&app).unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    assert_eq!(written.matches("ann.roads").count(), 1);
    assert!(!app.session().is_dirty());
}

#[test]
fn a_second_mod_of_an_active_package_id_stays_inactive() {
    let (tmp, app) = installed();
    let about = tmp.path().join("game/Mods/roads-again/About");
    std::fs::create_dir_all(&about).unwrap();
    let xml = "<ModMetaData><packageId>ann.roads</packageId><name>Roads again</name></ModMetaData>";
    std::fs::write(about.join("About.xml"), xml).unwrap();
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let ids: Vec<ModId> = order
        .inactive
        .mods()
        .iter()
        .filter_map(|m| m.installed)
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(order.kept_out(&ids).is_empty());
    order.take_all(&app, Side::Inactive, &ids, None);
    assert_eq!(app.session().current(), ["ludeon.rimworld", "ann.roads"]);
    let left = order.inactive.mods()[0].installed.unwrap();
    assert_eq!(order.kept_out(&[left]).len(), 1);
    order.take(&app, Side::Inactive, 0, None);
    assert_eq!(app.session().current(), ["ludeon.rimworld", "ann.roads"]);
    assert_eq!(order.inactive.mods().len(), 1);
}

#[test]
fn an_active_mod_bundling_harmony_is_warned_about_and_filtered() {
    let (tmp, app) = installed();
    std::fs::create_dir_all(tmp.path().join("game/Mods/roads/Assemblies")).unwrap();
    std::fs::write(
        tmp.path().join("game/Mods/roads/Assemblies/0Harmony.dll"),
        "not an assembly",
    )
    .unwrap();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let members = order.files_to_read(&app).unwrap();
    app.read_active_files(members);
    order.recheck(&app);
    let own = &order.troubles()[1];
    assert!(own.iter().any(|t| t.key == "assembly-harmony"), "{own:?}");
    order.set_filter("is:assemblies");
    assert_eq!(order.list(Side::Active).matching(), 1);
}

#[test]
fn a_load_folder_named_in_other_letter_case_is_warned_about_where_case_counts() {
    let (tmp, app) = installed();
    std::fs::create_dir_all(tmp.path().join("game/Mods/roads/Common")).unwrap();
    std::fs::write(
        tmp.path().join("game/Mods/roads/LoadFolders.xml"),
        "<loadFolders><v1.6><li>/</li><li>common</li></v1.6></loadFolders>",
    )
    .unwrap();
    let mut order = LoadOrder::read(&app, true, None);
    order.take(&app, Side::Inactive, 0, None);
    let members = order.files_to_read(&app).unwrap();
    app.read_active_files(members);
    order.recheck(&app);
    let told = order.troubles()[1]
        .iter()
        .any(|t| t.key == "loadfolders-case");
    let case_counts = !tmp.path().join("game/Mods/roads/common").is_dir();
    assert_eq!(told, case_counts, "{:?}", order.troubles()[1]);
}

#[test]
fn a_library_no_active_mod_needs_is_unused_until_one_does() {
    let (tmp, app) = installed();
    let add = |folder: &str, id: &str, needs: &str| {
        let about = tmp.path().join("game/Mods").join(folder).join("About");
        std::fs::create_dir_all(&about).unwrap();
        let deps = match needs {
            "" => String::new(),
            id => {
                format!("<modDependencies><li><packageId>{id}</packageId></li></modDependencies>")
            }
        };
        let xml = format!(
            "<ModMetaData><packageId>{id}</packageId><name>{id}</name>{deps}</ModMetaData>"
        );
        std::fs::write(about.join("About.xml"), xml).unwrap();
    };
    // Two mods needing it make it a library.
    add("lib", "a.lib", "");
    add("b", "a.b", "a.lib");
    add("c", "a.c", "a.lib");
    std::fs::write(
        tmp.path().join("config/Config/ModsConfig.xml"),
        "<ModsConfigData><activeMods><li>ludeon.rimworld</li><li>a.lib</li></activeMods></ModsConfigData>",
    )
    .unwrap();
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let unused = |order: &LoadOrder, side| order.list(side).matching();
    order.set_filter("is:unused");
    assert_eq!(unused(&order, Side::Active), 1);
    let b = order
        .list(Side::Inactive)
        .mods()
        .iter()
        .position(|m| m.id == "a.b");
    order.take(&app, Side::Inactive, b.unwrap(), None);
    order.recheck(&app);
    order.set_filter("is:unused");
    // With one needing it active, no list shows an unneeded library: an empty match
    // shows every mod dimmed, so the count is read instead of the rows.
    assert_eq!(unused(&order, Side::Active), 0);
    assert_eq!(unused(&order, Side::Inactive), 0);
}

#[test]
fn a_local_copy_has_the_page_of_the_workshop_item_it_is_known_by() {
    use rimstack_core::rimworld::workshopdb;
    let (tmp, app) = installed();
    let mut order = LoadOrder::read(&app, true, None);
    let id = roads(&order, Side::Inactive);
    let page = |order: &mut LoadOrder| {
        let said = serde_json::to_value(order.details(&app, id)).unwrap();
        (said["workshopPage"].clone(), said["steamPage"].clone())
    };
    assert_eq!(
        page(&mut order),
        (serde_json::Value::Null, serde_json::Value::Null)
    );
    // Known to the Workshop database by its package id.
    std::fs::write(workshopdb::file_in(app.data_dir()), "ann.roads\t555\tRoads").unwrap();
    assert_eq!(
        page(&mut order),
        (
            "https://steamcommunity.com/sharedfiles/filedetails/?id=555".into(),
            "steam://url/CommunityFilePage/555".into()
        )
    );
    // The item the copy names itself wins.
    let named = tmp.path().join("game/Mods/roads/About/PublishedFileId.txt");
    std::fs::write(named, "777\n").unwrap();
    assert_eq!(
        page(&mut order).0,
        "https://steamcommunity.com/sharedfiles/filedetails/?id=777"
    );
}

#[test]
fn an_inactive_mod_in_no_save_no_list_and_no_kept_order_is_unplayed() {
    let (tmp, app) = installed();
    let add = |folder: &str, id: &str| {
        let about = tmp.path().join("game/Mods").join(folder).join("About");
        std::fs::create_dir_all(&about).unwrap();
        std::fs::write(
            about.join("About.xml"),
            format!("<ModMetaData><packageId>{id}</packageId><name>{id}</name></ModMetaData>"),
        )
        .unwrap();
    };
    for (folder, id) in [("b", "a.b"), ("c", "a.c"), ("d", "a.d")] {
        add(folder, id);
    }
    std::fs::write(
        tmp.path().join("config/Config/ModsConfig.xml"),
        "<ModsConfigData><activeMods><li>ludeon.rimworld</li></activeMods></ModsConfigData>",
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("config/Saves")).unwrap();
    std::fs::write(
        tmp.path().join("config/Saves/old.rws"),
        "<savegame><meta><modIds><li>ludeon.rimworld</li><li>a.b_steam</li></modIds></meta></savegame>",
    )
    .unwrap();
    // A save names a.b (the game folds the _steam suffix away), a kept list a.c, a snapshot a.d.
    app.snapshot("history", &["a.d".to_string()]).unwrap();
    app.keep_list("mine", Some(vec!["a.c".to_string()]), false)
        .unwrap();
    app.rescan();
    let mut order = LoadOrder::read(&app, true, None);
    let unused = |order: &LoadOrder| order.list(Side::Inactive).matching();
    order.set_filter("is:unplayed");
    assert_eq!(unused(&order), 1, "only the unused fixture mod is unplayed");
    app.delete_list("mine");
    order.sync(&app);
    order.set_filter("is:unplayed");
    assert_eq!(unused(&order), 2);
}

#[test]
fn cleanup_names_which_selected_mods_steam_and_the_bin_take_and_their_sizes() {
    let (tmp, app) = installed();
    // A Workshop copy goes to Steam; the local fixture mod goes to the bin.
    std::fs::create_dir_all(tmp.path().join("workshop/42/About")).unwrap();
    std::fs::write(
        tmp.path().join("workshop/42/About/About.xml"),
        "<ModMetaData><packageId>Ann.Hats</packageId></ModMetaData>",
    )
    .unwrap();
    std::fs::write(tmp.path().join("workshop/42/file.pdb"), "x").unwrap();
    app.rescan();
    let order = LoadOrder::read(&app, true, None);
    let chosen: Vec<_> = order
        .list(Side::Inactive)
        .mods()
        .iter()
        .filter_map(|m| m.installed)
        .collect();
    let cleanup = order.cleanup(&app, &chosen);
    assert_eq!(
        (cleanup.unsubscribe, cleanup.bin.len()),
        (1, 1),
        "{cleanup:?}"
    );
    assert!(cleanup.unsubscribe_bytes > 0 && cleanup.bin_bytes > 0);
}
