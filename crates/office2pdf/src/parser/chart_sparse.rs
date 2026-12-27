//! Point caches that state far more points than they hold.
//!
//! `<c:ptCount>` and `<c:pt idx>` are bare numbers: a few bytes can ask for a
//! million slots, each of which costs memory and drawing time in every series.

use std::borrow::Cow;
use std::collections::HashMap;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};

use super::chart::MAX_CHART_CACHE_POINTS;
use super::xml_util::get_attr_str;

/// The slots a chart may state without holding points for them. A slot of a
/// chart as wide as a slide is a twentieth of a point then.
pub(super) const MAX_SPARSE_SLOTS: usize = 20_000;

/// The slots allowed to a chart that holds `held` points.
pub(super) fn allowed_slots(held: usize) -> usize {
    held.saturating_mul(2)
        .clamp(MAX_SPARSE_SLOTS, MAX_CHART_CACHE_POINTS)
}

/// `xml` with the empty slots of its caches closed up where they are far more
/// than the points held. The points keep their order and, as near as a slot
/// allows, their places.
pub(super) fn close_up_sparse_caches(xml: &str) -> Cow<'_, str> {
    let Some((mut held, highest)) = stated_slots(xml) else {
        return Cow::Borrowed(xml);
    };
    held.sort_unstable();
    held.dedup();
    let slots: usize = allowed_slots(held.len());
    if highest <= slots {
        return Cow::Borrowed(xml);
    }
    let mut places: HashMap<usize, usize> = HashMap::new();
    if held.last().is_some_and(|last| *last >= slots) {
        let mut next: usize = 0;
        for (number, index) in held.iter().enumerate() {
            let still_to_come: usize = held.len() - number;
            let place: usize = (index * slots / highest)
                .max(next)
                .min(slots - still_to_come);
            next = place + 1;
            places.insert(*index, place);
        }
    }
    Cow::Owned(rewritten(xml, slots, &places))
}

/// The indices of all points held and the highest number of slots stated, or
/// nothing where no cache states more than is always allowed.
fn stated_slots(xml: &str) -> Option<(Vec<usize>, usize)> {
    let mut reader = Reader::from_str(xml);
    let mut held: Vec<usize> = Vec::new();
    let (mut highest, mut next): (usize, usize) = (0, 0);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"ptCount" => {
                    highest = highest.max(number(e, b"val").unwrap_or(0));
                    next = 0;
                }
                b"pt" => {
                    let index: usize = number(e, b"idx").unwrap_or(next);
                    next = index.saturating_add(1);
                    if index < MAX_CHART_CACHE_POINTS {
                        held.push(index);
                        highest = highest.max(index + 1);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (highest > MAX_SPARSE_SLOTS).then_some((held, highest.min(MAX_CHART_CACHE_POINTS)))
}

fn number(e: &BytesStart<'_>, name: &[u8]) -> Option<usize> {
    get_attr_str(e, name)?.trim().parse().ok()
}

/// `xml` with every stated count cut to `slots` and every point moved to its
/// place, and what the file says of single points (`<c:dLbl>`, `<c:dPt>`) with
/// it. It ends where `xml` stops being well formed, as reading it does.
fn rewritten(xml: &str, slots: usize, places: &HashMap<usize, usize>) -> String {
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new(Vec::with_capacity(xml.len()));
    let changed = |e: &BytesStart<'_>, of_point: bool| -> Option<BytesStart<'static>> {
        let (name, value): (&str, usize) = match e.local_name().as_ref() {
            b"ptCount" => ("val", number(e, b"val")?.min(slots)),
            b"pt" => {
                let index: usize = number(e, b"idx")?;
                ("idx", *places.get(&index)?)
            }
            // What is said of a point that is not held stays off the others.
            b"idx" if of_point && !places.is_empty() => {
                let index: usize = number(e, b"val")?;
                ("val", places.get(&index).copied().unwrap_or(slots))
            }
            _ => return None,
        };
        let mut start = BytesStart::new(String::from_utf8_lossy(e.name().as_ref()).into_owned());
        for attribute in e.attributes().flatten() {
            if attribute.key.as_ref() != name.as_bytes() {
                start.push_attribute(attribute);
            }
        }
        start.push_attribute((name, value.to_string().as_str()));
        Some(start)
    };
    // `<c:idx>` comes first in what belongs to a point. An entry of a legend
    // that lists the points belongs to one as well.
    let lists_points: bool = lists_points(xml);
    let mut of_point = false;
    while let Ok(event) = reader.read_event() {
        let event = match event {
            Event::Eof => break,
            Event::Start(e) => {
                let event = Event::Start(changed(&e, of_point).unwrap_or_else(|| e.to_owned()));
                of_point = matches!(e.local_name().as_ref(), b"dLbl" | b"dPt")
                    || lists_points && e.local_name().as_ref() == b"legendEntry";
                event
            }
            Event::Empty(e) => {
                let event = Event::Empty(changed(&e, of_point).unwrap_or(e));
                of_point = false;
                event
            }
            other => other,
        };
        if writer.write_event(event).is_err() {
            break;
        }
    }
    String::from_utf8_lossy(&writer.into_inner()).into_owned()
}

/// Whether the chart's legend names its points: a pie's does, and that of a
/// lone series whose points each have a colour.
fn lists_points(xml: &str) -> bool {
    let mut reader = Reader::from_str(xml);
    let (mut is_pie, mut varies): (bool, bool) = (false, false);
    let mut series: usize = 0;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"pieChart" | b"pie3DChart" | b"ofPieChart" | b"doughnutChart" => is_pie = true,
                b"varyColors" => {
                    varies |= !matches!(get_attr_str(e, b"val").as_deref(), Some("0" | "false"));
                }
                b"ser" => series += 1,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return is_pie || varies && series == 1,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(count: usize, points: &[usize]) -> String {
        let points: String = points
            .iter()
            .map(|index| {
                format!(r#"<c:pt idx="{index}" formatCode="0.0"><c:v>{index}</c:v></c:pt>"#)
            })
            .collect();
        format!(r#"<c:numCache><c:ptCount val="{count}"/>{points}</c:numCache>"#)
    }

    fn places(xml: &str) -> Vec<usize> {
        xml.split("idx=\"")
            .skip(1)
            .map(|rest| rest.split_once('"').unwrap().0.parse().unwrap())
            .collect()
    }

    #[test]
    fn caches_that_hold_what_they_state_stay_as_they_are() {
        let dense: Vec<usize> = (0..30_000).collect();
        for xml in [
            cache(0, &[]),
            cache(4, &[0, 1, 2, 3]),
            cache(20_000, &[0]),
            cache(40_000, &dense),
        ] {
            assert!(matches!(close_up_sparse_caches(&xml), Cow::Borrowed(_)));
        }
    }

    #[test]
    fn a_count_far_past_the_points_held_is_cut() {
        assert_eq!(
            close_up_sparse_caches(&cache(1_000_000, &[0, 1, 5])),
            cache(20_000, &[0, 1, 5])
        );
        assert_eq!(
            close_up_sparse_caches(&cache(1_000_000, &[])),
            cache(20_000, &[])
        );
    }

    /// All caches share one map, so that values stay with their names, and one
    /// that holds all its points keeps them where they are.
    #[test]
    fn a_full_cache_beside_a_sparse_one_keeps_its_places() {
        let mut expected: Vec<usize> = (0..45_000).collect();
        let full = cache(45_000, &expected);
        let sparse = cache(1_000_000, &[0, 44_999, 999_999]);
        expected.extend([0, 44_999, 90_001]);
        let is_same = places(&close_up_sparse_caches(&format!("{full}{sparse}"))) == expected;
        assert!(is_same);
    }

    #[test]
    fn a_part_that_breaks_off_is_closed_up_as_far_as_it_goes() {
        let xml = format!("{}</c:oops>", cache(1_000_000, &[0]));
        assert_eq!(close_up_sparse_caches(&xml), cache(20_000, &[0]));
    }

    #[test]
    fn what_is_said_of_a_point_moves_with_it() {
        let of = |place: usize, other: usize| {
            format!(
                r#"<c:ser><c:idx val="7"/><c:dPt><c:idx val="{place}"/></c:dPt><c:dLbl><c:idx val="{place}"/><c:x/></c:dLbl><c:dLbl><c:idx val="{other}"/></c:dLbl><c:trendlineLbl><c:idx val="500000"/></c:trendlineLbl>"#
            )
        };
        let end = "</c:ser>";
        let xml = format!(
            "{}{}{end}",
            of(500_000, 10_001),
            cache(1_000_000, &[0, 500_000, 999_999])
        );
        let closed = close_up_sparse_caches(&xml);
        assert!(closed.starts_with(&of(10_000, 20_000)), "{closed}");
    }

    #[test]
    fn an_entry_of_a_legend_that_lists_points_moves_with_its_point() {
        let of = |plot: &str, place: usize| {
            format!(
                r#"<c:x><c:{plot}><c:ser>{}</c:ser></c:{plot}><c:legendEntry><c:idx val="{place}"/></c:legendEntry></c:x>"#,
                cache(1_000_000, &[0, 500_000, 999_999])
            )
        };
        let entry = |xml: &str| {
            let closed = close_up_sparse_caches(xml).into_owned();
            let at = closed.find("<c:legendEntry>").unwrap();
            closed[at..].to_string()
        };
        assert!(entry(&of("pieChart", 500_000)).contains(r#"val="10000""#));
        // Elsewhere the number is a series'.
        assert!(entry(&of("lineChart", 1)).contains(r#"val="1""#));
        assert!(entry(&of("lineChart", 500_000)).contains(r#"val="500000""#));
    }

    #[test]
    fn points_far_apart_keep_their_order_and_places() {
        let xml = cache(1_000_000, &[0, 1, 500_000, 999_998, 999_999]);
        let closed = close_up_sparse_caches(&xml);
        assert_eq!(places(&closed), [0, 1, 10_000, 19_998, 19_999]);
        assert!(closed.contains(r#"<c:v>999999</c:v>"#));
        assert!(closed.contains(r#"formatCode="0.0""#));
    }
}
