//! Adds the [`Comment`]s of charts to a finished PDF.
//!
//! The PDF stays as it is, byte for byte: an incremental update after its end
//! (ISO 32000-1, 7.5.6) replaces the dictionaries of the pages that get
//! comments, which keep their contents.

use std::collections::BTreeMap;

use lopdf::{Dictionary, IncrementalDocument, Object, ObjectId, Stream, dictionary, text_string};

use super::chart_comments::{Comment, Role};
use crate::error::ConvertError;

/// The key of the private data in each comment, documented in the README:
/// other programs read it. A change to what is there already needs a new
/// [`VERSION`].
pub(crate) const PRIVATE_KEY: &str = "Office2PDF_ChartText";
pub(crate) const VERSION: i64 = 1;

/// Print, which PDF/A demands, and Locked: the comment cannot be moved or
/// deleted by accident. No ReadOnly, for then a reader need not show its text.
const FLAGS: i64 = 4 | 128;

fn failed(error: lopdf::Error) -> ConvertError {
    ConvertError::Render(format!("adding comments to the PDF failed: {error}"))
}

fn numbers(values: impl IntoIterator<Item = f64>) -> Object {
    let rounded = |value: f64| Object::Real(((value * 1000.0).round() / 1000.0) as f32);
    Object::Array(values.into_iter().map(rounded).collect())
}

/// The upright box round the comment's corners, on hundredths of a point that
/// take in all of it.
fn rect(comment: &Comment) -> [f64; 4] {
    let xs = comment.corners.map(|(x, _)| x);
    let ys = comment.corners.map(|(_, y)| y);
    let least = |values: [f64; 4]| values.into_iter().fold(f64::INFINITY, f64::min);
    let most = |values: [f64; 4]| values.into_iter().fold(f64::NEG_INFINITY, f64::max);
    let down = |value: f64| (value * 100.0).floor() / 100.0;
    let up = |value: f64| (value * 100.0).ceil() / 100.0;
    [down(least(xs)), down(least(ys)), up(most(xs)), up(most(ys))]
}

/// What a reader of the PDF is shown.
pub(crate) fn wording(comment: &Comment) -> String {
    let in_line = |name: &String| name.split_whitespace().collect::<Vec<_>>().join(" ");
    let names: Vec<String> = comment.names.iter().map(in_line).collect();
    let what: &str = match comment.role {
        Role::Category => "axis",
        Role::Series => "series",
        Role::Legend => "legend",
        Role::Label => "label",
    };
    if comment.visible.is_some() {
        format!("Full {what} text: {}", names.join(" "))
    } else {
        format!(
            "Full {what} text, not shown for lack of room:\n{}",
            names.join("\n")
        )
    }
}

fn annotation(comment: &Comment, name: String, appearance: ObjectId) -> Dictionary {
    let mut private = dictionary! {
        "Type" => PRIVATE_KEY,
        "Version" => VERSION,
        "Kind" => if comment.visible.is_some() { "Cut" } else { "Dropped" },
        "Role" => comment.role.name(),
        "FullText" => comment.names.iter().map(|name| text_string(name)).collect::<Vec<_>>(),
        "Quad" => numbers(comment.corners.into_iter().flat_map(|(x, y)| [x, y])),
    };
    if let Some(visible) = &comment.visible {
        private.set("VisibleText", text_string(&visible.text));
        private.set("AddedEllipsis", visible.ellipsis);
        if let Some(ranges) = &visible.ranges {
            let ends = ranges.iter().flat_map(|(from, to)| [*from, *to]);
            let ends: Vec<Object> = ends.map(|end| Object::Integer(end as i64)).collect();
            private.set("VisibleRanges", ends);
        }
    }
    // No /P: it is optional, and a program that copies the page by what it
    // refers to would copy it twice.
    dictionary! {
        "Type" => "Annot",
        "Subtype" => "Square",
        "Rect" => numbers(rect(comment)),
        "Contents" => text_string(&wording(comment)),
        "NM" => Object::string_literal(name),
        "F" => FLAGS,
        "BS" => dictionary! { "W" => 0 },
        // Nothing is drawn: neither by the appearance nor, in a viewer that
        // makes its own, by a border without a width.
        "AP" => dictionary! { "N" => appearance },
        PRIVATE_KEY => private,
    }
}

/// `pdf` with `comments` on its pages.
pub(crate) fn write(pdf: Vec<u8>, comments: &[Comment]) -> Result<Vec<u8>, ConvertError> {
    if comments.is_empty() {
        return Ok(pdf);
    }
    let mut document = IncrementalDocument::load_from(pdf.as_slice()).map_err(failed)?;
    let pages: BTreeMap<u32, ObjectId> = document.get_prev_documents().get_pages();
    let appearance: ObjectId = document.new_document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
            "Resources" => Dictionary::new(),
        },
        Vec::new(),
    ));
    let mut added: Vec<(ObjectId, ObjectId, &Comment)> = Vec::new();
    for on_page in comments.chunk_by(|one, next| one.page == next.page) {
        let page: ObjectId = *u32::try_from(on_page[0].page + 1)
            .ok()
            .and_then(|number| pages.get(&number))
            .ok_or_else(|| ConvertError::Render("a chart is on no page of the PDF".to_string()))?;
        document
            .opt_clone_object_to_new_document(page)
            .map_err(failed)?;
        let mut all: Vec<Object> = {
            let old: &lopdf::Document = document.get_prev_documents();
            old.get_dictionary(page)
                .and_then(|page| page.get(b"Annots"))
                .and_then(|annotations| old.dereference(annotations))
                .and_then(|(_, annotations)| annotations.as_array())
                .cloned()
                .unwrap_or_default()
        };
        for (number, comment) in on_page.iter().enumerate() {
            let name: String = format!("office2pdf-chart-text-{}", number + 1);
            let id: ObjectId =
                (document.new_document).add_object(annotation(comment, name, appearance));
            all.push(id.into());
            added.push((page, id, comment));
        }
        (document.new_document)
            .get_dictionary_mut(page)
            .map_err(failed)?
            .set("Annots", all);
    }
    tag(&mut document, &added).map_err(failed)?;
    let mut out: Vec<u8> = Vec::new();
    document.save_to(&mut out).map_err(|error| {
        ConvertError::Render(format!("adding comments to the PDF failed: {error}"))
    })?;
    Ok(out)
}

/// Give the comments of a tagged PDF their place in its structure, at the end
/// of the document, as PDF/UA demands.
fn tag(
    document: &mut IncrementalDocument,
    added: &[(ObjectId, ObjectId, &Comment)],
) -> lopdf::Result<()> {
    let old: &lopdf::Document = document.get_prev_documents();
    let Ok(root) = old
        .catalog()?
        .get(b"StructTreeRoot")
        .and_then(Object::as_reference)
    else {
        return Ok(());
    };
    let mut tree: Dictionary = old.get_dictionary(root)?.clone();
    // Typst makes one element for the whole document, and numbers the pages'
    // contents in a flat list.
    let top: ObjectId = match tree.get(b"K")? {
        Object::Array(kids) => (kids.first())
            .ok_or(lopdf::Error::DictKey("K".to_string()))?
            .as_reference()?,
        kid => kid.as_reference()?,
    };
    let mut element: Dictionary = old.get_dictionary(top)?.clone();
    let mut kids: Vec<Object> = match element.get(b"K") {
        Ok(Object::Array(kids)) => kids.clone(),
        Ok(kid) => vec![kid.clone()],
        Err(_) => Vec::new(),
    };
    let mut parents: Dictionary = old
        .dereference(tree.get(b"ParentTree")?)?
        .1
        .as_dict()?
        .clone();
    let mut places: Vec<Object> = parents.get(b"Nums")?.as_array()?.clone();
    let next: i64 = tree.get(b"ParentTreeNextKey")?.as_i64()?;
    let count: i64 = added.len() as i64;
    let new: &mut lopdf::Document = &mut document.new_document;
    for (key, (page, id, comment)) in (next..).zip(added) {
        let place: ObjectId = new.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Annot",
            "P" => top,
            "Pg" => *page,
            "Alt" => text_string(&wording(comment)),
            "K" => dictionary! { "Type" => "OBJR", "Pg" => *page, "Obj" => *id },
        });
        new.get_dictionary_mut(*id)?.set("StructParent", key);
        // The order of the Tab key then follows the structure.
        new.get_dictionary_mut(*page)?.set("Tabs", "S");
        places.extend([key.into(), place.into()]);
        kids.push(place.into());
    }
    parents.set("Nums", places);
    element.set("K", kids);
    tree.set("ParentTree", parents);
    tree.set("ParentTreeNextKey", next + count);
    new.set_object(top, element);
    new.set_object(root, tree);
    Ok(())
}
