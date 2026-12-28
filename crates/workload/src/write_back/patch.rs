//! The text-patching layer of write-back: computes minimal edits to a single
//! line's text so that it resolves to its target state. Evaluates no
//! progression: the caller says which sets, and which `lp` arguments, the line
//! must end up with. Replaces tokens in place where possible, splits and reprints
//! set groups only when their sets diverge, removes or rewrites section-wide
//! overrides only when they can no longer hold, and inserts overrides for
//! reusing lines immediately after their reuse section.

use std::collections::HashSet;
use std::ops::Range;

use super::target::{Set, Variation};
use crate::scan::{is_space, is_space_or_continuation};
use crate::sets::Picked;
use crate::{
    Decimal, ExerciseLine, LinearProgression, Load, LoadUnit, Modifier, SectionKind, SetGroup,
    SetList,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LineEdit {
    pub(super) range: Range<usize>,
    pub(super) text: String,
}

pub(super) fn edit(range: Range<usize>, text: String) -> LineEdit {
    LineEdit { range, text }
}

pub(super) fn apply(text: &str, edits: &[LineEdit]) -> String {
    let edits = edits.iter();
    let edits = edits.map(|edit| (edit.range.clone(), edit.text.as_str()));
    splice(text, edits.collect()).0
}

type Replaced = (Range<usize>, Range<usize>);

/// Applies edits in source order, placing insertions before replacements at
/// the same offset and preserving input order for identical ranges. If an edit
/// starts inside a region already replaced by an earlier edit, it's clamped to
/// apply immediately after that region, so returned `(before, after)` byte
/// ranges never overlap.
pub(super) fn splice(text: &str, mut edits: Vec<(Range<usize>, &str)>) -> (String, Vec<Replaced>) {
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut made = Vec::with_capacity(edits.len());
    for (range, new) in edits {
        let before = range.start.max(at)..range.end.max(at);
        out.push_str(&text[at..before.start]);
        let after = out.len()..out.len() + new.len();
        out.push_str(new);
        at = before.end;
        made.push((before, after));
    }
    out.push_str(&text[at..]);
    (out, made)
}

pub(super) type Meaning<'a> = dyn Fn(&str) -> Option<Vec<Variation>> + 'a;

pub(super) fn own_lists(
    text: &str,
    line: &ExerciseLine,
    target: &[Variation],
    meaning: &Meaning<'_>,
) -> Vec<LineEdit> {
    let WideEdits {
        mut edits,
        sections_to_reprint,
    } = WideLoads::of(line).edits(text, line, target);
    let Some(current) = meaning(&apply(text, &edits)) else {
        return edits;
    };
    let lists = line.sections().iter().enumerate();
    let lists = lists.filter_map(|(index, section)| match section.kind() {
        SectionKind::Sets(list) => Some((index, section.span(), list)),
        _ => None,
    });
    for ((index, span, list), (variation, wanted_variation)) in
        lists.zip(current.iter().zip(target))
    {
        if sections_to_reprint.contains(&index) {
            edits.push(reprint_list(text, span, list, &wanted_variation.sets));
            continue;
        }
        let sets = variation.sets.iter().zip(&wanted_variation.sets);
        let mut sets = sets.map(|(now, wanted)| SetChange { now, wanted });
        for group in list.groups() {
            let count = usize::try_from(group.count()).unwrap_or(usize::MAX);
            let sets: Vec<_> = sets.by_ref().take(count).collect();
            edits.extend(group_edits(group, &sets));
        }
    }
    edits
}

pub(super) fn reused_lists(
    text: &str,
    line: &ExerciseLine,
    now: &[Variation],
    target: &[Variation],
    meaning: &Meaning<'_>,
) -> Vec<LineEdit> {
    let wide = WideLoads::of(line);
    let reuse = line.sections().iter().rev();
    let mut reuse = reuse.filter(|section| matches!(section.kind(), SectionKind::Reuse(_)));
    let reuse = reuse
        .next()
        .expect("a line that reuses has a reuse section");
    let after_reuse = content(text, reuse.span()).end;
    let only_loads = now.len() == target.len()
        && now.iter().zip(target).all(|(now, wanted)| {
            now.current == wanted.current
                && now.sets.len() == wanted.sets.len()
                && (now.sets.iter().zip(&wanted.sets)).all(|(now, wanted)| {
                    Set {
                        load: wanted.load.clone(),
                        ..now.clone()
                    } == *wanted
                })
        });
    if let (true, Some((amount, unit))) = (only_loads, uniform_load(target)) {
        let asks = target.iter().flat_map(|variation| &variation.sets);
        let load = Load::new(amount.clone(), unit, asks.clone().all(|set| set.asks));
        let edits = match wide.in_effect() {
            Some(token) => vec![replace_load(token, amount, unit)],
            None => vec![edit(after_reuse..after_reuse, format!(" / {load}"))],
        };
        if meaning(&apply(text, &edits)).as_deref() == Some(target) {
            return edits;
        }
    }
    let lists = target.iter().enumerate().map(|(index, variation)| {
        let mark = if variation.current && index > 0 {
            "!"
        } else {
            ""
        };
        format!("{mark}{}", runs(&variation.sets).join(", "))
    });
    let lists = format!(" / {}", lists.collect::<Vec<_>>().join(" / "));
    let mut edits = wide.edits(text, line, target).edits;
    edits.push(edit(after_reuse..after_reuse, lists));
    edits
}

pub(super) fn counters(written: &LinearProgression, wanted: &LinearProgression) -> Vec<LineEdit> {
    let spans = &written.spans().arguments;
    let (old, new) = (written.arguments(), wanted.arguments());
    let replaced = spans.iter().zip(old.iter().zip(&new));
    let replaced =
        replaced.filter(|(_, (old_argument, new_argument))| old_argument != new_argument);
    let mut edits: Vec<_> = replaced
        .map(|(span, (_, new_argument))| edit(span.clone(), new_argument.clone()))
        .collect();
    let appended = new.get(spans.len()..).unwrap_or_default();
    if let (Some(last), false) = (spans.last(), appended.is_empty()) {
        edits.push(edit(
            last.end..last.end,
            format!(", {}", appended.join(", ")),
        ));
    }
    edits
}

pub(super) fn line_end(text: &str) -> usize {
    text.trim_end_matches(is_space_or_continuation).len()
}

fn content(text: &str, span: Range<usize>) -> Range<usize> {
    let inner = &text[span.clone()];
    let start = span.start + inner.len() - inner.trim_start_matches(is_space_or_continuation).len();
    let end = span.start + inner.trim_end_matches(is_space_or_continuation).len();
    start..end.max(start)
}

struct Written<'a> {
    load: &'a Load,
    span: Range<usize>,
}

struct WidePart<'a> {
    section: usize,
    loads: Vec<Written<'a>>,
}

struct WideLoads<'a> {
    parts: Vec<WidePart<'a>>,
}

struct WideEdits {
    edits: Vec<LineEdit>,
    sections_to_reprint: HashSet<usize>,
}

struct SetChange<'a> {
    now: &'a Set,
    wanted: &'a Set,
}

impl<'a> WideLoads<'a> {
    fn of(line: &'a ExerciseLine) -> Self {
        let mut parts = Vec::new();
        for (index, section) in line.sections().iter().enumerate() {
            let written: Vec<(&[Modifier], &[Range<usize>])> = match section.kind() {
                SectionKind::Overrides(values) => {
                    let groups = values.groups().iter().map(Vec::as_slice);
                    groups
                        .zip(values.spans().iter().map(Vec::as_slice))
                        .collect()
                }
                SectionKind::Sets(list) => {
                    let groups = list.section_wide().iter().map(Vec::as_slice);
                    let spans = list.section_wide_spans().iter().map(Vec::as_slice);
                    groups.zip(spans).collect()
                }
                _ => continue,
            };
            for (modifiers, spans) in written {
                let loads = modifiers.iter().zip(spans);
                let loads = loads.filter_map(|(modifier, span)| match modifier {
                    Modifier::Load(load) => Some(Written {
                        load,
                        span: span.clone(),
                    }),
                    _ => None,
                });
                parts.push(WidePart {
                    section: index,
                    loads: loads.collect(),
                });
            }
        }
        Self { parts }
    }

    fn in_effect(&self) -> Option<&Written<'a>> {
        let first = |percent: bool| {
            let mut loads = self.parts.iter().flat_map(|part| &part.loads);
            loads.find(|written| (written.load.unit() == LoadUnit::Percent) == percent)
        };
        first(false).or_else(|| first(true))
    }

    fn edits(&self, text: &str, line: &ExerciseLine, target: &[Variation]) -> WideEdits {
        let mut edits = Vec::new();
        let mut sections_to_reprint = HashSet::new();
        let Some(token) = self.in_effect() else {
            return WideEdits {
                edits,
                sections_to_reprint,
            };
        };
        if let Some((amount, unit)) = uniform_load(target) {
            if token.load.amount() != amount || token.load.unit() != unit {
                edits.push(replace_load(token, amount, unit));
            }
            return WideEdits {
                edits,
                sections_to_reprint,
            };
        }
        let with_loads = self.parts.iter().filter(|part| !part.loads.is_empty());
        let sections: HashSet<usize> = with_loads.map(|part| part.section).collect();
        for (index, section) in line.sections().iter().enumerate() {
            if !sections.contains(&index) {
                continue;
            }
            let SectionKind::Overrides(values) = section.kind() else {
                sections_to_reprint.insert(index);
                continue;
            };
            let parts = without_loads(values.groups());
            let span = section.span();
            if parts.is_empty() {
                let header = text[..line.header_span().end].trim_end_matches(is_space);
                let before = text[..span.start - 1].trim_end_matches(is_space_or_continuation);
                let whole = before.len().max(header.len())..content(text, span).end;
                edits.push(edit(whole, String::new()));
            } else {
                edits.push(edit(content(text, span), parts.join(", ")));
            }
        }
        WideEdits {
            edits,
            sections_to_reprint,
        }
    }
}

fn without_loads(parts: &[Vec<Modifier>]) -> Vec<String> {
    let parts = parts.iter().map(|part| {
        let kept = part
            .iter()
            .filter(|modifier| !matches!(modifier, Modifier::Load(_)));
        kept.map(Modifier::to_string).collect::<Vec<_>>().join(" ")
    });
    parts.filter(|part| !part.is_empty()).collect()
}

fn replace_load(token: &Written<'_>, amount: &Decimal, unit: LoadUnit) -> LineEdit {
    let load = Load::new(amount.clone(), unit, token.load.asks());
    edit(token.span.clone(), load.to_string())
}

fn uniform_load(variations: &[Variation]) -> Option<(&Decimal, LoadUnit)> {
    let sets = variations.iter().flat_map(|variation| &variation.sets);
    let mut loads = sets.map(|set| set.load.as_ref());
    let first = loads.next().flatten()?;
    let same = loads.all(|load| load == Some(first));
    same.then_some((&first.0, first.1))
}

fn reprint_list(text: &str, span: Range<usize>, list: &SetList, sets: &[Set]) -> LineEdit {
    let mark = if list.is_current() { "!" } else { "" };
    let mut parts = runs(sets);
    parts.extend(without_loads(list.section_wide()));
    edit(content(text, span), format!("{mark}{}", parts.join(", ")))
}

fn group_edits(group: &SetGroup, sets: &[SetChange<'_>]) -> Vec<LineEdit> {
    let differs = sets.iter().any(|set| set.now != set.wanted);
    let Some((was, first)) = (sets.first().filter(|_| differs)).map(|set| (set.now, set.wanted))
    else {
        return Vec::new();
    };
    let spans = group.spans();
    let wanted = || sets.iter().map(|set| set.wanted);
    let uniform = wanted().all(|set| set == first);
    let reps_change = (first.min, first.max, first.amrap) != (was.min, was.max, was.amrap);
    let unchanged_otherwise = Set {
        min: first.min,
        max: first.max,
        amrap: first.amrap,
        load: first.load.clone(),
        ..was.clone()
    } == *first;
    let second_item = group.second_count_and_reps().is_some();
    let loses_load = first.load.is_none() && was.load.is_some();
    if !uniform || !unchanged_otherwise || reps_change && second_item || loses_load {
        return vec![edit(spans.group.clone(), runs(wanted()).join(", "))];
    }
    let mut edits = Vec::new();
    if reps_change {
        let item = format!("{}x{}", group.count(), reps(first));
        edits.push(edit(spans.count_and_reps.clone(), item));
    }
    if let (Some((amount, unit)), true) = (&first.load, first.load != was.load) {
        let picked = Picked::of(group.modifiers()).load();
        let mut own = group.modifiers().iter().zip(&spans.modifiers);
        let own = own.find(|(modifier, _)| match modifier {
            Modifier::Load(load) => Some(load) == picked,
            _ => false,
        });
        match own {
            Some((Modifier::Load(load), span)) => {
                let written = Written {
                    load,
                    span: span.clone(),
                };
                edits.push(replace_load(&written, amount, *unit));
            }
            _ => {
                let at = spans.group.end;
                let load = Load::new(amount.clone(), *unit, false);
                edits.push(edit(at..at, format!(" {load}")));
            }
        }
    }
    edits
}

/// Placeholder for an empty set variation so it preserves its position (a
/// blank section is skipped by the parser rather than read as a set list).
const NO_SETS: &str = "0x1";

fn runs<'a>(sets: impl IntoIterator<Item = &'a Set>) -> Vec<String> {
    let mut runs: Vec<(usize, &Set)> = Vec::new();
    for set in sets {
        match runs.last_mut() {
            Some((count, last)) if *last == set => *count += 1,
            _ => runs.push((1, set)),
        }
    }
    if runs.is_empty() {
        return vec![NO_SETS.to_owned()];
    }
    let runs = runs.into_iter();
    runs.map(|(count, set)| group(count, set)).collect()
}

fn reps(set: &Set) -> String {
    let max = set.max.map_or(String::new(), |max| format!("-{max}"));
    let amrap = if set.amrap { "+" } else { "" };
    format!("{}{max}{amrap}", set.min)
}

fn group(count: usize, set: &Set) -> String {
    let mut parts = vec![format!("{count}x{}", reps(set))];
    match &set.load {
        Some((amount, unit)) => parts.push(Load::new(amount.clone(), *unit, set.asks).to_string()),
        None if set.asks => parts.push("?+".to_owned()),
        None => {}
    }
    if let Some(rpe) = &set.rpe {
        parts.push(rpe.to_string());
    }
    match (set.timer, set.rest) {
        (Some(timer), rest) => {
            let up = if timer.counts_up { "+" } else { "" };
            let rest = rest.map_or("?".to_owned(), |rest| format!("{rest}s"));
            parts.push(format!("{}s{up}|{rest}", timer.seconds));
        }
        (None, Some(rest)) => parts.push(format!("{rest}s")),
        (None, None) => {}
    }
    if set.auto {
        parts.push("auto".to_owned());
    }
    if let Some(label) = &set.label {
        parts.push(format!("({label})"));
    }
    parts.join(" ")
}
