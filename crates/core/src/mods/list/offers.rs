use super::Mod;
use super::filter::tagged;
use crate::base::sentence::Sentence;
use crate::base::versions::numbers;
use crate::mods::facts::Facts;
use crate::mods::library::ModId;
use crate::{say, say_n};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub term: String,
    pub about: Sentence,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Offers {
    pub offers: Vec<Offer>,
    /// The longest term offered, which their column is measured on.
    pub widest: String,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Counted {
    pub errors: usize,
    pub warnings: usize,
    pub conflicts: usize,
    pub defclashes: usize,
    /// Active mods with an update; 0 before Steam is asked too.
    pub updated: usize,
}

type About = fn(&Counted) -> Sentence;

const TERMS: &[(&str, About)] = &[
    ("is:error", |c| say_n!(c.errors, "{} mod", "{} mods")),
    ("is:warning", |c| say_n!(c.warnings, "{} mod", "{} mods")),
    ("is:conflict", |c| {
        say_n!(
            c.conflicts,
            "{} mod sharing textures",
            "{} mods sharing textures"
        )
    }),
    ("is:defclash", |c| {
        say_n!(
            c.defclashes,
            "{} mod defining a def an active one also defines",
            "{} mods defining a def an active one also defines"
        )
    }),
    ("is:changed", |_| {
        say!("moved or activated since the last save")
    }),
    ("is:new", |_| say!("installed since the last launch")),
    ("is:updated", |c| match c.updated {
        0 => say!("after checking for updates"),
        n => say!("{} with an update", n),
    }),
    ("is:active", |_| {
        say!("filters the load order; the inactive list shows all its mods")
    }),
    ("is:inactive", |_| {
        say!("filters the inactive list; the load order shows all its mods")
    }),
    ("is:outdated", |_| {
        say!("not made for the installed game version")
    }),
    ("is:workshop", |_| say!("from the Workshop")),
    ("is:local", |_| say!("in the Mods folder")),
    ("is:git", |_| say!("a Git checkout")),
    ("is:pinned", |_| say!("left where it is by Sort")),
    ("is:leftover", |_| say!("no About.xml")),
    ("is:translation", |_| say!("translates another mod")),
    ("is:notinsave", |_| {
        say!("active but missing from the latest save")
    }),
    ("is:recent", |_| say!("updated by Steam in the last week")),
    ("is:duplicate", |_| say!("installed more than once")),
    ("is:replaced", |_| {
        say!("has a newer replacement on the Workshop")
    }),
    ("is:unused", |_| say!("a library no active mod needs")),
    ("is:unplayed", |_| {
        say!("inactive, in no save, saved list or remembered order")
    }),
    ("is:assemblies", |_| {
        say!("ships a dll another active mod also ships, differently")
    }),
    ("is:removed", |_| {
        say!("gone from the Workshop, or made private")
    }),
    ("is:incomplete", |_| {
        say!("missing a property, like a named Workshop item")
    }),
    ("size:>", |_| say!("bigger than this many megabytes")),
    ("size:<", |_| say!("smaller than this many megabytes")),
    ("in:search", |_| say!("matched the last file search")),
    ("older:", |_| {
        say!("last updated on the Workshop at least this many years ago")
    }),
    ("has:code", |_| say!("ships compiled code")),
    ("has:defs", |_| say!("has XML defs")),
    ("has:patches", |_| say!("has XML patches")),
    ("has:textures", |_| say!("has textures")),
    ("has:sounds", |_| say!("has sounds")),
    ("has:languages", |_| say!("has translations")),
    ("defines:", |_| say!("defines this defName")),
    ("patchesdef:", |_| say!("patches this defName")),
    ("patches:", |_| say!("patches this game method")),
    ("tag:", |_| say!("has this tag")),
    ("colour:", |_| say!("painted with this colour")),
    ("version:", |_| say!("latest supported game version")),
    ("author:", |_| say!("by this author")),
    ("needs:", |_| say!("lists this DLC as a dependency")),
];

const MOST_TAGS: usize = 12;

/// What the filter offers for `typed`, the word being written, beside `text`, the whole filter;
/// `mods` gives the tags and game versions offered, `facts` the def names of those read. A term
/// already in `text` is not offered again.
pub fn offers<'a>(
    typed: &str,
    text: &str,
    counted: &Counted,
    mods: impl IntoIterator<Item = &'a Mod>,
    facts: &HashMap<ModId, Arc<Facts>>,
) -> Offers {
    let plain = |term: &str| term.to_lowercase().replace('"', "");
    let typed = plain(typed);
    let taken: HashSet<String> = split_terms(text).map(plain).collect();
    let fits = |term: &str| {
        let term = plain(term);
        term.starts_with(&typed) && term != typed && !taken.contains(&term)
    };
    // A value is offered for what it holds, not only for its start, so it is left out only
    // once it is in the filter.
    let fresh = |term: &str| !taken.contains(&term.to_lowercase());
    let (sign, bare) = match typed.strip_prefix('!') {
        Some(rest) => ("!", rest),
        None => ("", typed.as_str()),
    };
    let mods = mods.into_iter();
    let offers = match bare.split_once(':') {
        Some(("tag", _)) => tag_offers(sign, mods.map(|m| m.tags.as_slice()), fits),
        Some(("colour", _)) => colour_offers(sign, mods, fits),
        Some(("version", _)) => version_offers(sign, mods, fits),
        Some(("author", value)) => value_offers(
            sign,
            "author",
            value,
            mods.flat_map(|m| m.author.split(',')),
            fresh,
        ),
        Some(("needs", value)) => value_offers(
            sign,
            "needs",
            value,
            mods.flat_map(|m| m.needs_dlcs.iter().map(String::as_str)),
            fresh,
        ),
        Some(("patches", value)) => value_offers(
            sign,
            "patches",
            value,
            mods.flat_map(|m| m.patched.iter().map(String::as_str)),
            fresh,
        ),
        Some((key @ ("defines" | "patchesdef"), value)) => {
            let read = mods.filter_map(|m| facts.get(&m.installed?));
            let names = read.flat_map(|facts| def_names(key, facts));
            value_offers(sign, key, value, names, fresh)
        }
        _ => term_offers(sign, counted, fits),
    };
    let widest = offers
        .iter()
        .map(|offer| &offer.term)
        .max_by_key(|term| term.chars().count())
        .cloned()
        .unwrap_or_default();
    Offers { offers, widest }
}

/// The words of a filter, empty between two spaces; quotes after a colon hold spaces, as in
/// `tag:"group 1"`, and one not closed yet holds the rest.
pub fn split_terms(text: &str) -> impl Iterator<Item = &str> {
    let (mut quoted, mut before) = (false, ' ');
    text.split(move |c: char| {
        if c == '"' && (quoted || before == ':') {
            quoted = !quoted;
        }
        before = c;
        c.is_whitespace() && !quoted
    })
}

pub(super) fn unquoted(of: &str) -> &str {
    let Some(inside) = of.strip_prefix('"') else {
        return of;
    };
    inside.strip_suffix('"').unwrap_or(inside)
}

/// A word the filter shows as a chip: a kind of term with something after it, `is:new` or
/// `!tag:hud`.
pub fn is_term(word: &str) -> bool {
    let word = word.strip_prefix('!').unwrap_or(word);
    let kind = |term: &'static str| term.split_inclusive(':').next().unwrap_or(term);
    TERMS
        .iter()
        .map(|(term, _)| kind(term))
        .any(|kind| word.len() > kind.len() && word.starts_with(kind))
}

fn term_offers(sign: &str, counted: &Counted, fits: impl Fn(&str) -> bool) -> Vec<Offer> {
    TERMS
        .iter()
        .filter(|(term, _)| sign.is_empty() || !matches!(*term, "is:active" | "is:inactive"))
        .map(|(term, about)| (format!("{sign}{term}"), about))
        .filter(|(term, _)| fits(term))
        .map(|(term, about)| Offer {
            term,
            about: about(counted),
        })
        .collect()
}

fn counted_offer(term: String, mods: usize) -> Offer {
    Offer {
        term,
        about: say_n!(mods, "{} mod", "{} mods"),
    }
}

fn version_offers<'a>(
    sign: &str,
    mods: impl Iterator<Item = &'a Mod>,
    fits: impl Fn(&str) -> bool,
) -> Vec<Offer> {
    let mut mods_of: BTreeMap<&str, usize> = BTreeMap::new();
    for m in mods.filter(|m| !m.latest_game.is_empty()) {
        *mods_of.entry(&m.latest_game).or_default() += 1;
    }
    let mut versions: Vec<(&str, usize)> = mods_of.into_iter().collect();
    versions.sort_by_key(|&(version, _)| std::cmp::Reverse(numbers(version)));
    versions
        .into_iter()
        .map(|(version, mods)| (format!("{sign}version:{version}"), mods))
        .filter(|(term, _)| fits(term))
        .map(|(term, mods)| counted_offer(term, mods))
        .collect()
}

/// A colour is offered as the mods keep it, the most painted first.
fn colour_offers<'a>(
    sign: &str,
    mods: impl Iterator<Item = &'a Mod>,
    fits: impl Fn(&str) -> bool,
) -> Vec<Offer> {
    let mut mods_of: BTreeMap<&str, usize> = BTreeMap::new();
    for m in mods.filter(|m| !m.colour.is_empty()) {
        *mods_of.entry(&m.colour).or_default() += 1;
    }
    let mut colours: Vec<(&str, usize)> = mods_of.into_iter().collect();
    colours.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    colours
        .into_iter()
        .map(|(colour, mods)| (format!("{sign}colour:{colour}"), mods))
        .filter(|(term, _)| fits(term))
        .map(|(term, mods)| counted_offer(term, mods))
        .collect()
}

fn tag_offers<'a>(
    sign: &str,
    tags: impl IntoIterator<Item = &'a [String]>,
    fits: impl Fn(&str) -> bool,
) -> Vec<Offer> {
    let tags: Vec<&[String]> = tags.into_iter().collect();
    let mut each: BTreeMap<String, String> = BTreeMap::new();
    for tag in tags.iter().flat_map(|own| own.iter()) {
        let term = match tag.contains(char::is_whitespace) {
            true => format!("{sign}tag:\"{tag}\""),
            false => format!("{sign}tag:{tag}"),
        };
        if fits(&term) {
            each.entry(tag.to_lowercase()).or_insert(term);
        }
    }
    let mut counted: Vec<(usize, String, String)> = each
        .into_iter()
        .map(|(lower, term)| {
            let wanted = lower.replace(' ', "_");
            let mods = tags.iter().filter(|own| tagged(own, &wanted)).count();
            (mods, lower, term)
        })
        .collect();
    counted.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    counted
        .into_iter()
        .take(MOST_TAGS)
        .map(|(mods, _, term)| counted_offer(term, mods))
        .collect()
}

/// The values the mods hold after `author:` and `patches:`, offered for what is typed where
/// the term holds it, the most used first, with a space typed as `_`.
fn value_offers<'a>(
    sign: &str,
    key: &str,
    typed: &str,
    values: impl IntoIterator<Item = &'a str>,
    fresh: impl Fn(&str) -> bool,
) -> Vec<Offer> {
    let typed = typed.to_lowercase();
    let mut counted: Vec<(String, usize)> = Vec::new();
    for value in values {
        let value = value.trim().replace(' ', "_");
        let lower = value.to_lowercase();
        if !lower.contains(&typed) || lower == typed {
            continue;
        }
        match counted
            .iter_mut()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(&value))
        {
            Some((_, uses)) => *uses += 1,
            None => counted.push((value, 1)),
        }
    }
    // Those starting with what is typed before those holding it, then the most used.
    counted.sort_by_cached_key(|(value, uses)| {
        let lower = value.to_lowercase();
        (!lower.starts_with(&typed), std::cmp::Reverse(*uses), lower)
    });
    counted
        .into_iter()
        .map(|(value, uses)| (format!("{sign}{key}:{value}"), uses))
        .filter(|(term, _)| fresh(term))
        .take(MOST_TAGS)
        .map(|(term, uses)| counted_offer(term, uses))
        .collect()
}

/// Each name once per mod, so a def is counted by the mods naming it.
fn def_names<'a>(key: &str, facts: &'a Facts) -> HashSet<&'a str> {
    let scanned = &facts.scanned;
    match key {
        "defines" => scanned.defines.iter().map(|d| d.name.as_str()).collect(),
        _ => scanned
            .patched
            .iter()
            .map(|(name, _)| name.as_str())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::Category;
    use super::super::tests::m;
    use super::*;

    fn terms(typed: &str, text: &str, mods: &[Mod]) -> Vec<String> {
        let found = offers(typed, text, &Counted::default(), mods, &HashMap::new());
        found.offers.into_iter().map(|offer| offer.term).collect()
    }

    fn blank() -> Mod {
        m("", "", Category::Content)
    }

    fn tagged(each: &[&[&str]]) -> Vec<Mod> {
        let own = |tags: &&[&str]| Mod {
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..blank()
        };
        each.iter().map(own).collect()
    }

    fn made_for(each: &[&str]) -> Vec<Mod> {
        let own = |game: &&str| Mod {
            latest_game: game.to_string(),
            ..blank()
        };
        each.iter().map(own).collect()
    }

    #[test]
    fn a_term_is_a_kind_and_something_after_it() {
        for word in [
            "is:new",
            "!tag:hud",
            "author:someone",
            "patches:x",
            "!version:1.7",
            "defines:Gold",
        ] {
            assert!(is_term(word), "{word}");
        }
        for word in ["is:", "hud", "tag", "!is:", "version:"] {
            assert!(!is_term(word), "{word}");
        }
    }

    #[test]
    fn an_empty_word_offers_every_term_in_order() {
        let all = terms("", "", &[]);
        assert_eq!(all.len(), TERMS.len());
        assert_eq!(all[0], "is:error");
    }

    #[test]
    fn a_bang_offers_each_term_left_out_but_the_two_lists() {
        let all = terms("!", "", &[]);
        assert_eq!(all.len(), TERMS.len() - 2);
        assert!(all.iter().all(|t| t.starts_with('!')));
        assert!(!all.iter().any(|t| t == "!is:active" || t == "!is:inactive"));
        assert_eq!(terms("!has:t", "", &[]), ["!has:textures"]);
    }

    #[test]
    fn a_term_written_or_already_taken_is_not_offered() {
        assert_eq!(terms("is:e", "", &[]), ["is:error"]);
        assert!(terms("is:error", "", &[]).is_empty());
        assert!(terms("is:e", "is:error is:e", &[]).is_empty());
        assert_eq!(terms("IS:E", "", &[]), ["is:error"]);
    }

    #[test]
    fn tags_are_offered_after_tag_or_its_leaving_out() {
        let tags = tagged(&[&["HUD", "Quality of life"], &["hud"], &["Medieval"], &[]]);
        assert_eq!(
            terms("tag:", "", &tags),
            ["tag:HUD", "tag:Medieval", "tag:\"Quality of life\""]
        );
        assert_eq!(terms("!tag:h", "", &tags), ["!tag:HUD"]);
        assert_eq!(
            terms("tag:q", "tag:medieval", &tags),
            ["tag:\"Quality of life\""]
        );
        assert_eq!(
            terms("tag:\"quality o", "", &tags),
            ["tag:\"Quality of life\""]
        );
        assert!(terms("tag:", "tag:\"quality of life\"", &tags).len() == 2);
        assert!(terms("tag:hud", "", &tags).is_empty());
        assert!(
            terms("is:", "", &tags)
                .iter()
                .all(|t| !t.starts_with("tag:"))
        );
    }

    #[test]
    fn a_tag_counts_every_mod_its_term_matches() {
        let tags = tagged(&[&["HUD"], &["hud", "HUDs"], &["Huds"]]);
        let found = offers("tag:hud", "", &Counted::default(), &tags, &HashMap::new());
        let about: Vec<String> = found.offers.iter().map(|o| o.about.to_string()).collect();
        assert_eq!(about, ["2 mods"]);
        let found = offers("tag:", "", &Counted::default(), &tags, &HashMap::new());
        let all: Vec<(String, String)> = found
            .offers
            .into_iter()
            .map(|o| (o.term, o.about.to_string()))
            .collect();
        assert_eq!(
            all,
            [
                ("tag:HUD".into(), "3 mods".into()),
                ("tag:HUDs".into(), "2 mods".into())
            ]
        );
    }

    #[test]
    fn the_colours_in_use_are_offered_after_colour() {
        let mut mods = vec![blank(), blank()];
        mods[0].colour = "Rose".into();
        mods[1].colour = "Rose".into();
        assert_eq!(terms("colour:", "", &mods), ["colour:Rose"]);
        let mut alone = vec![blank()];
        alone[0].colour = "Red".into();
        assert_eq!(terms("colour:r", "", &alone), ["colour:Red"]);
    }

    #[test]
    fn tags_offered_are_few_and_the_widest_is_named() {
        let many: Vec<Mod> = (0..40)
            .map(|n| Mod {
                tags: vec![format!("tag{n:02}")],
                ..blank()
            })
            .collect();
        let found = offers("tag:", "", &Counted::default(), &many, &HashMap::new());
        assert_eq!(found.offers.len(), MOST_TAGS);
        let widest = offers(
            "has:",
            "",
            &Counted::default(),
            std::iter::empty(),
            &HashMap::new(),
        )
        .widest;
        assert_eq!(widest, "has:languages");
        assert_eq!(
            offers(
                "zzz",
                "",
                &Counted::default(),
                std::iter::empty(),
                &HashMap::new()
            )
            .widest,
            ""
        );
    }

    #[test]
    fn author_and_patch_values_are_offered_most_used_first_with_spaces_as_underscores() {
        let mods = vec![
            Mod {
                author: "Oskar Potocki, Sarg".into(),
                ..blank()
            },
            Mod {
                author: "oskar potocki".into(),
                ..blank()
            },
            Mod {
                author: "Mlie".into(),
                patched: ["harmony.patchall".to_string()].into(),
                ..blank()
            },
        ];
        assert_eq!(
            terms("author:", "", &mods),
            ["author:Oskar_Potocki", "author:Mlie", "author:Sarg"]
        );
        assert_eq!(terms("author:arg", "", &mods), ["author:Sarg"]);
        assert_eq!(terms("author:oskar_p", "", &mods), ["author:Oskar_Potocki"]);
        assert!(terms("author:oskar_potocki", "", &mods).is_empty());
        assert_eq!(terms("!author:m", "", &mods), ["!author:Mlie"]);
        assert_eq!(
            terms("patches:patch", "", &mods),
            ["patches:harmony.patchall"]
        );
        assert!(terms("patches:patch", "patches:harmony.patchall", &mods).is_empty());
    }

    #[test]
    fn def_names_read_are_offered_after_defines_and_patchesdef_most_used_first() {
        let read = |defines: &[&str], patched: &[&str]| {
            let mut facts = Facts::default();
            facts.scanned.defines = (defines.iter())
                .map(|d| crate::mods::defs::Def {
                    kind: "ThingDef".into(),
                    name: d.to_string(),
                })
                .collect();
            facts.scanned.patched = (patched.iter())
                .map(|d| {
                    (
                        d.to_string(),
                        std::sync::Arc::from(std::path::Path::new("")),
                    )
                })
                .collect();
            Arc::new(facts)
        };
        let mods: Vec<Mod> = (0..3)
            .map(|n| Mod {
                installed: Some(ModId::new(0, n)),
                ..blank()
            })
            .collect();
        let facts = HashMap::from([
            (ModId::new(0, 0), read(&["Wood", "Steel"], &["Steel"])),
            (ModId::new(0, 1), read(&["Steel"], &[])),
        ]);
        let terms = |typed: &str, text: &str| -> Vec<String> {
            let found = offers(typed, text, &Counted::default(), &mods, &facts);
            found.offers.into_iter().map(|offer| offer.term).collect()
        };
        assert_eq!(terms("defines:", ""), ["defines:Steel", "defines:Wood"]);
        assert_eq!(terms("!defines:oo", ""), ["!defines:Wood"]);
        assert_eq!(terms("patchesdef:", ""), ["patchesdef:Steel"]);
        assert!(terms("defines:", "defines:steel defines:wood").is_empty());
    }

    #[test]
    fn needs_values_are_the_dlcs_mods_depend_on_most_used_first() {
        let own = |dlcs: &&[&str]| Mod {
            needs_dlcs: dlcs.iter().map(|d| d.to_string()).collect(),
            ..blank()
        };
        let biotech = "ludeon.rimworld.biotech";
        let royalty = "ludeon.rimworld.royalty";
        let each: [&[&str]; 3] = [&[royalty], &[], &[biotech, royalty, ""]];
        let mods: Vec<Mod> = each.iter().map(own).collect();
        let found = offers("needs:", "", &Counted::default(), &mods, &HashMap::new());
        let all: Vec<(String, String)> = found
            .offers
            .into_iter()
            .map(|o| (o.term, o.about.to_string()))
            .collect();
        assert_eq!(
            all,
            [
                (format!("needs:{royalty}"), "2 mods".into()),
                (format!("needs:{biotech}"), "1 mod".into()),
            ]
        );
        let found = offers("needs:roy", "", &Counted::default(), &mods, &HashMap::new());
        assert_eq!(found.offers.len(), 1);
    }

    #[test]
    fn versions_are_offered_newest_first_with_their_mods() {
        let mods = made_for(&["1.6", "1.10", "1.6", "", "1.5"]);
        let found = offers("version:", "", &Counted::default(), &mods, &HashMap::new());
        let all: Vec<(String, String)> = found
            .offers
            .into_iter()
            .map(|o| (o.term, o.about.to_string()))
            .collect();
        assert_eq!(
            all,
            [
                ("version:1.10".into(), "1 mod".into()),
                ("version:1.6".into(), "2 mods".into()),
                ("version:1.5".into(), "1 mod".into()),
            ]
        );
        assert_eq!(terms("!version:1.5", "", &mods), Vec::<String>::new());
        assert_eq!(
            terms("!version:1.", "version:1.6", &mods),
            ["!version:1.10", "!version:1.6", "!version:1.5"]
        );
        assert_eq!(
            terms("version:1.", "version:1.6", &mods),
            ["version:1.10", "version:1.5"]
        );
        assert_eq!(terms("vers", "", &mods), ["version:"]);
    }
}
