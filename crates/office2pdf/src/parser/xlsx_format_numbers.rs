//! Numbers through a number format's digit placeholders, literals and
//! currency symbols, as Windows Excel for Microsoft 365 prints them.
//!
//! The formatting dependency lifts the digits out of the format and puts
//! back what stands before and after them, so it lost literals between the
//! digits (`0" dollars and ".00" cents"`), currency symbols in brackets
//! (`#,##0.00 [$USD]`) and digits past a space (`#,##0.000" "###`). Here the
//! section is printed piece by piece, digits falling into their placeholders.

/// One piece of a number section.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    /// `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    Literal(String),
}

/// The pieces of a number section, or `None` for a section this does not
/// model: dates, text, fractions, exponents, General, a repeat fill, native
/// numerals written out (`[DBNum1]`) and a condition.
fn pieces(section: &str) -> Option<Vec<Piece>> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut chars = section.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '0' | '#' | '?' => pieces.push(Piece::Digit(ch)),
            '.' if !pieces.contains(&Piece::Point) => pieces.push(Piece::Point),
            ',' => pieces.push(Piece::Comma),
            '%' => pieces.push(Piece::Percent),
            '"' => {
                let mut literal = String::new();
                loop {
                    match chars.next()? {
                        '"' => break,
                        other => literal.push(other),
                    }
                }
                pieces.push(Piece::Literal(literal));
            }
            '\\' => pieces.push(Piece::Literal(chars.next()?.to_string())),
            '_' => {
                chars.next()?;
                pieces.push(Piece::Literal(" ".to_string()));
            }
            '[' => {
                let mut control = String::new();
                loop {
                    match chars.next()? {
                        ']' => break,
                        other => control.push(other),
                    }
                }
                if let Some(currency) = control.strip_prefix('$') {
                    let symbol: &str = currency
                        .rsplit_once('-')
                        .map_or(currency, |(symbol, _)| symbol);
                    pieces.push(Piece::Literal(symbol.to_string()));
                } else if !super::super::xlsx_cells::is_non_rendering_number_format_control(
                    &control,
                ) {
                    return None;
                }
            }
            '*' | '/' | '@' => return None,
            _ if ch.is_ascii_alphabetic() => return None,
            _ => pieces.push(Piece::Literal(ch.to_string())),
        }
    }
    pieces
        .iter()
        .any(|piece| matches!(piece, Piece::Digit(_)))
        .then_some(pieces)
}

/// `value`'s decimal digits to the 15 significant ones Excel keeps, moved
/// `shift` places to the left of the point (a percentage moves two): the
/// integer digits without leading zeros, and the fraction digits.
fn shifted_digits(value: f64, shift: i32) -> Option<(String, String)> {
    if value == 0.0 {
        return Some((String::new(), String::new()));
    }
    let scientific: String = format!("{:.14e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e')?;
    let digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
    // How many digits stand left of the point.
    let point: i32 = exponent.parse::<i32>().ok()? + 1 + shift;
    let (integer, fraction): (String, String) = match usize::try_from(point) {
        Ok(point) if point >= digits.len() => (
            format!("{digits}{}", "0".repeat(point - digits.len())),
            String::new(),
        ),
        Ok(point) => (digits[..point].to_string(), digits[point..].to_string()),
        Err(_) => (
            String::new(),
            format!("{}{digits}", "0".repeat(point.unsigned_abs() as usize)),
        ),
    };
    Some((integer, fraction))
}

/// Round `integer.fraction` half up to `places` decimals. The integer part
/// comes back without leading zeros, the fraction with `places` digits.
fn round_digits(integer: &str, fraction: &str, places: usize) -> (String, String) {
    let mut digits: Vec<u8> = integer
        .bytes()
        .chain(fraction.bytes().chain(std::iter::repeat(b'0')).take(places))
        .collect();
    let rounds_up: bool = fraction
        .as_bytes()
        .get(places)
        .is_some_and(|next| *next >= b'5');
    if rounds_up {
        match digits.iter().rposition(|digit| *digit != b'9') {
            Some(position) => {
                digits[position] += 1;
                digits[position + 1..].fill(b'0');
            }
            None => {
                digits.fill(b'0');
                digits.insert(0, b'1');
            }
        }
    }
    let split: usize = digits.len() - places;
    let text = |part: &[u8]| {
        part.iter()
            .map(|digit| char::from(*digit))
            .collect::<String>()
    };
    (
        text(&digits[..split]).trim_start_matches('0').to_string(),
        text(&digits[split..]),
    )
}

/// What a placeholder with no digit to show prints.
fn blank_digit(placeholder: char) -> &'static str {
    match placeholder {
        '0' => "0",
        '?' => " ",
        _ => "",
    }
}

/// `value`'s magnitude printed with one number section, and whether any of
/// the printed digits is not zero. `None` for a section not modelled.
pub(super) fn section_text(value: f64, section: &str) -> Option<(String, bool)> {
    if !value.is_finite() {
        return None;
    }
    let pieces: Vec<Piece> = pieces(section)?;
    let is_digit = |piece: &Piece| matches!(piece, Piece::Digit(_));
    let point: usize = pieces
        .iter()
        .position(|piece| *piece == Piece::Point)
        .unwrap_or(pieces.len());
    let integer_places: usize = pieces[..point].iter().filter(|p| is_digit(p)).count();
    let decimal_places: usize = pieces[point..].iter().filter(|p| is_digit(p)).count();

    // A comma between two integer placeholders groups the thousands; each
    // comma right after the last placeholder, or before the point, divides
    // the number by a thousand.
    let first_digit: usize = pieces.iter().position(is_digit)?;
    let last_integer: Option<usize> = pieces[..point].iter().rposition(is_digit);
    let last_digit: usize = pieces.iter().rposition(is_digit)?;
    let scales = |index: usize| {
        let run_start: usize = pieces[..index]
            .iter()
            .rposition(|piece| *piece != Piece::Comma)
            .unwrap_or(0);
        Some(run_start) == last_integer || run_start == last_digit
    };
    let mut groups: bool = false;
    let mut shift: i32 = 0;
    for (index, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Percent => shift += 2,
            Piece::Comma if index < first_digit => return None,
            Piece::Comma if scales(index) => shift -= 3,
            Piece::Comma if index < point => groups = true,
            _ => {}
        }
    }

    let (integer, fraction) = shifted_digits(value, shift)?;
    let (integer, fraction) = round_digits(&integer, &fraction, decimal_places);
    let significant: usize = fraction.trim_end_matches('0').len();
    let mut text = String::new();
    let mut integer_index: usize = 0;
    let mut decimal_index: usize = 0;
    // The digit `place` places left of the units digit.
    let digit_at = |place: usize| {
        integer
            .len()
            .checked_sub(place + 1)
            .map(|index| &integer[index..=index])
    };
    let put_digit = |text: &mut String, place: usize, digit: &str| {
        text.push_str(digit);
        if groups && place > 0 && place.is_multiple_of(3) && !digit.trim().is_empty() {
            text.push(',');
        }
    };
    for (index, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Digit(placeholder) if index < point => {
                let place: usize = integer_places - 1 - integer_index;
                if integer_index == 0 {
                    // The digits past the placeholders stand at the first.
                    for extra in (place + 1..integer.len()).rev() {
                        put_digit(&mut text, extra, digit_at(extra).unwrap_or_default());
                    }
                }
                let digit: &str = digit_at(place).unwrap_or(blank_digit(*placeholder));
                put_digit(&mut text, place, digit);
                integer_index += 1;
            }
            Piece::Digit(placeholder) => {
                text.push_str(if decimal_index < significant {
                    &fraction[decimal_index..=decimal_index]
                } else {
                    blank_digit(*placeholder)
                });
                decimal_index += 1;
            }
            Piece::Point => {
                // `.00` has no place for the integer digits: they print
                // before the point all the same.
                if integer_places == 0 {
                    text.push_str(&integer);
                }
                text.push('.');
            }
            Piece::Comma => {}
            Piece::Percent => text.push('%'),
            Piece::Literal(literal) => text.push_str(literal),
        }
    }
    let shows_digit: bool = !integer.is_empty() || significant > 0;
    Some((text, shows_digit))
}
