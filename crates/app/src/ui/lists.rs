use super::button::Btn;
use super::field::Field;
use super::menu::{self, Entry};
use super::notices;
use super::prompt::{self, Line, Question};
use super::text_field::{Entered, TextField};
use super::theme::{self, Theme};
use super::widgets::{TextSized, label, measure, watched};
use crate::changes::Changes;
use crate::ui::controls::Toggle;
use crate::words::put;
use crate::workspace::lists::{Comparison, HistoryLine, PastOrder, Snapshot};
use crate::workspace::logs::{clock, moment};
use gpui::{
    AnyElement, AppContext, Bounds, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use rimstack_core::base::error::Error;
use rimstack_core::kept::lists::Saved;
use rimstack_core::{say, say_n};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Lists,
    History,
    /// The load orders ModsConfig.xml held over time, newest first.
    Past,
    /// Two orders side by side: which mods each holds alone, and which moved.
    Compare,
}

/// The two orders a comparison card shows, and the groups read for them.
struct Comparing {
    left: String,
    right: String,
    /// None until the mods are read.
    groups: Option<Comparison>,
}

/// The orders the history card shows, read fresh while it is open.
struct PastShown {
    orders: Vec<PastOrder>,
}

const READS: Changes = Changes::LISTS.or(Changes::LANGUAGE);

/// The width of a line that cannot wrap: its parts and the gaps between them.
fn line(parts: &[Pixels]) -> Pixels {
    parts.iter().fold(Pixels::ZERO, |all, part| all + *part)
        + theme::GAP_SMALL * parts.len().saturating_sub(1) as f32
}

fn title_width(window: &Window, theme: &Theme, text: &str) -> Pixels {
    measure(window, theme, text, theme.title(), theme.semibold)
}

fn text_width(window: &Window, theme: &Theme, text: &str, size: Pixels) -> Pixels {
    measure(window, theme, text, size, FontWeight::NORMAL)
}

/// The width of a line that wraps: its widest button, the line taking it.
fn widest_button(buttons: &[Btn], window: &Window, theme: &Theme) -> Pixels {
    buttons
        .iter()
        .map(|button| button.width(window, theme))
        .fold(Pixels::ZERO, |most, wide| most.max(wide))
}

/// The key of the load order, the right side of every comparison until changed.
const CURRENT: &str = "current";

pub struct Lists {
    saved: Vec<Saved>,
    snapshots: Vec<Snapshot>,
    history: Vec<HistoryLine>,
    busy: bool,
    problem: String,
    clipboard_problem: String,
    file_problem: String,
    name: Entity<TextField>,
    /// The remembered `Keep the mods' settings too` choice.
    keep_settings: bool,
    open: Option<(Which, Bounds<Pixels>)>,
    lock_report: Option<rimstack_core::mods::lock::Report>,
    comparing: Option<Comparing>,
    past: Option<PastShown>,
    turn: usize,
    /// Closed, and drawn only while it fades out.
    fading: Option<(Which, Bounds<Pixels>)>,
    focus: FocusHandle,
    /// The card's first control, which the keys open on.
    keys: FocusHandle,
    before: Option<FocusHandle>,
    reading: crate::jobs::Lane,
}

impl Lists {
    pub fn new(demo: bool, cx: &mut Context<Self>) -> Self {
        let theme = cx.global::<Theme>().clone();
        let name = cx.new(|cx| TextField::new(theme.body(), cx));
        cx.subscribe(&name, |lists, _, _: &Entered, cx| lists.keep_typed(cx))
            .detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let mut lists = Self {
            saved: Vec::new(),
            snapshots: Vec::new(),
            history: Vec::new(),
            busy: false,
            problem: String::new(),
            clipboard_problem: String::new(),
            file_problem: String::new(),
            name,
            keep_settings: super::app(cx)
                .prefs()
                .get("Mods", "listWithSettings")
                .map(|kept| kept == "1")
                .unwrap_or(false),
            open: None,
            lock_report: None,
            comparing: None,
            past: None,
            turn: 0,
            fading: None,
            focus: cx.focus_handle(),
            keys: cx.focus_handle().tab_stop(false),
            before: None,
            reading: Default::default(),
        };
        if !demo {
            lists.hear(cx);
            lists.read(cx);
        }
        lists
    }

    fn hear(&self, cx: &mut Context<Self>) {
        super::hear(cx, READS, |lists: &mut Self, _, cx| lists.read(cx));
    }

    /// Kept lists for the layout checks, where `demo` reads none: seeded from the App the
    /// check built, in place of the background read `read` does.
    #[cfg(test)]
    pub(crate) fn kept_for_checks(&mut self, saved: Vec<Saved>) {
        self.saved = saved;
    }

    /// Every kept list's file is read and parsed: off the window's thread.
    fn read(&mut self, cx: &mut Context<Self>) {
        let app = super::app(cx);
        self.reading.run(
            "lists",
            cx,
            move |_| (app.saved_lists(), app.recent_snapshots(), app.history()),
            |lists, (saved, snapshots, history), cx| {
                (lists.saved, lists.snapshots, lists.history) = (saved, snapshots, history);
                cx.notify();
            },
        );
    }

    pub fn toggle(
        &mut self,
        which: Which,
        below: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open.is_some_and(|(open, _)| open == which) {
            return self.close(window, cx);
        }
        self.problem.clear();
        self.clipboard_problem.clear();
        self.file_problem.clear();
        self.open = Some((which, below));
        self.fading = None;
        self.turn = super::motion::opening();
        self.before = window.focused(cx);
        // The card's first control; a History with nothing to restore keeps the card itself.
        let reverts = self
            .history
            .iter()
            .any(|line| !line.restore.is_empty() || !line.bring_back.is_empty());
        let first = match (which, reverts) {
            (Which::Lists, _) | (Which::History, true) | (Which::Past, _) | (Which::Compare, _) => {
                self.keys.clone()
            }
            (Which::History, false) => self.focus.clone(),
        };
        window.focus(&first, cx);
        cx.notify();
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn keys_handle(&self) -> FocusHandle {
        self.keys.clone()
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn drawn(&self) -> bool {
        self.open.is_some() || self.fading.is_some()
    }

    pub fn is_open(&self, which: Which) -> bool {
        self.open.is_some_and(|(open, _)| open == which)
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.open.take();
        if super::motion::fades_out(cx) {
            self.fading = closed;
            let turn = self.turn;
            super::motion::after_fade(cx, move |lists: &mut Self, cx| {
                if lists.turn == turn && lists.fading.take().is_some() {
                    cx.notify();
                }
            });
        }
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    fn list_name(&self, cx: &gpui::App) -> String {
        super::around::around(cx).read(cx).list_name.clone()
    }

    /// The load order now goes by `name`; "" when it has none.
    fn go_by(&self, name: &str, cx: &mut Context<Self>) {
        match super::app(cx).keep_pref("Mods", "listName", name) {
            Ok(()) => super::around::change(cx, |around| around.list_name = name.to_string()),
            Err(problem) => notices::say(crate::words::said_of(&problem), notices::Tone::Err, cx),
        }
        cx.notify();
    }

    fn use_ids(
        &mut self,
        ids: Vec<String>,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        super::navigate::go(super::navigate::Go::TakeList(ids), cx);
        self.go_by(name, cx);
        self.close(window, cx);
    }

    /// The saved list without its kept settings.
    fn use_saved(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ids) = super::app(cx).list_named(name) {
            self.use_ids(ids, name, window, cx);
        } else {
            self.close(window, cx);
        }
    }

    /// Asks whether the mod settings kept with `name` take the current ones' place.
    fn ask_use_settings(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (me, only) = (cx.entity().downgrade(), cx.entity().downgrade());
        let (asked, only_name) = (name.to_string(), name.to_string());
        prompt::ask(
            Question {
                title: put(&say!(
                    "Use the mod settings kept with {} too?",
                    asked.clone()
                )),
                lines: vec![Line::Text(put(&say!(
                    "The current settings of those mods are set aside, then the kept ones take their place"
                )))],
                label: put(&say!("Use them too")),
                danger: false,
                run: Box::new(move |window, cx| {
                    let _ = me.update(cx, |lists, cx| lists.use_with_settings(&asked, window, cx));
                }),
                second: Some((
                    put(&say!("Only the list")),
                    Box::new(move |window, cx| {
                        let _ =
                            only.update(cx, |lists, cx| lists.use_saved(&only_name, window, cx));
                    }),
                )),
            },
            window,
            cx,
        );
    }

    /// The saved list with its kept settings; off the window's thread.
    fn use_with_settings(&mut self, name: &str, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (app, name) = (super::app(cx), name.to_string());
        let asked = name.clone();
        self.busy = true;
        crate::jobs::run(
            "list settings",
            cx,
            move || app.use_list_settings(&asked),
            move |lists, done: Result<(), Error>, cx| {
                lists.busy = false;
                match done {
                    Ok(()) => match super::app(cx).list_named(&name) {
                        Some(ids) => {
                            super::navigate::go(super::navigate::Go::TakeList(ids), cx);
                            lists.go_by(&name, cx);
                            lists.open = None;
                        }
                        None => lists.open = None,
                    },
                    Err(problem) => lists.problem = crate::words::said_of(&problem),
                }
                cx.notify();
            },
        );
    }

    /// The order `key` beside the load order, the card opening where the lists did.
    fn compare(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let below = self.open.map_or_else(Bounds::default, |(_, below)| below);
        self.comparing = Some(Comparing {
            left: key.to_string(),
            right: CURRENT.to_string(),
            groups: None,
        });
        self.toggle(Which::Compare, below, window, cx);
        self.compare_again(cx);
    }

    /// The comparison card's groups, read anew: off the window's thread.
    fn compare_again(&mut self, cx: &mut Context<Self>) {
        let Some((left, right)) = self
            .comparing
            .as_ref()
            .map(|comparing| (comparing.left.clone(), comparing.right.clone()))
        else {
            return;
        };
        let app = super::app(cx);
        let asked = (left.clone(), right.clone());
        crate::jobs::run(
            "list compared",
            cx,
            move || app.compare_orders(&asked.0, &asked.1),
            move |lists, groups, cx| {
                let Some(comparing) = &mut lists.comparing else {
                    return;
                };
                if comparing.left != left || comparing.right != right {
                    return;
                }
                comparing.groups = Some(groups);
                cx.notify();
            },
        );
    }

    /// The menu of every order, putting the one picked on the `left` side or the right.
    fn choose_order(
        &mut self,
        left: bool,
        below: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = super::app(cx);
        let me = cx.entity().downgrade();
        let entries: Vec<Entry> = app
            .order_choices()
            .into_iter()
            .map(|choice| {
                if choice.pick {
                    let (me, key) = (me.clone(), choice.key);
                    Entry::item(put(&choice.text), move |_, cx| {
                        let _ = me.update(cx, |lists, cx| {
                            if let Some(comparing) = lists.comparing.as_mut() {
                                if left {
                                    comparing.left = key.clone();
                                } else {
                                    comparing.right = key.clone();
                                }
                            }
                            lists.compare_again(cx);
                        });
                    })
                    .into()
                } else {
                    Entry::Title(put(&choice.title).into())
                }
            })
            .collect();
        menu::open(below, entries, window, cx);
    }

    /// The left order's mods the load order lacks join its end, in its order; nothing else
    /// moves.
    fn merge_missing(&mut self, cx: &mut Context<Self>) {
        let Some(groups) = self
            .comparing
            .as_ref()
            .and_then(|shown| shown.groups.as_ref())
        else {
            return;
        };
        if groups.addable.is_empty() {
            return;
        }
        super::navigate::go(
            super::navigate::Go::ActivateMods(groups.addable.clone()),
            cx,
        );
        self.compare_again(cx);
    }

    /// The load orders ModsConfig.xml held over time, newest first, read fresh
    /// each time: the card opens where the lists did.
    fn show_past(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let below = self.open.map_or_else(Bounds::default, |(_, below)| below);
        self.past = Some(PastShown { orders: Vec::new() });
        self.toggle(Which::Past, below, window, cx);
        self.past_again(cx);
    }

    fn past_again(&mut self, cx: &mut Context<Self>) {
        let app = super::app(cx);
        crate::jobs::run(
            "past orders",
            cx,
            move || app.past_orders(),
            move |lists, orders, cx| {
                if let Some(shown) = &mut lists.past {
                    shown.orders = orders;
                    cx.notify();
                }
            },
        );
    }

    /// Keeps the order `at` in the history as a saved list named by its time.
    fn keep_past(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let app = super::app(cx);
        let Some(ids) = app.past_order(at) else {
            return;
        };
        let Some(shown) = &self.past else {
            return;
        };
        let Some(order) = shown.orders.get(at) else {
            return;
        };
        let name = moment(order.time);
        let kept = app.keep_list(&name, Some(ids), false);
        match kept {
            Ok(()) => {
                notices::say(put(&say!("Kept as {}", name)), notices::Tone::Ok, cx);
                self.close(window, cx);
            }
            Err(problem) => notices::say(crate::words::said_of(&problem), notices::Tone::Err, cx),
        }
    }

    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_problem.clear();
        let name = match self.list_name(cx) {
            name if name.is_empty() => "ModsConfig".to_string(),
            name => name.replace(['/', '\\', ':'], "_"),
        };
        let home = std::env::home_dir().unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&home, Some(&format!("{name}.xml")));
        cx.spawn_in(window, async move |lists, cx| {
            let Ok(Ok(Some(file))) = chosen.await else {
                return;
            };
            let _ = lists.update(cx, |_, cx| {
                let app = super::app(cx);
                let active = super::order::read(cx).active.to_vec();
                crate::jobs::run(
                    "list written to a file",
                    cx,
                    move || app.export_list(&file, &active),
                    |lists, written, cx| {
                        match written {
                            Ok(file) => {
                                lists.open = None;
                                let said = say!("Load order saved to {}", file.display());
                                notices::say(put(&said), notices::Tone::Ok, cx);
                            }
                            Err(problem) => {
                                lists.file_problem = crate::words::said_of(&problem);
                            }
                        }
                        cx.notify();
                    },
                );
            });
        })
        .detach();
    }

    /// Asks where the list goes, offering `suggest` in the user's own folder, and writes it.
    fn export_as(&mut self, suggest: &str, window: &mut Window, cx: &mut Context<Self>) {
        let home = super::app(cx).home_dir().to_path_buf();
        let chosen = cx.prompt_for_new_path(&home, Some(suggest));
        self.close(window, cx);
        cx.spawn_in(window, async move |lists, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let _ = lists.update(cx, |lists, cx| lists.write_list(path, cx));
        })
        .detach();
    }

    fn write_list(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let (app, active) = (super::app(cx), (*super::order::read(cx).active).clone());
        crate::jobs::run(
            "list export",
            cx,
            move || app.export_shared(&active, &path),
            |_, done, cx| match done {
                Ok((at, count, what)) => {
                    let counted = say_n!(count, "One active mod", "{} active mods");
                    let note = say!(
                        "{} as {} in {}",
                        counted.inside(),
                        what.inside(),
                        at.display()
                    );
                    notices::say(put(&note), notices::Tone::Ok, cx);
                }
                Err(problem) => {
                    notices::say(crate::words::said_of(&problem), notices::Tone::Err, cx)
                }
            },
        );
    }

    /// Asks where the lockfile goes, then writes the load order and its versions there.
    fn lock_write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let home = super::app(cx).home_dir().to_path_buf();
        let chosen = cx.prompt_for_new_path(&home, Some("loadorder.lock.json"));
        self.close(window, cx);
        cx.spawn_in(window, async move |lists, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let _ = lists.update(cx, |lists, cx| lists.write_lock(path, cx));
        })
        .detach();
    }

    fn write_lock(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let app = super::app(cx);
        crate::jobs::run(
            "lockfile",
            cx,
            move || app.write_lockfile(&path),
            |_, done, cx| match done {
                Ok(()) => notices::say(
                    put(&say!("The load order written as a lockfile")),
                    notices::Tone::Ok,
                    cx,
                ),
                Err(problem) => {
                    notices::say(crate::words::said_of(&problem), notices::Tone::Err, cx)
                }
            },
        );
    }

    fn lock_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(put(&say!("Choose the lockfile…")).into()),
        });
        self.close(window, cx);
        cx.spawn_in(window, async move |lists, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = lists.update(cx, |lists, cx| lists.check_lock(path, cx));
        })
        .detach();
    }

    fn check_lock(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let app = super::app(cx);
        crate::jobs::run(
            "lockfile check",
            cx,
            move || app.check_lockfile(&path),
            |lists, checked, cx| match checked {
                Ok(report) => lists.report_lock(report, cx),
                Err(problem) => {
                    lists.problem = crate::words::said_of(&problem);
                    cx.notify();
                }
            },
        );
    }

    fn report_lock(&mut self, report: rimstack_core::mods::lock::Report, cx: &mut Context<Self>) {
        self.lock_report = Some(report);
        cx.notify();
    }

    /// Asks for a RimSort, RimPy or text list file and makes it the load order.
    fn use_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(put(&say!("Choose the list file…")).into()),
        });
        self.close(window, cx);
        cx.spawn_in(window, async move |lists, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = lists.update(cx, |lists, cx| lists.read_file(path, cx));
        })
        .detach();
    }

    /// Kept off the window's thread, whatever kind of list file it is.
    fn read_file(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        crate::jobs::run(
            "list file",
            cx,
            move || rimstack_core::mods::share_file::file(&path),
            |lists, read, cx| match read {
                Ok(ids) if ids.is_empty() => {
                    lists.problem = put(&say!("No mod found in that file"));
                    cx.notify();
                }
                Ok(ids) => {
                    super::navigate::go(super::navigate::Go::TakeList(ids), cx);
                    lists.go_by("", cx);
                    lists.open = None;
                }
                Err(problem) => {
                    lists.problem = crate::words::said_of(&problem);
                    cx.notify();
                }
            },
        );
    }

    /// Kept off the window's thread; `typed`: the name field is emptied once it is.
    fn keep(&mut self, name: &str, typed: bool, cx: &mut Context<Self>) {
        let (app, name) = (super::app(cx), name.trim().to_string());
        let asked = name.clone();
        let with_settings = self.keep_settings;
        crate::jobs::run(
            "list kept",
            cx,
            move || app.keep_list(&asked, None, with_settings),
            move |lists, kept, cx| {
                lists.problem = crate::words::why_not(&kept);
                if kept.is_ok() {
                    lists.go_by(&name, cx);
                    if typed {
                        lists.name.update(cx, |field, cx| field.set_text("", cx));
                    }
                }
                cx.notify();
            },
        );
    }

    fn keep_typed(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_string();
        if !name.is_empty() {
            self.keep(&name, true, cx);
        }
    }

    fn start_fresh(&mut self, with_expansions: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ids = super::app(cx).fresh_list(with_expansions);
        self.use_ids(ids, "", window, cx);
    }

    pub(crate) fn use_copied(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        self.clipboard_problem.clear();
        self.busy = true;
        let app = super::app(cx);
        crate::jobs::run(
            "copied list",
            cx,
            move || app.ids_in_copied(&text),
            |lists, read: Result<Vec<String>, Error>, cx| {
                lists.busy = false;
                match read {
                    Ok(ids) if ids.is_empty() => {
                        lists.clipboard_problem = put(&say!("No mod found on the clipboard"))
                    }
                    Ok(ids) => {
                        super::navigate::go(super::navigate::Go::TakeList(ids), cx);
                        lists.go_by("", cx);
                        lists.open = None;
                    }
                    Err(problem) => lists.clipboard_problem = crate::words::said_of(&problem),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_problem.clear();
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(put(&say!("Import list…")).into()),
        });
        cx.spawn_in(window, async move |lists, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            if let Some(file) = paths.into_iter().next() {
                let _ = lists.update(cx, |lists, cx| lists.take_file(file, cx));
            }
        })
        .detach();
    }

    pub(crate) fn take_file(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let app = super::app(cx);
        crate::jobs::run(
            "list read from a file",
            cx,
            move || app.ids_in_file(&file),
            |lists, read: Result<Vec<String>, Error>, cx| {
                match read {
                    Ok(ids) => {
                        super::navigate::go(super::navigate::Go::TakeList(ids), cx);
                        lists.go_by("", cx);
                        lists.open = None;
                    }
                    Err(problem) => lists.file_problem = crate::words::said_of(&problem),
                }
                cx.notify();
            },
        );
    }

    fn share(&mut self, cx: &mut Context<Self>) {
        let page = super::app(cx).rentry_page(&super::order::read(cx).active);
        if self.busy {
            return;
        }
        if page.is_empty() {
            self.clipboard_problem = put(&say!("There is no load order to share"));
            return cx.notify();
        }
        self.clipboard_problem.clear();
        self.busy = true;
        let app = super::app(cx);
        crate::jobs::run(
            "rentry publish",
            cx,
            move || app.publish_list(&page),
            |lists, published, cx| {
                lists.busy = false;
                match published {
                    Ok(page) => {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(page.url.clone()));
                        let note = say!(
                            "Link copied ({}). Save this edit code now ({}). RimStack does not keep it.",
                            page.url,
                            page.edit_code
                        );
                        notices::say(put(&note), notices::Tone::Ok, cx);
                    }
                    Err(problem) => lists.clipboard_problem = crate::words::said_of(&problem),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub(crate) fn write_a_lockfile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lock_write(window, cx);
    }

    pub(crate) fn check_a_lockfile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lock_read(window, cx);
    }

    fn ask_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        prompt::ask(
            Question {
                title: put(&say!("Share on Rentry.co")),
                lines: vec![Line::Text(put(&say!(
                    "Anyone with the link can see your load order. Keep the edit code after publishing. RimStack does not save it."
                )))],
                label: put(&say!("Publish")),
                danger: false,
                run: Box::new(move |_, cx| {
                    let _ = me.update(cx, |lists, cx| lists.share(cx));
                }),
                second: None,
            },
            window,
            cx,
        );
    }

    pub(super) fn revert(
        &mut self,
        line: &HistoryLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = super::app(cx);
        if !line.restore.is_empty() {
            if let Some(ids) = app.snapshot_named(&line.restore) {
                super::navigate::go(super::navigate::Go::TakeList(ids), cx);
            }
        } else if !line.undo.is_empty() || !line.bring_back.is_empty() {
            let (undo, folder) = (line.undo.clone(), line.bring_back.clone());
            crate::jobs::run(
                "bring textures back",
                cx,
                move || match undo.is_empty() {
                    true => app.unhide_folder(std::path::Path::new(&folder)),
                    false => app.undo_kept_textures(&undo),
                },
                |_: &mut Self, done, cx| match done {
                    Ok(()) => notices::say(put(&say!("Textures restored")), notices::Tone::Ok, cx),
                    Err(problem) => {
                        notices::say(crate::words::said_of(&problem), notices::Tone::Err, cx)
                    }
                },
            );
        }
        self.close(window, cx);
    }

    fn title(theme: &Theme, text: String) -> gpui::Div {
        label(theme, theme.title(), theme.colours.ink, text).font_weight(theme.semibold)
    }

    fn lists_popup(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Pixels) {
        let mut widest = Pixels::ZERO;
        let c = &theme.colours;
        let current = self.list_name(cx);
        let row = |d: gpui::Div| {
            d.flex()
                .items_center()
                .gap(theme::GAP_SMALL)
                .h(theme.sized(28.))
        };
        let saved_lists = put(&say!("Saved lists"));
        let new = Btn::new("new-list", put(&say!("New")))
            .keys(self.keys.clone())
                        .icon("plus")
                        .tip(put(&say!("Start with RimWorld alone or include its expansions. Undo restores your previous list.")))
                        .pops({
                            let me = cx.entity().downgrade();
                            move |below, window, cx| {
                                let (only, both) = (me.clone(), me.clone());
                                let entries: Vec<Entry> = vec![
                                    Entry::item(put(&say!("Base game only")), move |window, cx| {
                                        let _ = only.update(cx, |lists, cx| lists.start_fresh(false, window, cx));
                                    })
                                    .into(),
                                    Entry::item(put(&say!("Base game and DLC")), move |window, cx| {
                                        let _ = both.update(cx, |lists, cx| lists.start_fresh(true, window, cx));
                                    })
                                    .into(),
                                ];
                                menu::open(below, entries, window, cx);
                            }
                        });
        widest = widest.max(line(&[
            title_width(window, theme, &saved_lists),
            new.width(window, theme),
        ]));
        let mut shown = vec![
            div()
                .flex()
                .items_center()
                .gap(theme::GAP_SMALL)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Self::title(theme, saved_lists)),
                )
                .child(new)
                .into_any_element(),
        ];
        if self.saved.is_empty() {
            let none = put(&say!("None"));
            widest = widest.max(text_width(window, theme, &none, theme.body()));
            shown.push(label(theme, theme.body(), c.ink2, none).into_any_element());
        }
        for (at, saved) in self.saved.iter().enumerate() {
            let name = saved.name.clone();
            let (kept, used, deleted, compared) =
                (name.clone(), name.clone(), name.clone(), name.clone());
            let holds_settings = saved.settings;
            let update = Btn::new(
                ("update-list", at),
                if current == name {
                    put(&say!("Update"))
                } else {
                    String::new()
                },
            )
            .icon("save")
            .tip(put(&say!(
                "Overwrite {} with the current load order",
                name.clone()
            )))
            .on_click(cx.listener(move |lists, _, _, cx| {
                lists.keep(&kept, false, cx);
            }));
            let counted = put(&say_n!(saved.mods, "{} mod", "{} mods"));
            let use_list = Btn::new(("use-list", at), put(&say!("Use"))).on_click(cx.listener(
                move |lists, _, window, cx| {
                    if holds_settings {
                        lists.ask_use_settings(&used, window, cx);
                    } else if let Some(ids) = super::app(cx).list_named(&used) {
                        lists.use_ids(ids, &used, window, cx);
                    } else {
                        lists.close(window, cx);
                    }
                },
            ));
            let delete = Btn::new(("delete-list", at), "")
                .icon("trash-2")
                .tip(put(&say!("Delete {}", name.clone())))
                .on_click(move |_, _, cx| super::app(cx).delete_list(&deleted));
            let settings = put(&say!("settings kept"));
            let compare = Btn::new(("compare-width", at), put(&say!("Compare")));
            widest = widest.max(line(&[
                text_width(window, theme, &name, theme.body()),
                text_width(window, theme, &settings, theme.small()),
                text_width(window, theme, &counted, theme.small()),
                update.width(window, theme),
                use_list.width(window, theme),
                compare.width(window, theme),
                delete.width(window, theme),
            ]));

            shown.push(
                row(div())
                    .child(
                        div().flex_1().min_w_0().child(watched(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .sized_text(theme, theme.body())
                                .text_color(c.ink),
                            SharedString::from(name.clone()),
                            name.clone(),
                            true,
                        )),
                    )
                    .when(holds_settings, |row| {
                        row.child(
                            super::tip::tipped(
                                div()
                                    .id(("list-holds-settings", at))
                                    .sized_text(theme, theme.small())
                                    .text_color(c.ink3)
                                    .child(put(&say!("settings kept"))),
                                put(&say!(
                                    "The mods' settings are kept with this list; using it offers them"
                                ))
                                .into(),
                            ),
                        )
                    })
                    .child(
                        Btn::new(("compare-list", at), put(&say!("Compare")))
                            .tip(put(&say!(
                                "Shows the mods {} and the load order hold apart or in a different order, and merges the missing ones",
                                compared.clone()
                            )))
                            .on_click(cx.listener(move |lists, _, window, cx| {
                                lists.compare(&format!("list:{compared}"), window, cx);
                            })),
                    )
                    .child(label(theme, theme.small(), c.ink3, counted))
                    .child(update)
                    .child(use_list)
                    .child(delete)
                    .into_any_element(),
            );
        }
        shown.push(div().h(px(1.)).bg(c.line).into_any_element());
        let typed = !self.name.read(cx).text().trim().is_empty();
        let keep = Btn::new("keep-list", put(&say!("Save list")))
            .icon("save")
            .enabled(typed)
            .on_click(cx.listener(|lists, _, _, cx| lists.keep_typed(cx)));
        widest = widest.max(keep.width(window, theme));
        shown.push(
            div()
                .flex()
                .items_center()
                .gap(theme::GAP_SMALL)
                .child(
                    div().flex_1().min_w_0().child(
                        Field {
                            id: "list-name",
                            text: &self.name,
                            icon: "",
                            placeholder: put(&say!("List name")),
                            found: None,
                            keys: None,
                        }
                        .render(theme, window, cx),
                    ),
                )
                .child(keep)
                .into_any_element(),
        );
        shown.push(
            div()
                .flex()
                .items_center()
                .gap(theme::GAP_SMALL)
                .child(
                    Toggle::new(
                        "keep-list-settings",
                        self.keep_settings,
                        put(&say!("Keep the mods' settings too")),
                    )
                    .on_flip(crate::ui::act(
                        cx,
                        |lists: &mut Self, on: bool, _, cx| {
                            lists.keep_settings = on;
                            let kept = match super::app(cx).keep_pref(
                                "Mods",
                                "listWithSettings",
                                if on { "1" } else { "0" },
                            ) {
                                Ok(()) => None,
                                Err(problem) => Some(crate::words::said_of(&problem)),
                            };
                            if let Some(said) = kept {
                                notices::say(said, notices::Tone::Err, cx);
                            }
                            cx.notify();
                        },
                    )),
                )
                .into_any_element(),
        );
        let wrapped = |text: String, colour| {
            div()
                .sized_text(theme, theme.body())
                .text_color(colour)
                .child(text)
                .into_any_element()
        };
        if !self.problem.is_empty() {
            shown.push(wrapped(self.problem.clone(), c.err));
        }
        if !self.snapshots.is_empty() {
            let earlier = put(&say!("Earlier"));
            widest = widest.max(title_width(window, theme, &earlier));
            shown.push(
                Self::title(theme, earlier)
                    .pt(theme::GAP_SMALL)
                    .into_any_element(),
            );
        }
        for (at, snapshot) in self.snapshots.iter().enumerate() {
            let name = snapshot.name.clone();
            let titled = put(&snapshot.title);
            let use_earlier = Btn::new(("use-earlier", at), put(&say!("Use"))).on_click(
                cx.listener(move |lists, _, window, cx| {
                    if let Some(ids) = super::app(cx).snapshot_named(&name) {
                        lists.use_ids(ids, "", window, cx);
                    } else {
                        lists.close(window, cx);
                    }
                }),
            );
            widest = widest.max(line(&[
                text_width(window, theme, &titled, theme.body()),
                use_earlier.width(window, theme),
            ]));
            shown.push(
                row(div())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .sized_text(theme, theme.body())
                            .text_color(c.ink2)
                            .child(titled),
                    )
                    .child(use_earlier)
                    .into_any_element(),
            );
        }
        let past = Btn::new("past-orders", put(&say!("History…")))
            .icon("history")
            .tip(put(&say!(
                "Every order saved or written by the game or another tool, with a way to use one again or keep it as a saved list"
            )))
            .on_click(cx.listener(|lists, _, window, cx| {
                lists.show_past(window, cx);
            }));
        widest = widest.max(past.width(window, theme));
        shown.push(past.into_any_element());
        let clipboard = put(&say!("Clipboard and Rentry.co"));
        widest = widest.max(title_width(window, theme, &clipboard));
        shown.push(
            Self::title(theme, clipboard)
                .pt(theme::GAP_SMALL)
                .into_any_element(),
        );
        let buttons: Vec<Btn> = vec![
                Btn::new("copy-order", put(&say!("Copy load order")))
                    .icon("copy")
                    .tip(put(&say!("Active mods as text, one per line")))
                    .on_click(cx.listener(|lists, _, window, cx| {
                        let listing =
                            super::app(cx).listing(&super::order::read(cx).active);
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(listing));
                        lists.close(window, cx);
                    })),
                Btn::new("copy-share-code", put(&say!("Copy the share code")))
                    .icon("copy")
                    .tip(put(&say!(
                        "The load order as a short code; this clipboard read into a friend's RimStack gives the same list, with the Workshop pages of its mods"
                    )))
                    .on_click(cx.listener(|lists, _, window, cx| {
                        let code =
                            super::app(cx).share_code(&super::order::read(cx).active);
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(code));
                        lists.close(window, cx);
                    })),
                Btn::new("use-copied", put(&say!("Paste list")))
                    .enabled(!self.busy)
                    .tip(put(&say!("Paste a list, mod links or a Rentry.co link. Click Save to apply the load order.")))
                    .on_click(cx.listener(|lists, _, _, cx| lists.use_copied(cx))),
                Btn::new("share-rentry", put(&say!("Share on Rentry.co")))
                    .icon("share-2")
                    .enabled(!self.busy)
                    .tip(put(&say!("Publish your load order on Rentry.co and copy the link")))
                    .on_click(cx.listener(|lists, _, window, cx| lists.ask_share(window, cx))),
        ];
        widest = widest.max(widest_button(&buttons, window, theme));
        shown.push(
            div()
                .flex()
                .flex_wrap()
                .gap(theme::GAP_SMALL)
                .children(buttons)
                .into_any_element(),
        );
        if self.busy {
            let waiting = put(&say!("Waiting for Rentry.co…"));
            widest = widest.max(text_width(window, theme, &waiting, theme.body()));
            shown.push(wrapped(waiting, c.ink2));
        }
        if !self.clipboard_problem.is_empty() {
            shown.push(wrapped(self.clipboard_problem.clone(), c.err));
        }
        if !self.problem.is_empty() {
            shown.push(wrapped(self.problem.clone(), c.err));
        }
        let files = put(&say!("Files"));
        widest = widest.max(title_width(window, theme, &files));
        shown.push(
            Self::title(theme, files)
                .pt(theme::GAP_SMALL)
                .into_any_element(),
        );
        let buttons: Vec<Btn> = vec![
                Btn::new("export-csv", put(&say!("Export as CSV")))
                    .icon("download")
                    .tip(put(&say!("Writes the active mods as a CSV file, the columns of RimSort's export")))
                    .on_click(cx.listener(|lists, _, window, cx| {
                        lists.export_as("modlist.csv", window, cx)
                    })),
                Btn::new("import-list", put(&say!("Import list…")))
                    .icon("folder-open")
                    .tip(put(&say!("Import ModsConfig.xml, a RimWorld or RimSort list, or a text file. Click Save to apply the list.")))
                    .on_click(cx.listener(|lists, _, window, cx| lists.import(window, cx))),
                Btn::new("export-list", put(&say!("Export list…")))
                    .icon("save")
                    .tip(put(&say!("Export the load order as XML or text for RimStack, RimSort or RimWorld")))
                    .on_click(cx.listener(|lists, _, window, cx| lists.export(window, cx))),
                Btn::new("export-rml", put(&say!("Export as a RimSort list")))
                    .tip(put(&say!("Writes the load order as a saved mod list (.rml), which RimSort and the game read")))
                    .on_click(cx.listener(|lists, _, window, cx| {
                        lists.export_as("modlist.rml", window, cx)
                    })),
                Btn::new("use-file", put(&say!("Use a list from a file")))
                    .tip(put(&say!("A RimSort or RimPy mod list, a save's list, a share code or a text list becomes the load order. Save writes it.")))
                    .on_click(cx.listener(|lists, _, window, cx| lists.use_file(window, cx))),
        ];
        widest = widest.max(widest_button(&buttons, window, theme));
        shown.push(
            div()
                .flex()
                .flex_wrap()
                .gap(theme::GAP_SMALL)
                .children(buttons)
                .into_any_element(),
        );
        if !self.file_problem.is_empty() {
            shown.push(wrapped(self.file_problem.clone(), c.err));
        }
        let friend = put(&say!("For a friend"));
        widest = widest.max(title_width(window, theme, &friend));
        shown.push(
            Self::title(theme, friend)
                .pt(theme::GAP_SMALL)
                .into_any_element(),
        );
        let buttons: Vec<Btn> = vec![
                Btn::new("copy-workshop-links", put(&say!("Copy the Workshop links")))
                    .icon("copy")
                    .tip(put(&say!(
                        "A link a line, one for each active Workshop mod; a friend's RimStack reads them into the downloads"
                    )))
                    .on_click(cx.listener(|lists, _, window, cx| {
                        let links =
                            super::app(cx).workshop_links(&super::order::read(cx).active);
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(links));
                        lists.close(window, cx);
                    })),
                Btn::new("lock-write", put(&say!("Write a lockfile…")))
                    .icon("send")
                    .tip(put(&say!("The load order, with each mod's source and when the Workshop last published its version, as a small file to give a friend")))
                    .on_click(cx.listener(|lists, _, window, cx| lists.lock_write(window, cx))),
                Btn::new("lock-read", put(&say!("Check a lockfile…")))
                    .tip(put(&say!("Tells which of a friend's mods are missing, extra, in another order or another version here")))
                    .on_click(cx.listener(|lists, _, window, cx| lists.lock_read(window, cx))),
        ];
        widest = widest.max(widest_button(&buttons, window, theme));
        shown.push(
            div()
                .flex()
                .flex_wrap()
                .gap(theme::GAP_SMALL)
                .children(buttons)
                .into_any_element(),
        );

        if let Some(report) = &self.lock_report {
            if report.same {
                let lockfile = put(&say!("Lockfile of the load order"));
                let same = put(&say!(
                    "The load order is the lockfile's, every mod the same."
                ));
                widest = widest
                    .max(title_width(window, theme, &lockfile))
                    .max(text_width(window, theme, &same, theme.body()));
                shown.push(
                    Self::title(theme, lockfile)
                        .pt(theme::GAP_SMALL)
                        .into_any_element(),
                );
                shown.push(label(theme, theme.body(), c.ink, same).into_any_element());
            } else {
                for sentence in &report.said {
                    let said = sentence.to_string();
                    widest = widest.max(text_width(window, theme, &said, theme.body()));
                    shown.push(label(theme, theme.body(), c.ink2, said).into_any_element());
                }
            }
            if report.present && !report.ids.is_empty() {
                let ids = report.ids.clone();
                let apply = Btn::new("apply-lock-file", put(&say!("Use this order")))
                    .tip(put(&say!(
                        "Makes the lockfile's order the load order. Save writes it."
                    )))
                    .on_click(cx.listener(move |lists, _, window, cx| {
                        super::navigate::go(super::navigate::Go::TakeList(ids.clone()), cx);
                        lists.close(window, cx);
                    }));
                widest = widest.max(apply.width(window, theme));
                shown.push(apply.into_any_element());
            }
        }

        (shown, widest)
    }

    /// Either side of a comparison, with the groups the two orders differ by.
    fn compare_popup(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = &theme.colours;
        let Some(comparing) = &self.comparing else {
            return Vec::new();
        };
        let report = comparing
            .groups
            .as_ref()
            .map(|groups| groups.report.clone())
            .unwrap_or_default();
        let mut shown = vec![
            div()
                .flex()
                .items_center()
                .gap(theme::GAP_SMALL)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Self::title(theme, put(&say!("Compare")))),
                )
                .child(
                    Btn::new("compare-copy", "")
                        .icon("copy")
                        .spoken(put(&say!("Copy the comparison")))
                        .tip(put(&say!(
                            "Copies each group as text, a line per mod with its package id"
                        )))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(report.clone()))
                        }),
                )
                .child(
                    Btn::new("compare-close", put(&say!("Close")))
                        .keys(self.keys.clone())
                        .on_click(cx.listener(|lists, _, window, cx| lists.close(window, cx))),
                )
                .into_any_element(),
        ];
        let Some(groups) = &comparing.groups else {
            return shown;
        };
        let left_pick = {
            let me = cx.entity().downgrade();
            Btn::new("compare-left", put(&groups.left))
                .tip(put(&say!(
                    "The order compared: a saved list, an earlier order, the game's file or the load order"
                )))
                .opens(move |below, window, cx| {
                    let _ = me.update(cx, |lists, cx| {
                        lists.choose_order(true, below, window, cx)
                    });
                })
        };
        let right_pick = {
            let me = cx.entity().downgrade();
            Btn::new("compare-right", put(&groups.right))
                .tip(put(&say!("The order it is compared with")))
                .opens(move |below, window, cx| {
                    let _ = me.update(cx, |lists, cx| lists.choose_order(false, below, window, cx));
                })
        };
        shown.push(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(theme::GAP_SMALL)
                .child(left_pick)
                .child(label(theme, theme.body(), c.ink2, put(&say!("with"))))
                .child(right_pick)
                .into_any_element(),
        );
        if groups.same {
            shown.push(
                label(
                    theme,
                    theme.body(),
                    c.ink2,
                    put(&say!("Both hold the same mods in the same order")),
                )
                .into_any_element(),
            );
        }
        for (id, group) in [
            ("compare-only-left", &groups.only_left),
            ("compare-only-right", &groups.only_right),
            ("compare-moved", &groups.moved),
        ] {
            if group.mods.is_empty() {
                continue;
            }
            shown.push(super::card::group_title(theme, put(&group.heading)));
            for (at, held) in group.mods.iter().enumerate() {
                shown.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::GAP)
                        .child(super::tip::tipped(
                            div()
                                .id((id, at))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .sized_text(theme, theme.body())
                                .text_color(c.ink)
                                .child(held.name.clone()),
                            held.id.clone().into(),
                        ))
                        .child(label(theme, theme.small(), c.ink3, put(&held.said)))
                        .into_any_element(),
                );
            }
        }
        let count = groups.addable.len();
        if count > 0 {
            shown.push(
                Btn::new(
                    "compare-merge",
                    put(&say_n!(
                        count,
                        "Activate the {} missing mod",
                        "Activate the {} missing mods"
                    )),
                )
                .tip(put(&say!(
                    "Activates the mods {} holds that the load order lacks; nothing else changes, and Save still writes it",
                    groups.left.inside()
                )))
                .on_click(cx.listener(|lists, _, _, cx| lists.merge_missing(cx)))
                .into_any_element(),
            );
        }
        shown
    }

    fn past_popup(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = &theme.colours;
        let Some(shown_orders) = &self.past else {
            return Vec::new();
        };
        let mut shown = vec![
            div()
                .flex()
                .items_center()
                .gap(theme::GAP_SMALL)
                .child(div().flex_1().min_w_0().child(Self::title(
                    theme,
                    put(&say!("Load order history")),
                )))
                .child(
                    Btn::new("past-close", put(&say!("Close")))
                        .keys(self.keys.clone())
                        .on_click(cx.listener(|lists, _, window, cx| lists.close(window, cx))),
                )
                .into_any_element(),
            label(
                theme,
                theme.body(),
                c.ink2,
                put(&say!(
                    "Every order saved from RimStack, and every order the game or another tool wrote instead. Using one makes it the load order; Save writes it."
                )),
            )
            .into_any_element(),
        ];
        if shown_orders.orders.is_empty() {
            shown.push(
                label(theme, theme.body(), c.ink2, put(&say!("Nothing yet"))).into_any_element(),
            );
        }
        for (at, order) in shown_orders.orders.iter().enumerate() {
            let mut parts = Vec::new();
            if order.added > 0 {
                parts.push(format!("+{}", order.added));
            }
            if order.removed > 0 {
                parts.push(format!("\u{2212}{}", order.removed));
            }
            if order.moved > 0 {
                parts.push(put(&say_n!(order.moved, "{} moved", "{} moved")));
            }
            // The same-order line is hidden, as the QML view hid its empty difference.
            let difference = parts.join(", ");
            shown.push(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::GAP)
                    .child(
                        label(theme, theme.small(), c.ink3, moment(order.time))
                            .w(theme.sized(112.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(theme::GAP_SMALL)
                            .child(label(
                                theme,
                                theme.body(),
                                c.ink,
                                put(&say!(
                                    "{}, {}",
                                    order.said.clone().inside(),
                                    say_n!(order.mods, "{} mod", "{} mods").inside()
                                )),
                            ))
                            .when(!parts.is_empty(), move |d| {
                                d.child(label(theme, theme.small(), c.ink3, difference.clone()))
                            }),
                    )
                    .child(
                        Btn::new(("past-use", at), put(&say!("Use")))
                            .tip(put(&say!(
                                "This order becomes the load order. Save writes it."
                            )))
                            .on_click(cx.listener(move |lists, _, window, cx| {
                                if let Some(ids) = super::app(cx).past_order(at) {
                                    lists.use_ids(ids, "", window, cx);
                                } else {
                                    lists.close(window, cx);
                                }
                            })),
                    )
                    .child(
                        Btn::new(("past-compare", at), put(&say!("Compare")))
                            .tip(put(&say!(
                                "Shows the mods this order and the load order hold apart or in a different order"
                            )))
                            .on_click(cx.listener(move |lists, _, window, cx| {
                                lists.compare(&format!("order:{at}"), window, cx);
                            })),
                    )
                    .child(
                        Btn::new(("past-keep", at), "")
                            .icon("save")
                            .tip(put(&say!(
                                "Keeps this order as a saved list named by its time"
                            )))
                            .on_click(cx.listener(move |lists, _, window, cx| {
                                lists.keep_past(at, window, cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        shown
    }

    fn history_popup(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = &theme.colours;
        let mut first_revert = false;
        let mut shown = vec![Self::title(theme, put(&say!("Change history"))).into_any_element()];
        if self.history.is_empty() {
            shown.push(
                label(theme, theme.body(), c.ink2, put(&say!("Nothing yet"))).into_any_element(),
            );
        }
        for (at, line) in self.history.iter().enumerate() {
            let said = put(&line.said);
            let restores = !line.restore.is_empty();
            let reverts = restores || !line.bring_back.is_empty() || !line.undo.is_empty();
            let opening = reverts && !first_revert;
            first_revert |= reverts;
            let held = line.clone();
            shown.push(
                div()
                    .flex()
                    .items_start()
                    .gap(theme::GAP)
                    .child(
                        label(theme, theme.small(), c.ink3, moment(line.time)).w(theme.sized(112.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .sized_text(theme, theme.body())
                            .text_color(c.ink)
                            .child(said.clone()),
                    )
                    .when(reverts, |d| {
                        d.child(
                            Btn::new(
                                ("revert", at),
                                match restores {
                                    true => put(&say!("Restore")),
                                    false => put(&say!("Restore")),
                                },
                            )
                            .spoken(put(&say!("Restore the list from before: {}", said)))
                            .tip(match restores {
                                true => put(&say!(
                                    "Restore the previous load order. Click Save to apply it."
                                )),
                                false => {
                                    put(&say!("Restore the original filenames in the mod folder"))
                                }
                            })
                            .when(opening, |d| d.keys(self.keys.clone()))
                            .on_click(cx.listener(
                                move |lists, _, window, cx| lists.revert(&held, window, cx),
                            )),
                        )
                    })
                    .into_any_element(),
            );
        }
        let earlier = notices::earlier(cx);
        if !earlier.is_empty() {
            shown.push(
                Self::title(theme, put(&say!("Since RimStack started")))
                    .pt(theme::GAP)
                    .into_any_element(),
            );
        }
        for (text, err, time) in earlier {
            shown.push(
                div()
                    .flex()
                    .items_start()
                    .gap(theme::GAP)
                    .child(label(theme, theme.small(), c.ink3, clock(time)).w(theme.sized(92.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .sized_text(theme, theme.body())
                            .text_color(if err { c.err } else { c.ink2 })
                            .child(text),
                    )
                    .into_any_element(),
            );
        }
        shown
    }
}

impl Render for Lists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((which, below)) = self.open.or(self.fading) else {
            return div().id("lists-closed");
        };
        let fading = self.open.is_none();
        let theme = cx.global::<Theme>().clone();
        let c = theme.colours;
        let viewport = window.viewport_size();
        let (content, widest) = match which {
            Which::Lists => self.lists_popup(&theme, window, cx),
            Which::History => (self.history_popup(&theme, cx), Pixels::ZERO),
            Which::Past => (self.past_popup(&theme, cx), Pixels::ZERO),
            Which::Compare => (self.compare_popup(&theme, cx), Pixels::ZERO),
        };
        let column = div()
            .flex()
            .flex_col()
            .gap(theme::GAP_SMALL)
            .children(content);
        let popup = div()
            .id("lists-popup")
            .absolute()
            .p(theme::GAP_LARGE)
            .rounded(theme::CORNER_LARGE)
            .bg(c.bar)
            .border_1()
            .border_color(c.line)
            .when(!fading, |d| d.occlude())
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
        // Under the layout checks, the popup tells its bounds so the checks can tell its texts
        // apart from the page's under it.
        #[cfg(test)]
        let popup = popup.child(super::widgets::watch::marked());
        let popup = match which {
            Which::Lists => {
                // As wide as its widest line, stopping at the window's edge, where a name too
                // long for any window is still cut short by the ellipsis.
                let width = (widest + theme::GAP_LARGE * 2.)
                    .max(theme.sized(380.))
                    .min(viewport.width - theme::GAP * 2.);
                let left = below
                    .left()
                    .min(viewport.width - width - theme::GAP)
                    .max(theme::GAP);
                popup
                    .left(left)
                    .top(below.bottom() + px(6.))
                    .w(width)
                    .child(
                        div()
                            .id("saved-lists")
                            .max_h(viewport.height - below.bottom() - theme::GAP_LARGE * 3.)
                            .overflow_y_scroll()
                            .child(column),
                    )
            }
            Which::History => popup
                .right(viewport.width - below.right())
                .bottom(viewport.height - below.top() + px(8.))
                .w(theme.sized(440.))
                .child(
                    div()
                        .id("history-lines")
                        .max_h(
                            theme.sized(520.).min(below.top() - theme::GAP_LARGE)
                                - theme::GAP_LARGE * 2.,
                        )
                        .overflow_y_scroll()
                        .child(column),
                ),
            Which::Past => popup
                .left(below.left())
                .top(below.bottom() + px(6.))
                .w(theme.sized(480.))
                .child(
                    div()
                        .id("past-lines")
                        .max_h(
                            theme
                                .sized(520.)
                                .min(viewport.height - below.bottom() - theme::GAP_LARGE * 2.),
                        )
                        .overflow_y_scroll()
                        .child(column),
                ),
            Which::Compare => popup
                .left(below.left())
                .top(below.bottom() + px(6.))
                .w(theme.sized(540.))
                .child(
                    div()
                        .id("compare-lines")
                        .max_h(
                            theme
                                .sized(520.)
                                .min(viewport.height - below.bottom() - theme::GAP_LARGE * 2.),
                        )
                        .overflow_y_scroll()
                        .child(column),
                ),
        };
        if fading {
            return div()
                .id("lists-scrim")
                .absolute()
                .inset_0()
                .child(super::motion::pop_out(
                    popup.child(super::motion::shield()),
                    self.turn,
                ));
        }
        super::focus::trap(div().id("lists-scrim").absolute().inset_0(), &self.focus)
            .on_key_down(cx.listener(|lists, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    lists.close(window, cx);
                }
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|lists, _, window, cx| lists.close(window, cx)),
            )
            .child(super::motion::pop_in(popup, self.turn))
    }
}
