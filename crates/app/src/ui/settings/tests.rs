use super::Settings;
use crate::App;
use crate::ui::layout_checks::check_scene;
use crate::ui::shell::Shell;
use crate::ui::theme::{Theme, ThemeName};
use crate::ui::widgets::watch::{self, Seen};
use crate::ui::{Options, install};
use gpui::{
    AppContext, Entity, HeadlessAppContext, Pixels, Size, TestAppContext, VisualTestContext, size,
};
use std::sync::Arc;

fn settings(
    cx: &mut TestAppContext,
    part: usize,
) -> (tempfile::TempDir, Entity<Settings>, &mut VisualTestContext) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let app = App::new(
        path.join("home"),
        &path.join("settings"),
        &path.join("data"),
        Default::default(),
    );
    let options = Options {
        demo: true,
        section: crate::ui::section::Section::Settings,
        part,
        ..Options::default()
    };
    cx.update(|cx| install(Arc::new(app), &options, cx));
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(&options, window, cx));
    let settings = shell.read_with(cx, |shell, _| {
        shell
            .sections
            .made::<crate::ui::settings::Settings>()
            .unwrap()
    });
    cx.run_until_parked();
    (root, settings, cx)
}

fn shown_titles(settings: &Entity<Settings>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        settings.update(cx, |s, cx| {
            let lines = s.lines(window, cx);
            lines
                .into_iter()
                .filter_map(|row| match row {
                    super::line::Row::Line(line) if s.shows(&line) => Some(line.title),
                    _ => None,
                })
                .collect()
        })
    })
}

#[gpui::test]
fn a_search_shows_the_settings_it_names_from_every_part_and_the_arrows_go_from_part_to_part(
    cx: &mut TestAppContext,
) {
    let (_root, settings, cx) = settings(cx, 0);
    assert!(shown_titles(&settings, cx).contains(&"Launch arguments".to_string()));
    let field = settings.read_with(cx, |s, _| s.fields.find.clone());
    field.update(cx, |field, cx| field.set_text("motion", cx));
    settings.update(cx, |s, cx| {
        s.finding = "motion".into();
        cx.notify();
    });
    assert_eq!(shown_titles(&settings, cx), ["Motion"]);
    cx.update(|window, cx| {
        let keys = settings.read(cx).part_keys.clone();
        window.focus(&keys, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("down down up");
    assert_eq!(
        settings.read_with(cx, |s, _| s.part),
        super::Part::Appearance
    );
}

#[gpui::test]
fn a_theme_chosen_is_kept_in_rimstack_conf_and_shown_at_once(cx: &mut TestAppContext) {
    let (root, settings, cx) = settings(cx, 1);
    settings.update(cx, |s, cx| s.keep_look("theme", "light", cx));
    cx.run_until_parked();
    let kept =
        std::fs::read_to_string(root.path().join("settings/RimStack/RimStack.conf")).unwrap();
    assert!(kept.contains("[Appearance]\ntheme=light"), "{kept}");
    assert_eq!(
        cx.update(|_, cx| cx.global::<Theme>().appearance.theme),
        ThemeName::Light
    );
    cx.update(|window, cx| settings.update(cx, |s, cx| s.reset_page(window, cx)));
    assert_eq!(
        cx.update(|_, cx| cx.global::<Theme>().appearance.theme),
        ThemeName::Rim,
        "Reset this page brings it back"
    );
}

#[gpui::test]
fn the_font_picker_takes_the_keys_and_enter_picks(cx: &mut TestAppContext) {
    let (root, settings, cx) = settings(cx, 1);
    // The picker opens with a list to walk; the headless text system has no fonts of its own,
    // so a few stand in for them.
    let seeded = ["", "Alpha Sans", "Beta Sans", "Gamma Sans"];
    cx.update(|window, cx| {
        settings.update(cx, |s, cx| {
            s.fonts = std::rc::Rc::new(seeded.iter().map(|s| (*s).into()).collect());
            s.fonts_open = true;
            s.font_chosen = None;
            cx.notify();
        });
        let keys = settings.read(cx).font_keys.clone();
        window.focus(&keys, cx);
    });
    cx.run_until_parked();
    let count = settings.read_with(cx, |s, _| s.fonts.len());
    assert_eq!(count, seeded.len(), "fonts were listed");
    cx.simulate_keystrokes("down down");
    assert_eq!(
        settings.read_with(cx, |s, _| s.font_chosen),
        Some(1),
        "the arrows move the chosen row"
    );
    cx.simulate_keystrokes("end");
    assert_eq!(
        settings.read_with(cx, |s, _| s.font_chosen),
        Some(count - 1),
        "End reaches the last font"
    );
    cx.simulate_keystrokes("up");
    assert_eq!(
        settings.read_with(cx, |s, _| s.font_chosen),
        Some(count - 2),
        "Up steps back"
    );
    cx.simulate_keystrokes("home");
    assert_eq!(
        settings.read_with(cx, |s, _| s.font_chosen),
        Some(0),
        "Home reaches the first font"
    );
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(
        !settings.read_with(cx, |s, _| s.fonts_open),
        "Enter picks and closes the picker"
    );
    let kept =
        std::fs::read_to_string(root.path().join("settings/RimStack/settings.json")).unwrap();
    assert!(kept.contains(r#""font": "Alpha Sans""#), "{kept}");
}

type Shape<'a> = &'a dyn Fn(&Theme) -> Size<Pixels>;

fn drawn(part: usize) -> impl Fn(f32, Shape<'_>) -> Vec<Seen> {
    drawn_with(part, "{}", "")
}

fn drawn_with(
    part: usize,
    kept: &'static str,
    finding: &'static str,
) -> impl Fn(f32, Shape<'_>) -> Vec<Seen> {
    move |text_scale, window| {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        std::fs::create_dir_all(path.join("settings/RimStack")).unwrap();
        std::fs::write(path.join("settings/RimStack/settings.json"), kept).unwrap();
        let app = App::new(
            path.join("home"),
            &path.join("settings"),
            &path.join("data"),
            Default::default(),
        );
        let text = crate::ui::made_up::text_system();
        let mut cx =
            HeadlessAppContext::with_asset_source(text, Arc::new(crate::ui::assets::Assets));
        let options = Options {
            demo: true,
            section: crate::ui::section::Section::Settings,
            part,
            text_scale: Some(text_scale),
            ..Options::default()
        };
        cx.update(|cx| install(Arc::new(app), &options, cx));
        let shape = cx.update(|cx| window(cx.global::<Theme>()));
        let opened = cx
            .open_window(shape, |window, cx| {
                cx.new(|cx| {
                    let shell = Shell::new(&options, window, cx);
                    if let Some(settings) = shell
                        .sections
                        .made::<crate::ui::settings::Settings>()
                        .filter(|_| !finding.is_empty())
                    {
                        settings.update(cx, |s, _| s.finding = finding.into());
                    }
                    shell
                })
            })
            .unwrap();
        cx.run_until_parked();
        watch::start();
        cx.update_window(opened.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        })
        .unwrap();
        watch::take()
    }
}

#[test]
fn every_part_of_settings_fits_at_every_text_size() {
    for part in 0..5 {
        check_scene(
            &format!("Settings part {part}, first window"),
            15,
            &|_| size(crate::ui::WINDOW.0, crate::ui::WINDOW.1),
            drawn(part),
        );
        check_scene(
            &format!("Settings part {part}, smallest window"),
            15,
            &|theme| size(theme.sized(1000.), theme.sized(560.)),
            drawn(part),
        );
    }
}

#[test]
fn a_choice_of_many_ends_before_the_way_back_to_its_default() {
    let options = [
        "Every minute",
        "Every 5 minutes",
        "Every 30 minutes",
        "Every hour",
    ];
    let windows: [Shape<'_>; 2] = [
        &|_| size(crate::ui::WINDOW.0, crate::ui::WINDOW.1),
        &|theme| size(theme.sized(1000.), theme.sized(560.)),
    ];
    for window in windows {
        for text_scale in crate::ui::layout_checks::TEXT_SIZES {
            let seen = drawn_with(0, r#"{ "updateEvery": "1" }"#, "how often")(text_scale, window);
            let page_right = seen
                .iter()
                .find(|s| s.text.starts_with("Reset this page"))
                .map(|s| s.bounds.right())
                .expect("the page's reset is drawn");
            let reset = gpui::px(28. * text_scale);
            for option in options {
                let drawn = seen.iter().find(|s| s.text == option).expect(option);
                assert!(
                    drawn.bounds.right() <= page_right - reset,
                    "{option} at {text_scale} ends at {:?}, the line's reset begins by {:?}",
                    drawn.bounds.right(),
                    page_right - reset
                );
            }
        }
    }
}

#[gpui::test]
fn publishing_says_what_came_of_it(cx: &mut TestAppContext) {
    let (_root, settings, cx) = settings(cx, 0);
    let said = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            crate::ui::notices::earlier(cx)
                .into_iter()
                .map(|(text, _, _)| text.to_string())
                .collect::<Vec<String>>()
        })
    };
    let done = crate::reports::Answer::Done(rimstack_core::mods::publish::Published {
        url: "https://github.com/RimSort/Community-Rules-Database/pull/7".into(),
        rules: 2,
    });
    cx.update(|_, cx| {
        settings.update(cx, |s, cx| s.said_publish(done, cx));
    });
    assert_eq!(
        said(cx),
        ["Published 2 rules as a pull request"],
        "the notice names what was published"
    );

    let failed = crate::reports::Answer::Failed {
        problem: rimstack_core::say!("GitHub did not answer"),
    };
    cx.update(|_, cx| {
        settings.update(cx, |s, cx| s.said_publish(failed, cx));
    });
    assert!(said(cx).contains(&"GitHub did not answer".to_string()));
}
#[gpui::test]
fn a_control_the_keys_reach_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (_root, settings, cx) = settings(cx, 0);
    let paging = settings.read_with(cx, |settings, _| settings.paging.clone());
    paging.scroll.borrow_mut().set_top(gpui::px(0.));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let mut scrolled = None;
    for _ in 0..60 {
        cx.update(|window, cx| window.focus_next(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let top = paging.scroll.borrow().top();
        if top > gpui::px(0.) {
            scrolled = Some(top);
            break;
        }
    }
    assert!(
        scrolled.is_some(),
        "a control the keys reach below the fold is scrolled into view"
    );
    let at = cx.update(|window, cx| {
        window
            .focused(cx)
            .and_then(|focused| crate::ui::focus::drawn_at(&focused))
    });
    let at = at.expect("the control the keys are on was drawn");
    let area = paging.area();
    assert!(
        at.top() >= area.top() && at.bottom() <= area.bottom(),
        "{at:?} is shown whole inside {area:?}"
    );
}
