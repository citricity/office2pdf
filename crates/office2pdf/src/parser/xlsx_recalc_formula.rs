//! Formula text to syntax tree, for the workbook recalculation (issue #2623).
//!
//! The grammar is Excel's A1 formula language as stored in the package:
//! numbers, strings, booleans, error literals, cell and range references
//! (optionally sheet-qualified, whole rows and columns included), defined
//! names, function calls, and the arithmetic, text and comparison operators.
//! References into an external workbook (`[1]Sheet1!A1`,
//! `'[book.xlsx]Sheet1'!A1`) keep the bracketed book in their sheet name.
//! Anything else (structured table references, array constants, the space
//! intersection operator, R1C1) answers `None`, so the caller keeps the
//! cell's cached value.

/// One of Excel's error values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum XlError {
    Div0,
    Na,
    Name,
    Null,
    Num,
    Ref,
    Value,
}

impl XlError {
    pub(in super::super) fn text(self) -> &'static str {
        match self {
            Self::Div0 => "#DIV/0!",
            Self::Na => "#N/A",
            Self::Name => "#NAME?",
            Self::Null => "#NULL!",
            Self::Num => "#NUM!",
            Self::Ref => "#REF!",
            Self::Value => "#VALUE!",
        }
    }

    pub(in super::super) fn parse(text: &str) -> Option<Self> {
        Some(match text.to_ascii_uppercase().as_str() {
            "#DIV/0!" => Self::Div0,
            "#N/A" => Self::Na,
            "#NAME?" => Self::Name,
            "#NULL!" => Self::Null,
            "#NUM!" => Self::Num,
            "#REF!" => Self::Ref,
            "#VALUE!" => Self::Value,
            _ => return None,
        })
    }
}

/// One end of a reference. `None` on an axis means the whole axis
/// (`A:A` has no row, `3:3` no column).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) struct RefEnd {
    pub(in super::super) column: Option<u32>,
    pub(in super::super) row: Option<u32>,
    pub(in super::super) column_absolute: bool,
    pub(in super::super) row_absolute: bool,
}

/// A cell (`to` is `None`) or a rectangular range, on an optional sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in super::super) struct Reference {
    pub(in super::super) sheet: Option<String>,
    pub(in super::super) from: RefEnd,
    pub(in super::super) to: Option<RefEnd>,
}

#[derive(Debug, Clone, PartialEq)]
pub(in super::super) enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(XlError),
    Reference(Reference),
    /// A defined name, with the sheet a sheet-qualified one is scoped to.
    Name(Option<String>, String),
    /// A call with its upper-case name, `_xlfn.`/`_xlws.` prefixes removed.
    Call(String, Vec<Expr>),
    /// An argument left empty, as in `IF(A1,,2)`.
    Missing,
    Negate(Box<Expr>),
    Percent(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Concat,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Error(XlError),
    /// A reference, name, function name or boolean, sheet prefix included.
    Word(String),
    Operator(&'static str),
    Comma,
    Open,
    Close,
}

/// Parse a stored formula (with or without its leading `=`).
pub(in super::super) fn parse(formula: &str) -> Option<Expr> {
    let text: &str = formula.trim();
    let text: &str = text.strip_prefix('=').unwrap_or(text);
    let tokens: Vec<Token> = tokenize(text)?;
    let mut parser = Parser {
        tokens: &tokens,
        position: 0,
        depth: 0,
        operators: 0,
    };
    let expr: Expr = parser.comparison()?;
    (parser.position == tokens.len()).then_some(expr)
}

/// `expr` as written in a cell `columns` and `rows` away: relative
/// references move with it, absolute ones stay. A reference pushed off the
/// sheet becomes `#REF!`.
pub(in super::super) fn shifted(expr: Expr, columns: i64, rows: i64) -> Expr {
    if columns == 0 && rows == 0 {
        return expr;
    }
    let shift_end = |end: RefEnd| -> Option<RefEnd> {
        let move_by =
            |value: Option<u32>, absolute: bool, by: i64, max: u32| -> Option<Option<u32>> {
                match value {
                    Some(value) if !absolute => {
                        let moved: i64 = i64::from(value) + by;
                        (1..=i64::from(max))
                            .contains(&moved)
                            .then_some(Some(moved as u32))
                    }
                    other => Some(other),
                }
            };
        Some(RefEnd {
            column: move_by(end.column, end.column_absolute, columns, super::MAX_COLUMN)?,
            row: move_by(end.row, end.row_absolute, rows, super::MAX_ROW)?,
            ..end
        })
    };
    let again = |inner: Box<Expr>| Box::new(shifted(*inner, columns, rows));
    match expr {
        Expr::Reference(reference) => {
            let from: Option<RefEnd> = shift_end(reference.from);
            let to: Option<Option<RefEnd>> = match reference.to {
                Some(to) => shift_end(to).map(Some),
                None => Some(None),
            };
            match (from, to) {
                (Some(from), Some(to)) => Expr::Reference(Reference {
                    sheet: reference.sheet,
                    from,
                    to,
                }),
                _ => Expr::Error(XlError::Ref),
            }
        }
        Expr::Call(name, arguments) => Expr::Call(
            name,
            arguments
                .into_iter()
                .map(|argument| shifted(argument, columns, rows))
                .collect(),
        ),
        Expr::Negate(inner) => Expr::Negate(again(inner)),
        Expr::Percent(inner) => Expr::Percent(again(inner)),
        Expr::Binary(op, left, right) => Expr::Binary(op, again(left), again(right)),
        other => other,
    }
}

fn tokenize(text: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens: Vec<Token> = Vec::new();
    let mut index: usize = 0;
    while index < chars.len() {
        let ch: char = chars[index];
        match ch {
            ' ' | '\t' | '\n' | '\r' | '\u{a0}' => index += 1,
            '(' => {
                tokens.push(Token::Open);
                index += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                index += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                index += 1;
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '%' => {
                tokens.push(Token::Operator(match ch {
                    '+' => "+",
                    '-' => "-",
                    '*' => "*",
                    '/' => "/",
                    '^' => "^",
                    '&' => "&",
                    '=' => "=",
                    _ => "%",
                }));
                index += 1;
            }
            '<' | '>' => {
                let next: Option<char> = chars.get(index + 1).copied();
                let (operator, width): (&'static str, usize) = match (ch, next) {
                    ('<', Some('=')) => ("<=", 2),
                    ('<', Some('>')) => ("<>", 2),
                    ('>', Some('=')) => (">=", 2),
                    ('<', _) => ("<", 1),
                    _ => (">", 1),
                };
                tokens.push(Token::Operator(operator));
                index += width;
            }
            '"' => {
                let mut value = String::new();
                index += 1;
                loop {
                    match chars.get(index) {
                        None => return None,
                        Some('"') if chars.get(index + 1) == Some(&'"') => {
                            value.push('"');
                            index += 2;
                        }
                        Some('"') => {
                            index += 1;
                            break;
                        }
                        Some(other) => {
                            value.push(*other);
                            index += 1;
                        }
                    }
                }
                tokens.push(Token::Text(value));
            }
            '#' => {
                let rest: String = chars[index..].iter().take(8).collect();
                let error: XlError = [
                    "#DIV/0!", "#N/A", "#NAME?", "#NULL!", "#NUM!", "#REF!", "#VALUE!",
                ]
                .iter()
                .find(|literal| rest.to_ascii_uppercase().starts_with(*literal))
                .and_then(|literal| {
                    index += literal.chars().count();
                    XlError::parse(literal)
                })?;
                tokens.push(Token::Error(error));
            }
            '0'..='9' | '.' if !starts_row_range(&chars, index) => {
                let start: usize = index;
                while chars
                    .get(index)
                    .is_some_and(|c| c.is_ascii_digit() || *c == '.')
                {
                    index += 1;
                }
                if matches!(chars.get(index), Some('e' | 'E'))
                    && chars
                        .get(index + 1)
                        .is_some_and(|c| c.is_ascii_digit() || *c == '+' || *c == '-')
                {
                    index += 2;
                    while chars.get(index).is_some_and(char::is_ascii_digit) {
                        index += 1;
                    }
                }
                let number: f64 = chars[start..index]
                    .iter()
                    .collect::<String>()
                    .parse()
                    .ok()?;
                tokens.push(Token::Number(number));
            }
            '\'' => {
                // A quoted sheet name; `''` escapes one quote. It must be
                // followed by `!` and a reference.
                let mut word = String::from("'");
                index += 1;
                loop {
                    match chars.get(index) {
                        None => return None,
                        Some('\'') if chars.get(index + 1) == Some(&'\'') => {
                            word.push_str("''");
                            index += 2;
                        }
                        Some('\'') => {
                            word.push('\'');
                            index += 1;
                            break;
                        }
                        Some(other) => {
                            word.push(*other);
                            index += 1;
                        }
                    }
                }
                if chars.get(index) != Some(&'!') {
                    return None;
                }
                word.push('!');
                index += 1;
                let (rest, next) = read_word(&chars, index);
                if rest.is_empty() {
                    return None;
                }
                word.push_str(&rest);
                index = next;
                tokens.push(Token::Word(word));
            }
            _ if is_word_char(ch) || ch == '$' => {
                let (word, next) = read_word(&chars, index);
                index = next;
                tokens.push(Token::Word(word));
            }
            // An external book's index, `[1]Sheet1!A1`; the name form is
            // quoted (`'[book.xlsx]Sheet1'!A1`) and read above.
            '[' => {
                let close: usize = index + chars[index..].iter().position(|c| *c == ']')?;
                let inner: &[char] = &chars[index + 1..close];
                if inner.is_empty() || !inner.iter().all(char::is_ascii_digit) {
                    // Structured references: not modelled.
                    return None;
                }
                let (rest, next) = read_word(&chars, close + 1);
                if !rest.contains('!') {
                    return None;
                }
                let mut word: String = chars[index..=close].iter().collect();
                word.push_str(&rest);
                index = next;
                tokens.push(Token::Word(word));
            }
            // `{` (array constants), `;` and anything else: not modelled.
            _ => return None,
        }
    }
    Some(tokens)
}

/// A digit that begins a whole-row range such as `3:5` or `$3:$5`.
fn starts_row_range(chars: &[char], index: usize) -> bool {
    let mut cursor: usize = index;
    while chars.get(cursor).is_some_and(char::is_ascii_digit) {
        cursor += 1;
    }
    cursor > index && chars.get(cursor) == Some(&':')
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '.' || ch == '\\'
}

/// A word: letters, digits, `_`, `.`, `$`, one `!`, and a `:` that joins two
/// reference ends.
fn read_word(chars: &[char], start: usize) -> (String, usize) {
    let mut index: usize = start;
    while chars
        .get(index)
        .is_some_and(|c| is_word_char(*c) || *c == '$' || *c == '!' || *c == ':')
    {
        index += 1;
    }
    (chars[start..index].iter().collect(), index)
}

struct Parser<'a> {
    tokens: &'a [Token],
    position: usize,
    depth: usize,
    /// Binary operators on the path to the expression being parsed: a chain
    /// `A1+A2+...` nests one level per operator.
    operators: usize,
}

/// Nesting beyond this is not modelled (and would only risk the stack).
const MAX_NESTING: usize = 64;

/// Chained binary operators beyond this are not modelled: `=A1+...+A4000`
/// would nest 4,000 deep and risk the stack. The cell keeps its cached
/// value.
const MAX_OPERATOR_DEPTH: usize = 256;

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }

    fn operator(&mut self, wanted: &[&str]) -> Option<&'static str> {
        match self.peek() {
            Some(Token::Operator(operator)) if wanted.contains(operator) => {
                let operator: &'static str = operator;
                self.position += 1;
                Some(operator)
            }
            _ => None,
        }
    }

    /// Count one more operator of a chain; `None` past the limit.
    fn chained(&mut self, chain: &mut usize) -> Option<()> {
        *chain += 1;
        self.operators += 1;
        (self.operators <= MAX_OPERATOR_DEPTH).then_some(())
    }

    fn comparison(&mut self) -> Option<Expr> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return None;
        }
        let mut left: Expr = self.concat()?;
        let mut chain: usize = 0;
        while let Some(operator) = self.operator(&["=", "<>", "<", "<=", ">", ">="]) {
            self.chained(&mut chain)?;
            let right: Expr = self.concat()?;
            let op: BinaryOp = match operator {
                "=" => BinaryOp::Equal,
                "<>" => BinaryOp::NotEqual,
                "<" => BinaryOp::Less,
                "<=" => BinaryOp::LessEqual,
                ">" => BinaryOp::Greater,
                _ => BinaryOp::GreaterEqual,
            };
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        self.operators -= chain;
        self.depth -= 1;
        Some(left)
    }

    fn concat(&mut self) -> Option<Expr> {
        let mut left: Expr = self.sum()?;
        let mut chain: usize = 0;
        while self.operator(&["&"]).is_some() {
            self.chained(&mut chain)?;
            let right: Expr = self.sum()?;
            left = Expr::Binary(BinaryOp::Concat, Box::new(left), Box::new(right));
        }
        self.operators -= chain;
        Some(left)
    }

    fn sum(&mut self) -> Option<Expr> {
        let mut left: Expr = self.product()?;
        let mut chain: usize = 0;
        while let Some(operator) = self.operator(&["+", "-"]) {
            self.chained(&mut chain)?;
            let right: Expr = self.product()?;
            let op: BinaryOp = if operator == "+" {
                BinaryOp::Add
            } else {
                BinaryOp::Subtract
            };
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        self.operators -= chain;
        Some(left)
    }

    fn product(&mut self) -> Option<Expr> {
        let mut left: Expr = self.power()?;
        let mut chain: usize = 0;
        while let Some(operator) = self.operator(&["*", "/"]) {
            self.chained(&mut chain)?;
            let right: Expr = self.power()?;
            let op: BinaryOp = if operator == "*" {
                BinaryOp::Multiply
            } else {
                BinaryOp::Divide
            };
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        self.operators -= chain;
        Some(left)
    }

    fn power(&mut self) -> Option<Expr> {
        let mut left: Expr = self.unary()?;
        let mut chain: usize = 0;
        while self.operator(&["^"]).is_some() {
            self.chained(&mut chain)?;
            let right: Expr = self.unary()?;
            left = Expr::Binary(BinaryOp::Power, Box::new(left), Box::new(right));
        }
        self.operators -= chain;
        Some(left)
    }

    /// Excel binds unary minus tighter than `^`: `-2^2` is 4.
    fn unary(&mut self) -> Option<Expr> {
        if let Some(operator) = self.operator(&["-", "+"]) {
            self.depth += 1;
            if self.depth > MAX_NESTING {
                return None;
            }
            let operand: Expr = self.unary()?;
            self.depth -= 1;
            return Some(if operator == "-" {
                Expr::Negate(Box::new(operand))
            } else {
                operand
            });
        }
        let mut atom: Expr = self.atom()?;
        while self.operator(&["%"]).is_some() {
            atom = Expr::Percent(Box::new(atom));
        }
        Some(atom)
    }

    fn atom(&mut self) -> Option<Expr> {
        let token: Token = self.peek()?.clone();
        self.position += 1;
        match token {
            Token::Number(number) => Some(Expr::Number(number)),
            Token::Text(text) => Some(Expr::Text(text)),
            Token::Error(error) => Some(Expr::Error(error)),
            Token::Open => {
                let inner: Expr = self.comparison()?;
                matches!(self.peek(), Some(Token::Close)).then(|| self.position += 1)?;
                Some(inner)
            }
            Token::Word(word) => {
                if matches!(self.peek(), Some(Token::Open)) {
                    self.position += 1;
                    let arguments: Vec<Expr> = self.arguments()?;
                    return Some(Expr::Call(function_name(&word)?, arguments));
                }
                word_expr(&word)
            }
            _ => None,
        }
    }

    fn arguments(&mut self) -> Option<Vec<Expr>> {
        let mut arguments: Vec<Expr> = Vec::new();
        if matches!(self.peek(), Some(Token::Close)) {
            self.position += 1;
            return Some(arguments);
        }
        loop {
            if matches!(self.peek(), Some(Token::Comma | Token::Close)) {
                arguments.push(Expr::Missing);
            } else {
                arguments.push(self.comparison()?);
            }
            match self.peek() {
                Some(Token::Comma) => self.position += 1,
                Some(Token::Close) => {
                    self.position += 1;
                    return Some(arguments);
                }
                _ => return None,
            }
        }
    }
}

fn function_name(word: &str) -> Option<String> {
    // A function of an external book, an add-in as a rule: `[1]!Quote`.
    if word.starts_with('[')
        && let Some((book, name)) = word.split_once("]!")
        && !name.is_empty()
    {
        return Some(format!("{book}]!{}", name.to_ascii_uppercase()));
    }
    if word.contains('!') || word.contains(':') {
        return None;
    }
    let upper: String = word.to_ascii_uppercase();
    let bare: &str = upper
        .strip_prefix("_XLFN._XLWS.")
        .or_else(|| upper.strip_prefix("_XLFN."))
        .or_else(|| upper.strip_prefix("_XLWS."))
        .unwrap_or(&upper);
    Some(bare.to_string())
}

/// A bare word: boolean, reference, or defined name.
fn word_expr(word: &str) -> Option<Expr> {
    if word.eq_ignore_ascii_case("TRUE") {
        return Some(Expr::Bool(true));
    }
    if word.eq_ignore_ascii_case("FALSE") {
        return Some(Expr::Bool(false));
    }
    let (sheet, local): (Option<String>, &str) = match word.rfind('!') {
        Some(bang) => (Some(sheet_name(&word[..bang])?), &word[bang + 1..]),
        None => (None, word),
    };
    if let Some(reference) = parse_reference(local) {
        return Some(Expr::Reference(Reference { sheet, ..reference }));
    }
    // A sheet-qualified name (`Sheet1!Rate`) is scoped to that sheet.
    if local.is_empty() || local.contains(':') || local.contains('$') {
        return None;
    }
    let first: char = local.chars().next()?;
    if !(first.is_alphabetic() || first == '_' || first == '\\') {
        return None;
    }
    Some(Expr::Name(sheet, local.to_string()))
}

fn sheet_name(prefix: &str) -> Option<String> {
    if let Some(quoted) = prefix.strip_prefix('\'') {
        let inner: &str = quoted.strip_suffix('\'')?;
        return Some(inner.replace("''", "'"));
    }
    // `Sheet1:Sheet3!A1` (3-D references) is not modelled.
    (!prefix.is_empty() && !prefix.contains(':')).then(|| prefix.to_string())
}

fn parse_reference(text: &str) -> Option<Reference> {
    let (first, second) = match text.split_once(':') {
        Some((first, second)) => (first, Some(second)),
        None => (text, None),
    };
    let from: RefEnd = parse_ref_end(first)?;
    let to: Option<RefEnd> = match second {
        Some(second) => Some(parse_ref_end(second)?),
        None => None,
    };
    match to {
        // A lone end must be a cell.
        None if from.column.is_none() || from.row.is_none() => None,
        // Both ends name the same kind of thing: cells, columns or rows.
        Some(to)
            if from.column.is_some() != to.column.is_some()
                || from.row.is_some() != to.row.is_some() =>
        {
            None
        }
        _ => Some(Reference {
            sheet: None,
            from,
            to,
        }),
    }
}

/// A cell name such as `B7`, as `(column, row)`.
pub(in super::super) fn parse_cell_name(text: &str) -> Option<(u32, u32)> {
    let end: RefEnd = parse_ref_end(text)?;
    Some((end.column?, end.row?))
}

/// A cell's name, `B7` for `(2, 7)`.
pub(in super::super) fn cell_name(column: u32, row: u32) -> String {
    let mut letters: Vec<char> = Vec::new();
    let mut rest: u32 = column;
    while rest > 0 {
        let digit: u32 = (rest - 1) % 26;
        letters.push(char::from(b'A' + digit as u8));
        rest = (rest - 1) / 26;
    }
    letters.iter().rev().collect::<String>() + &row.to_string()
}

/// `A1`, `$A$1`, `A`, `$A`, `1`, `$1`.
fn parse_ref_end(text: &str) -> Option<RefEnd> {
    let bytes: &[u8] = text.as_bytes();
    let mut index: usize = 0;
    let column_absolute: bool = bytes.first() == Some(&b'$');
    if column_absolute {
        index += 1;
    }
    let letters_start: usize = index;
    while bytes.get(index).is_some_and(u8::is_ascii_alphabetic) {
        index += 1;
    }
    let letters: &[u8] = &bytes[letters_start..index];
    if letters.len() > 3 {
        return None;
    }
    let row_absolute: bool = bytes.get(index) == Some(&b'$');
    if row_absolute {
        if letters.is_empty() {
            // `$$1` is not a reference.
            return None;
        }
        index += 1;
    }
    let digits_start: usize = index;
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        index += 1;
    }
    if index != bytes.len() {
        return None;
    }
    let digits: &str = &text[digits_start..];
    let column: Option<u32> = if letters.is_empty() {
        None
    } else {
        let mut number: u32 = 0;
        for letter in letters {
            number = number * 26 + u32::from(letter.to_ascii_uppercase() - b'A') + 1;
        }
        (number <= super::MAX_COLUMN).then_some(number)?.into()
    };
    let row: Option<u32> = if digits.is_empty() {
        None
    } else {
        let number: u32 = digits.parse().ok()?;
        (1..=super::MAX_ROW)
            .contains(&number)
            .then_some(number)?
            .into()
    };
    if column.is_none() && row.is_none() {
        return None;
    }
    // A row-only end carries its `$` before the digits: `$3`.
    let (column_absolute, row_absolute) = if letters.is_empty() {
        (false, column_absolute)
    } else {
        (column_absolute, row_absolute)
    };
    Some(RefEnd {
        column,
        row,
        column_absolute,
        row_absolute,
    })
}
