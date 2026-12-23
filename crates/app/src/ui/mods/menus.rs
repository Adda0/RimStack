use super::Mods;
use crate::ui::menu::{self, Entry as Shown};
use crate::ui::notices;
use crate::ui::prompt::{self, Line, Question};
use crate::ui::text_field::TextField;
use crate::ui::theme::{CATEGORY_NAMES, SWATCHES, Theme, own_swatch};
use crate::words::put;
use crate::workspace::load_order::{Action, Binning, Clicked, Entry, Side};
use crate::workspace::upkeep::{BinKind, Line as AskLine};
use gpui::{AppContext, Context, Pixels, Point, Window};
use rimstack_core::base::sentence::Sentence;
use rimstack_core::mods::library::ModId;
use rimstack_core::mods::list::Category;
use rimstack_core::{say, say_n};

#[derive(Clone, Copy)]
pub enum Naming {
    NewSub,
    Tag,
    Group,
}

impl Mods {
    pub(super) fn open_folder(&mut self, id: ModId, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        let path = self
            .list
            .update(cx, |list, _| list.order.details(&app, id).path);
        if !path.is_empty() {
            cx.open_with_system(std::path::Path::new(&path));
        }
    }

    pub(super) fn row_menu(
        &mut self,
        side: Side,
        index: Option<usize>,
        mod_id: Option<ModId>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = index else {
            return;
        };
        if !self.list.read(cx).is_chosen(side, mod_id) {
            self.select(mod_id, side == Side::Active, cx);
        }
        let app = crate::ui::app(cx);
        let searches = !self.demo && !self.hunting;
        let copied = self.copied_tags.clone();
        let entries = self.list.update(cx, |list, _| {
            let clicked = Clicked {
                active: side == Side::Active,
                index,
                id: mod_id,
                selected: &list.selection,
                searches,
            };
            list.order.row_menu(&app, &clicked, &copied)
        });
        self.open_entries(entries, at, window, cx);
    }

    pub(super) fn sub_menu(
        &mut self,
        side: Side,
        row: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self
            .list
            .update(cx, |list, _| list.order.sub_menu(side == Side::Active, row));
        self.open_entries(entries, at, window, cx);
    }

    pub(super) fn category_menu(
        &mut self,
        category: Category,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let category = category as usize;
        let theme = cx.global::<Theme>().clone();
        let chosen = theme.appearance.swatch_of(category).map(str::to_string);
        let own = own_swatch(category).0;
        let current = chosen.clone().unwrap_or_else(|| own.to_string());
        let paint = move |name: &'static str| {
            move |_: &mut Window, cx: &mut gpui::App| {
                let painted = cx.global::<Theme>().appearance.painted(category, name);
                crate::ui::keep_appearance("categoryColours", &painted, cx);
            }
        };
        let mut entries = vec![Shown::Title(
            put(&Sentence::said(
                CATEGORY_NAMES[category.min(CATEGORY_NAMES.len() - 1)],
                Vec::new(),
            ))
            .into(),
        )];
        for (name, _, _) in SWATCHES {
            let mut text = put(&Sentence::said(name, Vec::new()));
            if name == current {
                text += "  ✓";
            }
            let mut item = menu::Entry::item(text, paint(name));
            if let Some(colour) = theme.swatch(name) {
                item = item.colour(colour);
            }
            entries.push(item.into());
        }
        entries.push(Shown::Line);
        entries.push(
            menu::Entry::item(put(&say!("Reset colour")), paint(""))
                .icon("undo-2")
                .off(chosen.is_none())
                .into(),
        );
        menu::open_at(at, entries, window, cx);
    }

    pub(super) fn open_entries(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = cx.global::<Theme>().clone();
        let me = cx.entity().downgrade();
        let shown: Vec<Shown> = entries
            .into_iter()
            .filter_map(|entry| {
                if let Some(title) = entry.title {
                    return Some(Shown::Title(put(&title).into()));
                }
                if entry.line {
                    return Some(Shown::Line);
                }
                let (text, action) = (entry.text?, entry.action?);
                let mut words = put(&text).to_string();
                if entry.ticked {
                    words.push_str("  ✓");
                }
                let me = me.clone();
                let action = std::rc::Rc::new(action);
                let mut item = menu::Entry::item(words, move |window, cx| {
                    let action = action.clone();
                    let _ = me.update(cx, |mods, cx| mods.run(&action, at, window, cx));
                })
                .off(entry.off);
                if !entry.icon.is_empty() {
                    item = item.icon(entry.icon);
                }
                if let Some(colour) = theme.swatch(entry.swatch) {
                    item = item.colour(colour);
                }
                if entry.danger {
                    item = item.danger();
                }
                if entry.pick {
                    item = item.pick();
                }
                Some(item.into())
            })
            .collect();
        menu::open_at(at, shown, window, cx);
    }

    fn run(
        &mut self,
        action: &Action,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::Paint { ids, name } => self.paint(ids.clone(), name, cx),
            Action::MoveSelected => self.move_selected(cx),
            Action::MoveAcross { active, index } => self.take(Side::of(*active), *index, None, cx),
            Action::OpenFolder { path } => cx.open_with_system(std::path::Path::new(path)),
            Action::OpenUrl { url } => cx.open_url(url),
            Action::CopyText { value } => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()))
            }
            Action::ApplyFix { mod_id, fix } => {
                self.apply_fix(*mod_id, fix.action, &fix.target, fix.page.is_some(), cx)
            }
            Action::Subscribe { workshop_id } => {
                crate::ui::navigate::go(crate::ui::navigate::Go::Subscribe(workshop_id.clone()), cx)
            }
            Action::CopyToLocal { ids, ask } => {
                let ids = ids.clone();
                let me = cx.entity().downgrade();
                ask_with(ask, false, window, cx, move |cx| {
                    let _ = me.update(cx, |mods, cx| mods.copy_to_local(ids, cx));
                });
            }
            Action::Redownload { mod_id, ask } => {
                let id = *mod_id;
                ask_with(ask, false, window, cx, move |cx| {
                    crate::ui::navigate::go(crate::ui::navigate::Go::Redownload(id), cx);
                });
            }
            Action::Unsubscribe { ids } => self.ask_unsubscribe_many(ids.clone(), window, cx),
            Action::FindConflicting { kept } => {
                crate::ui::navigate::go(crate::ui::navigate::Go::FindBroken(kept.clone()), cx)
            }
            Action::RestoreKept {
                mod_id,
                updated,
                ask,
            } => {
                let (id, updated) = (*mod_id, *updated);
                let me = cx.entity().downgrade();
                ask_with(ask, false, window, cx, move |cx| {
                    let _ = me.update(cx, |mods, cx| mods.restore_kept(id, updated, cx));
                });
            }
            Action::UpdateFromGit { mod_id } => {
                crate::ui::navigate::go(crate::ui::navigate::Go::UpdateFromGit(*mod_id), cx)
            }
            Action::Freeze { mod_id } => {
                crate::ui::navigate::go(crate::ui::navigate::Go::Freeze(*mod_id, None), cx)
            }
            Action::FollowUpdates { mod_id } => {
                crate::ui::navigate::go(crate::ui::navigate::Go::FollowUpdates(*mod_id), cx)
            }
            Action::FileUnder { ids } => {
                let ids = ids.clone();
                cx.defer_in(window, move |mods, window, cx| {
                    mods.category_choices(ids, at, window, cx)
                });
            }
            Action::PutInSub { ids, tag } => self.group(ids.clone(), tag, cx),
            Action::NewSub { ids } => {
                let naming = if ids.len() > 1 {
                    Naming::Group
                } else {
                    Naming::NewSub
                };
                self.ask_name(ids.clone(), naming, window, cx)
            }
            Action::GroupMenu { ids, tagged } => {
                self.open_group_menu(ids.clone(), tagged.clone(), window, cx)
            }
            Action::ColourMenu { mod_id, ids } => {
                self.open_colour_menu(*mod_id, ids.clone(), window, cx)
            }
            Action::Trust { ids, yes } => self.trust(ids.clone(), *yes, cx),
            Action::Bin { mods } => self.ask_bin(mods.clone(), window, cx),
            Action::BinAs {
                name,
                path,
                mod_id,
                kind,
                made,
            } => self.ask_bin_as((name, path, *mod_id), (*kind, *made), window, cx),
            Action::ToggleSub { active, row } => self.toggle_sub(Side::of(*active), *row, cx),
            Action::RemoveSub { active, row } => self.remove_sub(Side::of(*active), *row, cx),
            Action::DeleteSub { tag } => self.ask_delete_group(tag, window, cx),
            Action::CopyTags { tags } => self.copy_tags(tags.clone(), cx),
            Action::PasteTags { ids, add } => self.paste_tags(ids.clone(), *add, cx),
            Action::UnsubscribeMany { ids, megabytes } => {
                self.ask_bulk_unsubscribe(ids.clone(), *megabytes, window, cx)
            }
            Action::BinMany { ids, megabytes } => {
                self.ask_bulk_bin(ids.clone(), *megabytes, window, cx)
            }
        }
    }

    /// A problem's fix: done here when it can be, else the Workshop asked or its page opened.
    pub(super) fn apply_fix(
        &mut self,
        mod_id: Option<ModId>,
        action: &str,
        target: &str,
        page: bool,
        cx: &mut Context<Self>,
    ) {
        if self.list.read(cx).previewing() {
            return;
        }
        let app = crate::ui::app(cx);
        match action {
            "activate" => {
                let loaded = app.library();
                let found = loaded.as_ref().as_ref().ok().and_then(|(library, _)| {
                    let list = self.list.read(cx).order.list(Side::Inactive);
                    let id = list.mods().iter().filter_map(|m| m.installed).find(|id| {
                        library
                            .get(*id)
                            .and_then(|m| m.key())
                            .is_some_and(|k| k == target)
                    })?;
                    list.position_of(id)
                });
                drop(loaded);
                if let Some(at) = found {
                    self.take(Side::Inactive, at, None, cx);
                }
            }
            "deactivate" => {
                if let Ok(at) = target.parse::<usize>() {
                    self.take(Side::Active, at, None, cx);
                }
            }
            "trust" => {
                let ids = mod_id.into_iter().collect();
                self.trust(ids, true, cx);
            }
            "sort" => self.preview_sort(cx),
            "move" => {
                let Some((at, side)) = target.split_once(':') else {
                    return;
                };
                let (Ok(other), Some(id)) = (at.parse::<usize>(), mod_id) else {
                    return;
                };
                self.edit_list(cx, |list, _| {
                    list.order.move_next_to(&app, id, other, side == "after")
                });
                self.changed(cx);
            }
            "subscribe" => {
                let (app, target) = (app.clone(), target.to_string());
                crate::jobs::run(
                    "add missing mod to the download list",
                    cx,
                    move || app.add_missing_to_list(&target).note(),
                    |_, note, cx| {
                        if let Some((said, failed)) = note {
                            let tone = if failed {
                                notices::Tone::Err
                            } else {
                                notices::Tone::Ok
                            };
                            notices::say(put(&said), tone, cx);
                        }
                    },
                );
            }
            _ if page => {
                crate::ui::navigate::go(crate::ui::navigate::Go::Browse(target.to_string()), cx);
                crate::ui::navigate::go(
                    crate::ui::navigate::Go::Section(crate::ui::section::Section::Workshop),
                    cx,
                );
            }
            _ => crate::ui::open_page(&crate::ui::workshop_page(target), cx),
        }
    }

    /// The groups in a menu of their own, where the row menu's single entry was.
    pub(super) fn open_group_menu(
        &mut self,
        ids: Vec<ModId>,
        tagged: Vec<ModId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = menu::shown_at(cx);
        let app = crate::ui::app(cx);
        let copied = self.copied_tags.clone();
        let entries = self.list.update(cx, |list, _| {
            list.order.group_menu_for(&app, &ids, &tagged, &copied)
        });
        let Some(at) = at else { return };
        self.open_entries(entries, at, window, cx);
    }

    /// The swatches in a menu of their own, where the row menu's single entry was.
    pub(super) fn open_colour_menu(
        &mut self,
        mod_id: ModId,
        ids: Vec<ModId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = menu::shown_at(cx);
        let app = crate::ui::app(cx);
        let entries = self
            .list
            .update(cx, |list, _| list.order.colour_menu(&app, mod_id, &ids));
        let Some(at) = at else { return };
        self.open_entries(entries, at, window, cx);
    }

    pub(super) fn group(&mut self, ids: Vec<ModId>, name: &str, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        app.set_group(&ids, name);
        self.edit_list(cx, |list, _| list.order.sync(&app));
        self.show(cx);
    }

    pub(super) fn paint(&mut self, ids: Vec<ModId>, name: &str, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        app.set_colour(&ids, name);
        self.edit_list(cx, |list, _| list.order.sync(&app));
        self.show(cx);
    }

    pub(super) fn add_tag(&mut self, ids: Vec<ModId>, tag: &str, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        app.add_tag(&ids, tag);
        self.edit_list(cx, |list, _| list.order.sync(&app));
        self.show(cx);
        let said = say_n!(
            ids.len(),
            "Tagged {} mod: {}",
            "Tagged {} mods: {}",
            tag.to_string()
        );
        notices::say(put(&said), notices::Tone::Ok, cx);
    }

    pub(super) fn remove_sub(&mut self, side: Side, row: usize, cx: &mut Context<Self>) {
        let grouped = self
            .list
            .update(cx, |list, _| list.order.group_on(side, row));
        let Some((tag, ids)) = grouped else {
            return;
        };
        let app = crate::ui::app(cx);
        app.remove_tag(&ids, &tag);
        self.edit_list(cx, |list, _| list.order.sync(&app));
        self.show(cx);
    }

    /// Asks first: says how many mods are in the group before the tag comes off each.
    pub(super) fn ask_delete_group(
        &mut self,
        tag: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = crate::ui::app(cx);
        let count = app.group_size(tag);
        let me = cx.entity().downgrade();
        let tag = tag.to_string();
        prompt::ask(
            Question {
                title: put(&say!("Delete the group {}", tag.clone())),
                lines: vec![Line::Text(put(&say_n!(
                    count,
                    "{} mod is in it. It keeps its place in the load order and loses only this tag.",
                    "{} mods are in it. They keep their places in the load order and lose only this tag."
                )))],
                label: put(&say!("Delete the group")),
                danger: true,
                run: Box::new(move |_, cx| {
                    let _ = me.update(cx, |mods, cx| mods.delete_group(&tag, cx));
                }),
                second: None,
            },
            window,
            cx,
        );
    }

    fn delete_group(&mut self, tag: &str, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        if app.delete_group(tag) {
            self.edit_list(cx, |list, _| list.order.sync(&app));
            self.show(cx);
        }
    }

    fn restore_kept(&mut self, id: ModId, updated: u64, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        crate::jobs::run(
            "restore a kept copy",
            cx,
            move || {
                let restored = app.restore_kept_copy(id, updated);
                if restored.is_ok() {
                    app.rescan();
                }
                restored
            },
            |mods, restored, cx| {
                match restored {
                    Ok(_) => {
                        let said = say!("Restored; this copy now wins over the Workshop's one");
                        notices::say(put(&said), notices::Tone::Ok, cx);
                        mods.status.upkeep_problem = String::new();
                    }
                    Err(problem) => mods.status.upkeep_problem = crate::words::said_of(&problem),
                }
                cx.notify();
            },
        );
    }

    fn copy_to_local(&mut self, ids: Vec<ModId>, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        crate::jobs::run(
            "copy to the game folder",
            cx,
            move || {
                let copied = app.copy_to_local(&ids).err();
                app.rescan();
                copied
            },
            |mods, problem, cx| {
                mods.status.upkeep_problem = problem
                    .map(|p| crate::words::said_of(&p))
                    .unwrap_or_default();
                cx.notify();
            },
        );
    }

    /// A name typed for the mods: a new tag group for one, or for the mods chosen a tag added
    /// to each (`Naming::Tag`) or one to group them under.
    pub(super) fn ask_name(
        &mut self,
        ids: Vec<ModId>,
        naming: Naming,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = cx.global::<Theme>().clone();
        let field = cx.new(|cx| TextField::new(theme.body(), cx));
        let (me, typed, count) = (cx.entity().downgrade(), field.clone(), ids.len());
        let (title, label) = match naming {
            Naming::NewSub => (put(&say!("Create a group tag")), put(&say!("Create"))),
            Naming::Tag => (
                put(&say_n!(count, "Tag {} mod", "Tag {} mods")),
                put(&say!("Apply")),
            ),
            Naming::Group => (
                put(&say_n!(
                    count,
                    "Group {} mod by tag",
                    "Group {} mods by tag"
                )),
                put(&say!("Apply")),
            ),
        };
        prompt::ask(
            Question {
                title,
                lines: vec![Line::Field {
                    text: field,
                    placeholder: put(&say!("Name")),
                }],
                label,
                danger: false,
                run: Box::new(move |_, cx| {
                    let name = typed.read(cx).text().trim().to_string();
                    let _ = me.update(cx, |mods, cx| match naming {
                        Naming::Tag => mods.add_tag(ids, &name, cx),
                        Naming::NewSub | Naming::Group => mods.group(ids, &name, cx),
                    });
                }),
                second: None,
            },
            window,
            cx,
        );
    }

    pub(super) fn ask_bin(
        &mut self,
        mods: Vec<Binning>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let me = cx.entity().downgrade();
        let workshop = Line::Text(put(&say!(
            "If you stay subscribed to a Workshop mod, Steam will download it again."
        )));
        let (title, lines) = match mods.as_slice() {
            [one] => (
                put(&say!("Move {} to the bin?", one.name.clone())),
                vec![Line::Path(one.path.clone()), workshop],
            ),
            many => {
                let count = say_n!(many.len(), "{} mod", "{} mods");
                let names = many.iter().map(|m| Line::Text(m.name.clone()));
                (
                    put(&say!("Move {} to the bin?", put(&count))),
                    names.chain([workshop]).collect(),
                )
            }
        };
        let ids: Vec<ModId> = mods.iter().map(|m| m.mod_id).collect();
        prompt::ask(
            Question {
                title,
                lines,
                label: put(&say!("Move to the bin")),
                danger: true,
                run: Box::new(move |_, cx| {
                    let _ = me.update(cx, |mods, cx| mods.bin(ids, cx));
                }),
                second: None,
            },
            window,
            cx,
        );
    }

    fn bin(&mut self, ids: Vec<ModId>, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        crate::jobs::run(
            "move to the bin",
            cx,
            move || {
                let binned = app.bin_mods(&ids).err();
                app.rescan();
                binned
            },
            |_, problem, cx| {
                if let Some(problem) = problem {
                    notices::say(crate::words::said_of(&problem), notices::Tone::Err, cx)
                }
            },
        );
    }

    /// The mod's name, folder and id; how to delete it and the DDS textures RimStack made in
    /// it, for the question.
    pub(super) fn ask_bin_as(
        &mut self,
        (name, folder, id): (&str, &str, ModId),
        (kind, made): (BinKind, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = crate::ui::app(cx);
        // Only taking the DDS textures RimStack made leaves no mod wanting.
        let wanting = match kind {
            BinKind::DdsOnly => None,
            _ => {
                let said = self
                    .list
                    .update(cx, |list, _| list.order.left_wanting_said(&app, &[id]));
                (!said.is_empty()).then_some(Line::Text(put(&said)))
            }
        };
        let me = cx.entity().downgrade();
        prompt::ask(
            Question {
                title: put(&kind.title(name)),
                lines: [
                    Line::Path(folder.to_string()),
                    Line::Text(put(&kind.note(made))),
                ]
                .into_iter()
                .chain(wanting)
                .collect(),
                label: put(&kind.label()),
                danger: true,
                run: Box::new(move |_, cx| {
                    let _ = me.update(cx, |_, cx| {
                        let app = crate::ui::app(cx);
                        crate::jobs::run(
                            "delete a mod",
                            cx,
                            move || {
                                let binned = app.bin_as(id, kind);
                                if binned.is_ok() {
                                    app.rescan_soon();
                                }
                                binned
                            },
                            |mods, binned, cx| {
                                mods.status.upkeep_problem = crate::words::why_not(&binned);
                                cx.notify();
                            },
                        );
                    });
                }),
                second: None,
            },
            window,
            cx,
        );
    }

    fn ask_bulk_unsubscribe(
        &mut self,
        ids: Vec<ModId>,
        megabytes: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let targets = crate::ui::app(cx).unsubscribe_targets(&ids);
        let count = targets.len();
        let wanting = self.left_wanting(&ids, cx);
        prompt::ask(
            Question {
                title: put(&say_n!(
                    count,
                    "Unsubscribe {} Workshop mod",
                    "Unsubscribe {} Workshop mods"
                )),
                lines: [
                    Line::Text(put(&say!(
                        "Steam, which must be running, unsubscribes every one and deletes its folder"
                    ))),
                    Line::Text(put(&say!("Together {} MB on disk", megabytes))),
                ]
                .into_iter()
                .chain(wanting)
                .collect(),
                label: put(&say!("Unsubscribe")),
                danger: true,
                run: Box::new(move |_, cx| {
                    crate::ui::navigate::go(crate::ui::navigate::Go::Unsubscribe(targets), cx);
                }),
                second: None,
            },
            window,
            cx,
        );
    }

    fn ask_bulk_bin(
        &mut self,
        ids: Vec<ModId>,
        megabytes: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = ids.len();
        let wanting = self.left_wanting(&ids, cx);
        let me = cx.entity().downgrade();
        prompt::ask(
            Question {
                title: put(&say_n!(
                    count,
                    "Move {} mod to the bin",
                    "Move {} mods to the bin"
                )),
                lines: [
                    Line::Text(put(&say!("Together {} MB on disk", megabytes))),
                    Line::Text(put(&say!("The game's own mods and mods in use stay"))),
                ]
                .into_iter()
                .chain(wanting)
                .collect(),
                label: put(&say!("Move to the bin")),
                danger: true,
                run: Box::new(move |_, cx| {
                    let _ = me.update(cx, |mods, cx| {
                        mods.bin_many(ids, cx);
                    });
                }),
                second: None,
            },
            window,
            cx,
        );
    }

    fn bin_many(&mut self, ids: Vec<ModId>, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        crate::jobs::run(
            "delete selected mods",
            cx,
            move || {
                let binned = app.bin_mods(&ids);
                if binned.is_ok() {
                    app.rescan_soon();
                }
                binned
            },
            |mods, binned, cx| {
                mods.status.upkeep_problem = crate::words::why_not(&binned);
                cx.notify();
            },
        );
    }

    pub fn ask_bin_of(&mut self, id: ModId, window: &mut Window, cx: &mut Context<Self>) {
        let app = crate::ui::app(cx);
        let about = self.list.update(cx, |list, _| list.order.details(&app, id));
        let binning = Binning {
            mod_id: id,
            name: about.name,
            path: about.path,
        };
        self.ask_bin(vec![binning], window, cx);
    }

    pub fn ask_unsubscribe(&mut self, id: ModId, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_unsubscribe_many(vec![id], window, cx);
    }

    pub(super) fn ask_unsubscribe_many(
        &mut self,
        ids: Vec<ModId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = crate::ui::app(cx);
        let ids: Vec<_> = ids
            .into_iter()
            .filter(|id| app.workshop_id(*id).is_some())
            .collect();
        let targets = app.unsubscribe_targets(&ids);
        if targets.is_empty() {
            return;
        }
        let (title, lines) = match ids.as_slice() {
            [] => return,
            [id] => {
                let about = self
                    .list
                    .update(cx, |list, _| list.order.details(&app, *id));
                (
                    put(&say!("Unsubscribe from {}", about.name)),
                    vec![
                        Line::Text(put(&say!(
                            "Steam must be running. Unsubscribing deletes this mod folder."
                        ))),
                        Line::Path(about.path),
                    ],
                )
            }
            _ => (
                put(&say_n!(
                    ids.len(),
                    "Unsubscribe from {} mod",
                    "Unsubscribe from {} mods"
                )),
                vec![Line::Text(put(&say!(
                    "Steam must be running. Unsubscribing deletes these mod folders."
                )))],
            ),
        };
        let lines = lines
            .into_iter()
            .chain(self.left_wanting(&ids, cx))
            .collect();
        prompt::ask(
            Question {
                title,
                lines,
                label: put(&say!("Unsubscribe")),
                danger: true,
                run: Box::new(move |_, cx| {
                    crate::ui::navigate::go(crate::ui::navigate::Go::Unsubscribe(targets), cx);
                }),
                second: None,
            },
            window,
            cx,
        );
    }
}

impl Mods {
    /// "N active mods need it: …" for a confirmation before these leave, one line if any.
    fn left_wanting(&mut self, ids: &[ModId], cx: &mut Context<Self>) -> Option<Line> {
        let app = crate::ui::app(cx);
        let said = self
            .list
            .update(cx, |list, _| list.order.left_wanting_said(&app, ids));
        (!said.is_empty()).then_some(Line::Text(put(&said)))
    }
}

fn ask_with(
    ask: &crate::workspace::load_order::Ask,
    danger: bool,
    window: &mut Window,
    cx: &mut Context<Mods>,
    then: impl FnOnce(&mut gpui::App) + 'static,
) {
    let lines = ask
        .lines
        .iter()
        .map(|line| match line {
            AskLine::Said(said) => Line::Text(put(said)),
            AskLine::Path { path } => Line::Path(path.clone()),
        })
        .collect();
    prompt::ask(
        Question {
            title: put(&ask.title),
            lines,
            label: put(&ask.label),
            danger,
            run: Box::new(move |_, cx| then(cx)),
            second: None,
        },
        window,
        cx,
    );
}
