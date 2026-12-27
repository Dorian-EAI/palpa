//! Tiny condition language for schema `if` guards and lengths.
//!
//! Grammar:
//! ```text
//! expr    := or
//! or      := and ( ("||" | "or") and )*
//! and     := not ( ("&&" | "and") not )*
//! not     := ("!" | "not") not | compare
//! compare := bitor ( ("==" | "!=" | "<" | "<=" | ">" | ">=") bitor )?
//! bitor   := bitand ( "|" bitand )*
//! bitand  := unary ( "&" unary )*
//! unary   := ("!" | "not") unary | primary
//! primary := "(" expr ")" | literal | ident
//! literal := true | false | integer | float | 'string' | "string"
//! ```
//! `&` / `|` are integer bitwise operators (used for flag words, e.g.
//! `flags180 & 16 != 0`).

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Lit {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl Lit {
    pub fn truthy(&self) -> bool {
        match self {
            Lit::Bool(b) => *b,
            Lit::Int(i) => *i != 0,
            Lit::Float(f) => *f != 0.0,
            Lit::Str(s) => !s.is_empty(),
        }
    }
}

impl fmt::Display for Lit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Lit::Bool(b) => write!(f, "{b}"),
            Lit::Int(i) => write!(f, "{i}"),
            Lit::Float(v) => write!(f, "{v}"),
            Lit::Str(s) => write!(f, "{s:?}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Ident,
    Int,
    Float,
    Str,
    LParen,
    RParen,
    Not,
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    BitAnd,
    BitOr,
}

#[derive(Debug, Clone)]
enum Node {
    Lit(Lit),
    Ident(String),
    Not(Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    BitAnd(Box<Node>, Box<Node>),
    BitOr(Box<Node>, Box<Node>),
    Cmp(Tok, Box<Node>, Box<Node>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum CondError {
    UnexpectedEnd,
    UnexpectedChar(char),
    Expected(String, String),
    UnknownIdent(String),
    NotNumeric(Lit),
}

impl fmt::Display for CondError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CondError::UnexpectedEnd => write!(f, "unexpected end of expression"),
            CondError::UnexpectedChar(c) => write!(f, "unexpected character {c:?}"),
            CondError::Expected(what, found) => write!(f, "expected {what}, found {found}"),
            CondError::UnknownIdent(name) => write!(f, "unknown identifier `{name}`"),
            CondError::NotNumeric(lit) => write!(f, "value {lit} is not numeric"),
        }
    }
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn next(&mut self) -> Result<Option<(Tok, String)>, CondError> {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
        if self.pos >= self.src.len() {
            return Ok(None);
        }
        let c = self.src[self.pos] as char;
        let peek = |i: usize| self.src.get(self.pos + i).map(|&b| b as char);
        match c {
            '(' => {
                self.pos += 1;
                Ok(Some((Tok::LParen, "(".into())))
            }
            ')' => {
                self.pos += 1;
                Ok(Some((Tok::RParen, ")".into())))
            }
            '!' => {
                if peek(1) == Some('=') {
                    self.pos += 2;
                    Ok(Some((Tok::Ne, "!=".into())))
                } else {
                    self.pos += 1;
                    Ok(Some((Tok::Not, "!".into())))
                }
            }
            '=' => {
                if peek(1) == Some('=') {
                    self.pos += 2;
                    Ok(Some((Tok::Eq, "==".into())))
                } else {
                    Err(CondError::UnexpectedChar(c))
                }
            }
            '<' => {
                if peek(1) == Some('=') {
                    self.pos += 2;
                    Ok(Some((Tok::Le, "<=".into())))
                } else {
                    self.pos += 1;
                    Ok(Some((Tok::Lt, "<".into())))
                }
            }
            '>' => {
                if peek(1) == Some('=') {
                    self.pos += 2;
                    Ok(Some((Tok::Ge, ">=".into())))
                } else {
                    self.pos += 1;
                    Ok(Some((Tok::Gt, ">".into())))
                }
            }
            '&' if peek(1) == Some('&') => {
                self.pos += 2;
                Ok(Some((Tok::And, "&&".into())))
            }
            '|' if peek(1) == Some('|') => {
                self.pos += 2;
                Ok(Some((Tok::Or, "||".into())))
            }
            '&' => {
                self.pos += 1;
                Ok(Some((Tok::BitAnd, "&".into())))
            }
            '|' => {
                self.pos += 1;
                Ok(Some((Tok::BitOr, "|".into())))
            }
            '\'' | '"' => {
                let quote = c;
                self.pos += 1;
                let start = self.pos;
                while self.pos < self.src.len() && self.src[self.pos] as char != quote {
                    self.pos += 1;
                }
                if self.pos >= self.src.len() {
                    return Err(CondError::UnexpectedEnd);
                }
                let s = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                self.pos += 1;
                Ok(Some((Tok::Str, s)))
            }
            _ if c.is_ascii_digit() => {
                let start = self.pos;
                while self.pos < self.src.len()
                    && self.src[self.pos].is_ascii_digit()
                {
                    self.pos += 1;
                }
                let mut is_float = false;
                if self.pos < self.src.len() && self.src[self.pos] == b'.' {
                    is_float = true;
                    self.pos += 1;
                    while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                }
                let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                Ok(Some((if is_float { Tok::Float } else { Tok::Int }, text)))
            }
            _ if c.is_ascii_alphabetic() || c == '_' => {
                let start = self.pos;
                while self.pos < self.src.len() {
                    let ch = self.src[self.pos] as char;
                    if ch.is_ascii_alphanumeric() || ch == '_' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                let tok = match text.as_str() {
                    "and" => Tok::And,
                    "or" => Tok::Or,
                    "not" => Tok::Not,
                    "true" | "false" => Tok::Ident,
                    _ => Tok::Ident,
                };
                Ok(Some((tok, text)))
            }
            other => Err(CondError::UnexpectedChar(other)),
        }
    }
}

struct Parser {
    toks: Vec<(Tok, String)>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&(Tok, String)> {
        self.toks.get(self.pos)
    }

    fn bump(&mut self) -> Result<(Tok, String), CondError> {
        let t = self.toks.get(self.pos).cloned().ok_or(CondError::UnexpectedEnd)?;
        self.pos += 1;
        Ok(t)
    }

    fn parse_or(&mut self) -> Result<Node, CondError> {
        let mut left = self.parse_and()?;
        while matches!(self.peek(), Some((Tok::Or, _))) {
            self.pos += 1;
            let right = self.parse_and()?;
            left = Node::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Node, CondError> {
        let mut left = self.parse_not()?;
        while matches!(self.peek(), Some((Tok::And, _))) {
            self.pos += 1;
            let right = self.parse_not()?;
            left = Node::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<Node, CondError> {
        if matches!(self.peek(), Some((Tok::Not, _))) {
            self.pos += 1;
            let inner = self.parse_not()?;
            return Ok(Node::Not(Box::new(inner)));
        }
        self.parse_compare()
    }

    fn parse_compare(&mut self) -> Result<Node, CondError> {
        let left = self.parse_bitor()?;
        let op = match self.peek() {
            Some((Tok::Eq, _)) => Some(Tok::Eq),
            Some((Tok::Ne, _)) => Some(Tok::Ne),
            Some((Tok::Lt, _)) => Some(Tok::Lt),
            Some((Tok::Le, _)) => Some(Tok::Le),
            Some((Tok::Gt, _)) => Some(Tok::Gt),
            Some((Tok::Ge, _)) => Some(Tok::Ge),
            _ => None,
        };
        if let Some(op) = op {
            self.pos += 1;
            let right = self.parse_bitor()?;
            Ok(Node::Cmp(op, Box::new(left), Box::new(right)))
        } else {
            Ok(left)
        }
    }

    fn parse_bitor(&mut self) -> Result<Node, CondError> {
        let mut left = self.parse_bitand()?;
        while matches!(self.peek(), Some((Tok::BitOr, _))) {
            self.pos += 1;
            let right = self.parse_bitand()?;
            left = Node::BitOr(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_bitand(&mut self) -> Result<Node, CondError> {
        let mut left = self.parse_unary()?;
        while matches!(self.peek(), Some((Tok::BitAnd, _))) {
            self.pos += 1;
            let right = self.parse_unary()?;
            left = Node::BitAnd(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Node, CondError> {
        if matches!(self.peek(), Some((Tok::Not, _))) {
            self.pos += 1;
            let inner = self.parse_unary()?;
            return Ok(Node::Not(Box::new(inner)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Node, CondError> {
        let (tok, text) = self.bump()?;
        match tok {
            Tok::LParen => {
                let inner = self.parse_or()?;
                match self.bump()? {
                    (Tok::RParen, _) => Ok(inner),
                    (_, found) => Err(CondError::Expected("`)`".into(), found)),
                }
            }
            Tok::Int => text
                .parse::<i64>()
                .map(|v| Node::Lit(Lit::Int(v)))
                .map_err(|_| CondError::UnexpectedChar('0')),
            Tok::Float => text
                .parse::<f64>()
                .map(|v| Node::Lit(Lit::Float(v)))
                .map_err(|_| CondError::UnexpectedChar('0')),
            Tok::Str => Ok(Node::Lit(Lit::Str(text))),
            Tok::Ident => match text.as_str() {
                "true" => Ok(Node::Lit(Lit::Bool(true))),
                "false" => Ok(Node::Lit(Lit::Bool(false))),
                _ => Ok(Node::Ident(text)),
            },
            _ => Err(CondError::Expected("value".into(), text)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Expr(Node);

pub fn parse(src: &str) -> Result<Expr, CondError> {
    let mut lx = Lexer {
        src: src.as_bytes(),
        pos: 0,
    };
    let mut toks = Vec::new();
    while let Some(t) = lx.next()? {
        toks.push(t);
    }
    if toks.is_empty() {
        return Err(CondError::UnexpectedEnd);
    }
    let mut p = Parser { toks, pos: 0 };
    let node = p.parse_or()?;
    if p.pos != p.toks.len() {
        return Err(CondError::Expected(
            "end of expression".into(),
            p.toks[p.pos].1.clone(),
        ));
    }
    Ok(Expr(node))
}

pub fn eval(src: &str, lookup: &dyn Fn(&str) -> Option<Lit>) -> Result<bool, CondError> {
    let expr = parse(src)?;
    Ok(eval_node(&expr.0, lookup)?.truthy())
}

fn eval_node(node: &Node, lookup: &dyn Fn(&str) -> Option<Lit>) -> Result<Lit, CondError> {
    match node {
        Node::Lit(l) => Ok(l.clone()),
        Node::Ident(name) => lookup(name).ok_or_else(|| CondError::UnknownIdent(name.clone())),
        Node::Not(inner) => Ok(Lit::Bool(!eval_node(inner, lookup)?.truthy())),
        Node::And(a, b) => Ok(Lit::Bool(
            eval_node(a, lookup)?.truthy() && eval_node(b, lookup)?.truthy(),
        )),
        Node::Or(a, b) => Ok(Lit::Bool(
            eval_node(a, lookup)?.truthy() || eval_node(b, lookup)?.truthy(),
        )),
        Node::Cmp(op, a, b) => {
            let a = eval_node(a, lookup)?;
            let b = eval_node(b, lookup)?;
            Ok(Lit::Bool(compare(*op, &a, &b)?))
        }
        Node::BitAnd(a, b) => {
            let a = eval_node(a, lookup)?;
            let b = eval_node(b, lookup)?;
            Ok(Lit::Int(bit_int(&a)? & bit_int(&b)?))
        }
        Node::BitOr(a, b) => {
            let a = eval_node(a, lookup)?;
            let b = eval_node(b, lookup)?;
            Ok(Lit::Int(bit_int(&a)? | bit_int(&b)?))
        }
    }
}

/// Integer operand for `&` / `|`: Int as-is, Bool as 0/1, Float truncated.
fn bit_int(l: &Lit) -> Result<i64, CondError> {
    match l {
        Lit::Int(i) => Ok(*i),
        Lit::Bool(b) => Ok(*b as i64),
        Lit::Float(f) => Ok(*f as i64),
        other => Err(CondError::NotNumeric(other.clone())),
    }
}

fn numeric(l: &Lit) -> Result<f64, CondError> {
    match l {
        Lit::Int(i) => Ok(*i as f64),
        Lit::Float(f) => Ok(*f),
        other => Err(CondError::NotNumeric(other.clone())),
    }
}

fn compare(op: Tok, a: &Lit, b: &Lit) -> Result<bool, CondError> {
    match op {
        Tok::Eq | Tok::Ne => {
            let eq = match (a, b) {
                (Lit::Bool(x), Lit::Bool(y)) => x == y,
                (Lit::Str(x), Lit::Str(y)) => x == y,
                (Lit::Int(x), Lit::Int(y)) => x == y,
                (Lit::Int(_) | Lit::Float(_), Lit::Int(_) | Lit::Float(_)) => {
                    numeric(a)? == numeric(b)?
                }
                _ => false,
            };
            Ok(if op == Tok::Eq { eq } else { !eq })
        }
        _ => {
            // Numeric ordering, or lexicographic for two strings.
            let ord = match (a, b) {
                (Lit::Str(x), Lit::Str(y)) => x.cmp(y),
                _ => numeric(a)?
                    .partial_cmp(&numeric(b)?)
                    .ok_or(CondError::NotNumeric(a.clone()))?,
            };
            Ok(match op {
                Tok::Lt => ord.is_lt(),
                Tok::Le => ord.is_le(),
                Tok::Gt => ord.is_gt(),
                Tok::Ge => ord.is_ge(),
                _ => unreachable!(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<Lit> {
        match name {
            "version" => Some(Lit::Int(1018)),
            "flag" => Some(Lit::Bool(true)),
            "count" => Some(Lit::Int(3)),
            _ => None,
        }
    }

    #[test]
    fn basic_conditions() {
        assert!(eval("version >= 1018", &env).unwrap());
        assert!(!eval("version < 1018", &env).unwrap());
        assert!(eval("flag", &env).unwrap());
        assert!(!eval("!flag", &env).unwrap());
        assert!(eval("flag and count == 3", &env).unwrap());
        assert!(eval("version >= 1032 || count == 3", &env).unwrap());
        assert!(eval("(flag && count > 2) || false", &env).unwrap());
        assert!(eval("count & 1 != 0", &env).unwrap());
        assert!(!eval("count & 4 != 0", &env).unwrap());
        assert!(eval("(count | 4) == 7", &env).unwrap());
    }

    #[test]
    fn unknown_identifier_errors() {
        assert_eq!(
            eval("missing == 1", &env),
            Err(CondError::UnknownIdent("missing".into()))
        );
    }
}
