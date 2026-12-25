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
    rewritten(xml, slots, &places).map_or(Cow::Borrowed(xml), Cow::Owned)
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
/// place.
fn rewritten(xml: &str, slots: usize, places: &HashMap<usize, usize>) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new(Vec::with_capacity(xml.len()));
    let changed = |e: &BytesStart<'_>| -> Option<BytesStart<'static>> {
        let (name, value): (&str, usize) = match e.local_name().as_ref() {
            b"ptCount" => ("val", number(e, b"val")?.min(slots)),
            b"pt" => {
                let index: usize = number(e, b"idx")?;
                ("idx", *places.get(&index)?)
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
    loop {
        let event = match reader.read_event().ok()? {
            Event::Eof => break,
            Event::Start(e) => Event::Start(changed(&e).unwrap_or(e)),
            Event::Empty(e) => Event::Empty(changed(&e).unwrap_or(e)),
            other => other,
        };
        writer.write_event(event).ok()?;
    }
    String::from_utf8(writer.into_inner()).ok()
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

    #[test]
    fn points_far_apart_keep_their_order_and_places() {
        let xml = cache(1_000_000, &[0, 1, 500_000, 999_998, 999_999]);
        let closed = close_up_sparse_caches(&xml);
        let places: Vec<usize> = closed
            .split("idx=\"")
            .skip(1)
            .map(|rest| rest.split_once('"').unwrap().0.parse().unwrap())
            .collect();
        assert_eq!(places, [0, 1, 10_000, 19_998, 19_999]);
        assert!(closed.contains(r#"<c:v>999999</c:v>"#));
        assert!(closed.contains(r#"formatCode="0.0""#));
    }
}
