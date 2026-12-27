//! A slide's equations (`m:oMath`), written as Typst maths.
//!
//! The Word converter (`omml`) reads the text of an equation as Typst source,
//! which turns `pi` into π and lets a stray `#` or `$` break the page. Here
//! every character is an escape, so that text stays what it is and nothing in
//! a file can run as code.

use std::fmt::Write as _;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::*;
use crate::ir::EquationOperator;

/// Structures inside one another deeper than this print as plain text.
const MAX_DEPTH: usize = 12;

/// How deep the XML itself is followed.
const MAX_TREE_DEPTH: usize = 160;

/// A space typed in an equation, in Cambria Math.
const SPACE: &str = "#h(0.25em)";

/// An element of an equation: its name, its `m:val`, text and children.
#[derive(Default)]
struct Node {
    name: Vec<u8>,
    value: Option<String>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn open(element: &BytesStart<'_>) -> Self {
        Self {
            name: element.local_name().as_ref().to_vec(),
            value: get_attr_str(element, b"val"),
            ..Self::default()
        }
    }

    fn child(&self, name: &[u8]) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    /// The value of a property in the element's own `…Pr`. A property without
    /// a value stands there for "on".
    fn property(&self, name: &[u8]) -> Option<&str> {
        self.children
            .iter()
            .filter(|child| child.name.ends_with(b"Pr"))
            .find_map(|properties| properties.child(name))
            .map(|property| property.value.as_deref().unwrap_or("1"))
    }

    fn is_on(&self, name: &[u8]) -> bool {
        self.property(name)
            .is_some_and(|value| !matches!(value, "0" | "off" | "false"))
    }
}

/// Where in an equation something stands.
#[derive(Clone, Copy)]
struct Scope {
    depth: usize,
    /// In a row whose `&` lines it up with the others.
    aligned: bool,
    /// At full size, on a line of its own.
    display: bool,
    /// Where a fraction is at full size: anywhere but in a script.
    full_fractions: bool,
}

impl Scope {
    fn inside(self) -> Self {
        Self {
            depth: self.depth + 1,
            aligned: false,
            ..self
        }
    }

    /// In a fraction or a matrix.
    fn small(self) -> Self {
        Self {
            display: false,
            ..self
        }
    }

    fn script(self) -> Self {
        Self {
            full_fractions: false,
            ..self.small()
        }
    }
}

/// The tree of an equation's XML. Tags left open end with the text, and
/// elements nested too deep to print are left out.
fn tree(xml: &str) -> Node {
    let mut reader = Reader::from_str(xml);
    let mut open = vec![Node::default()];
    let mut too_deep = 0_usize;
    let close = |open: &mut Vec<Node>| {
        if open.len() > 1
            && let Some(node) = open.pop()
            && let Some(parent) = open.last_mut()
        {
            parent.children.push(node);
        }
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(_)) if open.len() > MAX_TREE_DEPTH => too_deep += 1,
            Ok(Event::End(_)) if too_deep > 0 => too_deep -= 1,
            Ok(Event::Start(element)) => open.push(Node::open(&element)),
            Ok(Event::Empty(element)) => {
                if let Some(parent) = open.last_mut() {
                    parent.children.push(Node::open(&element));
                }
            }
            Ok(Event::End(_)) => close(&mut open),
            Ok(Event::Text(text)) => {
                if let Some(node) = open.last_mut()
                    && let Ok(text) = text.xml_content(crate::parser::xml_util::OOXML_XML_VERSION)
                {
                    node.text.push_str(&text);
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if let Some(node) = open.last_mut()
                    && let Some(text) = crate::parser::xml_util::decode_general_ref(&reference)
                {
                    node.text.push_str(&text);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().unwrap_or_default()
}

/// The Typst maths of what an `m:oMath` element holds, without dollar signs:
/// one part for each stretch that a line may end after.
pub(super) fn typst_math(xml: &str, display: bool) -> Vec<MathEquation> {
    let scope = Scope {
        depth: 0,
        aligned: false,
        display,
        full_fractions: display,
    };
    let part = |content: &str, opens_with| MathEquation {
        content: content.to_string(),
        display,
        opens_with,
    };
    let mut parts = vec![part("", EquationOperator::None)];
    // Whether an operator now stands between two terms.
    let mut follows_term = false;
    for node in &tree(xml).children {
        if node.name != b"r" {
            let written = &mut parts.last_mut().expect("there is always a part").content;
            let before = written.len();
            write_node(written, node, scope);
            follows_term |= written.len() > before;
            continue;
        }
        let text = run_text(node);
        let mut start = 0;
        for (offset, character) in text.char_indices() {
            if character.is_whitespace() {
                continue;
            }
            if follows_term && is_operator(character) {
                let written = &mut parts.last_mut().expect("there is always a part").content;
                let operator = if is_binary(character) {
                    EquationOperator::Binary
                } else {
                    EquationOperator::Relation
                };
                // Within text a line ends after an operator, and the next one
                // starts without the room that follows it.
                let end = if display {
                    offset
                } else {
                    offset + character.len_utf8()
                };
                write_run(written, node, &text[start..end], false);
                start = end;
                let opening = match operator {
                    // An empty term keeps the operator between two terms.
                    _ if display => "#math.class(\"normal\", box())",
                    EquationOperator::Relation => "#h(5em / 18)",
                    _ => "#h(4em / 18)",
                };
                parts.push(part(opening, operator));
            }
            follows_term = !is_operator(character) && !is_opening(character);
        }
        let written = &mut parts.last_mut().expect("there is always a part").content;
        write_run(written, node, &text[start..], false);
    }
    parts.retain(|part| !part.content.is_empty());
    parts
}

/// Signs PowerPoint starts a new line before, or within text after.
fn is_operator(character: char) -> bool {
    matches!(
        character,
        '+' | '-' | '*' | '<' | '=' | '>' | '\u{B1}' | '\u{B7}' | '\u{D7}' | '\u{F7}'
            | '\u{2190}'..='\u{21FF}'
            | '\u{2208}'..='\u{220D}'
            | '\u{2212}'..='\u{2214}'
            | '\u{2217}'..='\u{2219}'
            | '\u{2227}'..='\u{222A}'
            | '\u{223C}'..='\u{22BD}'
            | '\u{22C4}'..='\u{22EE}'
            | '\u{27F5}'..='\u{27FF}'
            | '\u{2A7D}'..='\u{2AE4}'
    )
}

/// The operators that stand closer to their terms than a relation does.
fn is_binary(character: char) -> bool {
    matches!(
        character,
        '+' | '-' | '*' | '\u{B1}' | '\u{B7}' | '\u{D7}' | '\u{F7}'
            | '\u{2212}'..='\u{2214}'
            | '\u{2217}'..='\u{2219}'
            | '\u{2227}'..='\u{222A}'
            | '\u{228C}'..='\u{228E}'
            | '\u{2293}'..='\u{22A1}'
            | '\u{22C4}'..='\u{22C7}'
            | '\u{22C9}'..='\u{22CC}'
    )
}

fn is_opening(character: char) -> bool {
    matches!(
        character,
        '(' | '[' | '{' | '\u{27E8}' | '\u{2308}' | '\u{230A}'
    )
}

fn write_children(out: &mut String, node: &Node, scope: Scope) {
    for child in &node.children {
        write_node(out, child, scope);
    }
}

/// `$…$` around what an element holds, to pass to a function.
fn group(node: Option<&Node>, scope: Scope) -> String {
    let mut out = String::new();
    if let Some(node) = node {
        write_children(&mut out, node, scope);
    }
    format!("${out}$")
}

fn escaped(out: &mut String, character: char) {
    let _ = write!(out, "\\u{{{:x}}}", u32::from(character));
}

fn symbol_of(character: char) -> String {
    symbol(character.encode_utf8(&mut [0; 4]))
}

fn symbol(text: &str) -> String {
    let mut out = String::new();
    for character in text.chars() {
        escaped(&mut out, character);
    }
    format!("${out}$")
}

/// Text that keeps its own spacing: words, and numbers with a decimal comma.
fn verbatim(out: &mut String, text: &str) {
    out.push_str("#\"");
    for character in text.chars() {
        let _ = write!(out, "\\u{{{:x}}}", u32::from(character));
    }
    out.push_str("\";");
}

/// The slanted letter an equation prints for a plain one.
fn math_italic(character: char) -> char {
    let slanted = match character {
        'h' => 0x210E,
        'A'..='Z' => u32::from(character) - u32::from('A') + 0x1D434,
        'a'..='z' => u32::from(character) - u32::from('a') + 0x1D44E,
        '\u{391}'..='\u{3A9}' => u32::from(character) - 0x391 + 0x1D6E2,
        '\u{3B1}'..='\u{3C9}' => u32::from(character) - 0x3B1 + 0x1D6FC,
        _ => return character,
    };
    char::from_u32(slanted).unwrap_or(character)
}

/// Write a run's characters. `aligned` keeps the `&` that lines up the rows of
/// an equation array; `faced` text has a style of its own.
fn write_text(out: &mut String, text: &str, aligned: bool, faced: bool) {
    let characters: Vec<char> = text.chars().collect();
    let mut index = 0;
    while let Some(&character) = characters.get(index) {
        let number = if character.is_ascii_digit() {
            characters[index..]
                .iter()
                .take_while(|next| next.is_ascii_digit() || matches!(next, ',' | '.'))
                .count()
        } else {
            0
        };
        let number = characters[index..index + number]
            .iter()
            .rposition(char::is_ascii_digit)
            .map_or(0, |last| last + 1);
        if number > 2 {
            verbatim(
                out,
                &characters[index..index + number].iter().collect::<String>(),
            );
            index += number;
            continue;
        }
        // Between two letters goes no room for the slant of the first, which
        // Typst leaves after each symbol of its own.
        let letters = if faced {
            0
        } else {
            characters[index..]
                .iter()
                .take_while(|next| next.is_alphabetic())
                .count()
        };
        if letters > 1 {
            let word: String = characters[index..index + letters - 1]
                .iter()
                .copied()
                .map(math_italic)
                .collect();
            verbatim(out, &word);
            index += letters - 1;
            continue;
        }
        index += 1;
        match character {
            '&' if aligned => out.push('&'),
            '&' => {}
            '-' => escaped(out, '\u{2212}'),
            '*' => escaped(out, '\u{2217}'),
            // Marks that only say how a formula is read.
            '\u{2061}'..='\u{2064}' | '\u{200B}' => {}
            character if character.is_whitespace() => {
                out.push_str(SPACE);
            }
            character if character.is_control() => {}
            // They stand against what is before them, as a comma does.
            ':' | '!' => {
                let _ = write!(
                    out,
                    "#math.class(\"punctuation\", {})",
                    symbol_of(character)
                );
            }
            // Typst slants the other letters itself.
            '\u{391}'..='\u{3A9}' if !faced => escaped(out, math_italic(character)),
            character => escaped(out, character),
        }
    }
}

fn run_text(node: &Node) -> String {
    node.children
        .iter()
        .map(|child| match child.name.as_slice() {
            b"t" => child.text.as_str(),
            b"br" => " ",
            _ => "",
        })
        .collect()
}

/// Write `text`, which is all or a part of what the run `node` holds.
fn write_run(out: &mut String, node: &Node, text: &str, aligned: bool) {
    if text.is_empty() {
        return;
    }
    if node.is_on(b"nor") {
        verbatim(out, text);
        return;
    }
    let face = match node.property(b"scr") {
        Some("script") => Some("cal"),
        Some("fraktur") => Some("frak"),
        Some("double-struck") => Some("bb"),
        Some("sans-serif") => Some("sans"),
        Some("monospace") => Some("mono"),
        _ => None,
    };
    let faces: &[&str] = match node.property(b"sty") {
        Some("p") => &["upright"],
        Some("b") => &["upright", "bold"],
        Some("bi") => &["bold"],
        _ => &[],
    };
    let faces: Vec<&str> = face.into_iter().chain(faces.iter().copied()).collect();
    if faces.is_empty() {
        write_text(out, text, aligned, false);
        return;
    }
    for face in &faces {
        let _ = write!(out, "#math.{face}(");
    }
    out.push('$');
    write_text(out, text, false, true);
    out.push('$');
    out.push_str(&")".repeat(faces.len()));
}

/// A bracket: what the property says, or `default` without one. Empty means
/// none is drawn.
fn bracket(node: &Node, property: &[u8], default: &str) -> String {
    let mut out = String::new();
    for character in node.property(property).unwrap_or(default).chars() {
        escaped(&mut out, character);
    }
    out
}

fn cells(row: &Node) -> impl Iterator<Item = &Node> {
    row.children.iter().filter(|child| child.name == b"e")
}

/// The fraction without a bar that is all a pair of round brackets holds.
fn binomial(node: &Node) -> Option<&Node> {
    let mut cells = cells(node);
    let cell = cells.next().filter(|_| cells.next().is_none())?;
    let mut parts = cell
        .children
        .iter()
        .filter(|child| !child.name.ends_with(b"Pr"));
    let fraction = parts.next().filter(|_| parts.next().is_none())?;
    let is_round = node.property(b"begChr").unwrap_or("(") == "("
        && node.property(b"endChr").unwrap_or(")") == ")";
    (is_round && fraction.name == b"f" && fraction.property(b"type") == Some("noBar"))
        .then_some(fraction)
}

fn write_node(out: &mut String, node: &Node, scope: Scope) {
    if node.name.ends_with(b"Pr") {
        return;
    }
    if node.name == b"r" {
        write_run(out, node, &run_text(node), scope.aligned);
        return;
    }
    if scope.depth >= MAX_DEPTH {
        let mut pending = vec![node];
        while let Some(node) = pending.pop() {
            if node.name == b"r" {
                write_run(out, node, &run_text(node), false);
            } else {
                pending.extend(node.children.iter().rev());
            }
        }
        return;
    }
    let inner = scope.inside();
    let part = |name: &[u8]| group(node.child(name), inner);
    let small = |name: &[u8]| group(node.child(name), inner.small());
    let script = |name: &[u8]| group(node.child(name), inner.script());
    let is_there = |name: &[u8]| {
        node.child(name)
            .is_some_and(|child| !child.children.is_empty())
    };
    match node.name.as_slice() {
        b"f" => {
            let (numerator, denominator) = (small(b"num"), small(b"den"));
            let _ = match node.property(b"type") {
                Some("lin") => write!(
                    out,
                    "#{numerator}#math.class(\"normal\", $\\u{{2215}}$)#{denominator}"
                ),
                Some("skw") => write!(
                    out,
                    "#math.frac({numerator}, {denominator}, style: \"skewed\")"
                ),
                Some("noBar") => write!(
                    out,
                    "#math.vec({numerator}, {denominator}, delim: none, gap: 0.36em)"
                ),
                // Typst leaves room at both ends of the bar.
                _ => {
                    let size = if scope.full_fractions && !scope.display {
                        "math.display"
                    } else {
                        ""
                    };
                    write!(
                        out,
                        "#math.class(\"normal\", $#h(-0.1em)#{size}(math.frac({numerator}, {denominator}))#h(-0.1em)$)"
                    )
                }
            };
        }
        b"sSup" => {
            let _ = write!(out, "#math.attach({}, tr: {})", part(b"e"), script(b"sup"));
        }
        b"sSub" => {
            let _ = write!(out, "#math.attach({}, br: {})", part(b"e"), script(b"sub"));
        }
        b"sSubSup" => {
            let _ = write!(
                out,
                "#math.attach({}, tr: {}, br: {})",
                part(b"e"),
                script(b"sup"),
                script(b"sub")
            );
        }
        b"sPre" => {
            let _ = write!(
                out,
                "#math.attach({}, tl: {}, bl: {})",
                part(b"e"),
                script(b"sup"),
                script(b"sub")
            );
        }
        b"rad" => {
            let _ = if node.is_on(b"degHide") || !is_there(b"deg") {
                write!(out, "#math.sqrt({})", part(b"e"))
            } else {
                write!(out, "#math.root({}, {})", script(b"deg"), part(b"e"))
            };
        }
        b"d" if binomial(node).is_some() => {
            let fraction = binomial(node);
            let _ = write!(
                out,
                "#math.binom({}, {})",
                group(fraction.and_then(|node| node.child(b"num")), inner.small()),
                group(fraction.and_then(|node| node.child(b"den")), inner.small())
            );
        }
        b"d" => {
            let separator = bracket(node, b"sepChr", "|");
            let mut body = bracket(node, b"begChr", "(");
            for (index, cell) in cells(node).enumerate() {
                if index > 0 && !separator.is_empty() {
                    let _ = write!(
                        body,
                        "#math.class(\"punctuation\", math.mid(${}$))",
                        separator
                    );
                }
                write_children(&mut body, cell, inner);
            }
            body.push_str(&bracket(node, b"endChr", ")"));
            let _ = if node.property(b"grow").is_some() && !node.is_on(b"grow") {
                write!(out, "#{}", format_args!("${}$", body))
            } else {
                write!(out, "#math.lr(${}$)", body)
            };
        }
        b"nary" => {
            let operator = symbol(node.property(b"chr").unwrap_or("\u{222B}"));
            // Integrals carry their limits beside them unless told otherwise.
            let is_integral = node.property(b"chr").is_none_or(|operator| {
                operator.starts_with(|sign| matches!(sign, '\u{222B}'..='\u{2233}'))
            });
            // Within a line of text they always stand beside it.
            let above = scope.display
                && node
                    .property(b"limLoc")
                    .map_or(!is_integral, |place| place == "undOvr");
            let placed = if above { "limits" } else { "scripts" };
            // On a line of its own, an operator with its limits beside it
            // stands right against what follows.
            let tight = scope.display && !above;
            let _ = write!(out, "#math.attach(math.{placed}({operator})");
            let (upper, lower) = if above { ("t", "b") } else { ("tr", "br") };
            if is_there(b"sup") && !node.is_on(b"supHide") {
                let _ = write!(out, ", {upper}: {}", script(b"sup"));
            }
            if is_there(b"sub") && !node.is_on(b"subHide") {
                let _ = write!(out, ", {lower}: {}", script(b"sub"));
            }
            out.push_str(if tight { ")#h(0pt)" } else { ")" });
            if let Some(body) = node.child(b"e") {
                write_children(out, body, inner);
            }
        }
        b"func" => {
            let _ = write!(out, "#math.op({})", part(b"fName"));
            if let Some(body) = node.child(b"e") {
                write_children(out, body, inner);
            }
        }
        b"limLow" | b"limUpp" => {
            let side = if node.name == b"limLow" { "b" } else { "t" };
            let _ = write!(
                out,
                "#math.attach(math.limits({}), {side}: {})",
                part(b"e"),
                script(b"lim")
            );
        }
        b"acc" => {
            let accent = node
                .property(b"chr")
                .and_then(|accent| accent.chars().next())
                .unwrap_or('\u{302}');
            let _ = write!(
                out,
                "#math.accent({}, \"\\u{{{:x}}}\")",
                part(b"e"),
                u32::from(accent)
            );
        }
        b"bar" => {
            let line = if node.property(b"pos") == Some("top") {
                "overline"
            } else {
                "underline"
            };
            let _ = write!(out, "#math.{line}({})", part(b"e"));
        }
        b"groupChr" => {
            let character = node.property(b"chr").unwrap_or("\u{23DF}");
            let is_above = node.property(b"pos") == Some("top");
            let known = match character {
                "\u{23DE}" => Some("overbrace"),
                "\u{23DF}" => Some("underbrace"),
                "\u{23DC}" => Some("overparen"),
                "\u{23DD}" => Some("underparen"),
                "\u{23B4}" => Some("overbracket"),
                "\u{23B5}" => Some("underbracket"),
                _ => None,
            };
            let _ = if let Some(function) = known {
                write!(out, "#math.{function}({})", part(b"e"))
            } else {
                let side = if is_above { "t" } else { "b" };
                write!(
                    out,
                    "#math.attach(math.limits({}), {side}: math.stretch({}))",
                    part(b"e"),
                    symbol(character)
                )
            };
        }
        b"m" => {
            out.push_str("#o2p-math-grid((");
            for row in node.children.iter().filter(|child| child.name == b"mr") {
                out.push('(');
                for cell in cells(row) {
                    out.push_str(&group(Some(cell), inner.small()));
                    out.push(',');
                }
                out.push_str("),");
            }
            out.push_str("))");
        }
        b"eqArr" => {
            out.push_str("#o2p-math-grid(align: left, (");
            let row_scope = Scope {
                aligned: true,
                ..inner.small()
            };
            for cell in cells(node) {
                let mut row = String::new();
                write_children(&mut row, cell, row_scope);
                // What stands between two marks lines up on its left, and what
                // comes before the first on its right.
                out.push('(');
                for column in row.split('&') {
                    let _ = write!(out, "${column}$,");
                }
                out.push_str("),");
            }
            out.push_str("))");
        }
        b"borderBox" => {
            // A frame is a box, which starts at the size of a line of text.
            let _ = if scope.display {
                write!(out, "#o2p-math-frame($#math.display({})$)", part(b"e"))
            } else {
                write!(out, "#o2p-math-frame({})", part(b"e"))
            };
        }
        b"phant" if node.property(b"show").is_some() && !node.is_on(b"show") => {
            let _ = write!(out, "#hide({})", part(b"e"));
        }
        // Whatever only wraps its contents, or is not known.
        _ => {
            let scope = Scope {
                aligned: scope.aligned,
                ..inner
            };
            write_children(out, node, scope);
        }
    }
}

#[cfg(test)]
#[path = "pptx_math_tests.rs"]
mod tests;
