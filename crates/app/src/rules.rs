//! Hide-rule expressions: words combined with `AND`, `OR`, `NOT` and
//! parentheses, matched case-insensitively against a node's name and stats.
//!
//! `flask`, `flask AND charges`, `flask OR charm`, `mana AND NOT regeneration`,
//! `"energy shield" AND (life OR mana)`. Adjacent terms mean AND. Operators
//! are uppercase so ordinary words such as "and" stay searchable.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Term(String),
    Not(Box<Expr>),
    And(Vec<Expr>),
    Or(Vec<Expr>),
}

impl Expr {
    /// `hay` must already be lowercase.
    pub fn eval(&self, hay: &str) -> bool {
        match self {
            Expr::Term(t) => hay.contains(t.as_str()),
            Expr::Not(e) => !e.eval(hay),
            Expr::And(v) => v.iter().all(|e| e.eval(hay)),
            Expr::Or(v) => v.iter().any(|e| e.eval(hay)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    And,
    Or,
    Not,
    Open,
    Close,
}

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            c if c.is_whitespace() => {
                chars.next();
            }
            '(' => {
                chars.next();
                out.push(Tok::Open);
            }
            ')' => {
                chars.next();
                out.push(Tok::Close);
            }
            '"' => {
                chars.next();
                let mut w = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some(c) => w.push(c),
                        None => return Err("unclosed quote".into()),
                    }
                }
                out.push(Tok::Word(w.to_lowercase()));
            }
            _ => {
                let mut w = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() || c == '(' || c == ')' {
                        break;
                    }
                    w.push(c);
                    chars.next();
                }
                out.push(match w.as_str() {
                    "AND" => Tok::And,
                    "OR" => Tok::Or,
                    "NOT" => Tok::Not,
                    _ => Tok::Word(w.to_lowercase()),
                });
            }
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut parts = vec![self.and()?];
        while self.peek() == Some(&Tok::Or) {
            self.pos += 1;
            parts.push(self.and()?);
        }
        Ok(if parts.len() == 1 {
            parts.remove(0)
        } else {
            Expr::Or(parts)
        })
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut parts = vec![self.unary()?];
        loop {
            match self.peek() {
                Some(Tok::And) => self.pos += 1,
                Some(Tok::Word(_) | Tok::Not | Tok::Open) => {}
                _ => break,
            }
            parts.push(self.unary()?);
        }
        Ok(if parts.len() == 1 {
            parts.remove(0)
        } else {
            Expr::And(parts)
        })
    }

    fn unary(&mut self) -> Result<Expr, String> {
        match self.toks.get(self.pos).cloned() {
            Some(Tok::Not) => {
                self.pos += 1;
                Ok(Expr::Not(Box::new(self.unary()?)))
            }
            Some(Tok::Word(w)) => {
                self.pos += 1;
                Ok(Expr::Term(w))
            }
            Some(Tok::Open) => {
                self.pos += 1;
                let e = self.or()?;
                if self.peek() != Some(&Tok::Close) {
                    return Err("missing )".into());
                }
                self.pos += 1;
                Ok(e)
            }
            Some(Tok::Close) => Err("unexpected )".into()),
            Some(Tok::And | Tok::Or) => Err("operator needs a term before it".into()),
            None => Err("expected a term".into()),
        }
    }
}

pub fn parse(src: &str) -> Result<Expr, String> {
    let toks = lex(src)?;
    if toks.is_empty() {
        return Err("empty".into());
    }
    let mut p = Parser { toks, pos: 0 };
    let e = p.or()?;
    if p.pos < p.toks.len() {
        return Err("unexpected token".into());
    }
    Ok(e)
}

/// Node-type scope bits for a rule.
pub const SMALL: u8 = 1;
pub const NOTABLE: u8 = 2;
pub const KEYSTONE: u8 = 4;
pub const ALL_KINDS: u8 = SMALL | NOTABLE | KEYSTONE;

/// One hide rule. `expr`/`hits` are derived from `text` and not saved.
pub struct Rule {
    pub text: String,
    pub enabled: bool,
    /// Fade matches instead of hiding them.
    pub fade: bool,
    pub scope: u8,
    pub expr: Result<Expr, String>,
    pub hits: usize,
}

impl Rule {
    pub fn new(text: &str, enabled: bool, fade: bool, scope: u8) -> Self {
        Self {
            text: text.to_owned(),
            enabled,
            fade,
            scope,
            expr: parse(text),
            hits: 0,
        }
    }
}

/// Rule as stored in a preset file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RuleSpec {
    pub text: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub fade: bool,
    /// Any of "small", "notable", "keystone"; empty or missing means all.
    #[serde(default)]
    pub scope: Vec<String>,
}

fn yes() -> bool {
    true
}

impl RuleSpec {
    pub fn from_rule(r: &Rule) -> Self {
        let mut scope = Vec::new();
        if r.scope != ALL_KINDS {
            for (bit, name) in [
                (SMALL, "small"),
                (NOTABLE, "notable"),
                (KEYSTONE, "keystone"),
            ] {
                if r.scope & bit != 0 {
                    scope.push(name.to_owned());
                }
            }
        }
        Self {
            text: r.text.clone(),
            enabled: r.enabled,
            fade: r.fade,
            scope,
        }
    }

    pub fn to_rule(&self) -> Rule {
        let scope = if self.scope.is_empty() {
            ALL_KINDS
        } else {
            self.scope.iter().fold(0, |m, s| {
                m | match s.as_str() {
                    "small" => SMALL,
                    "notable" => NOTABLE,
                    "keystone" => KEYSTONE,
                    _ => 0,
                }
            })
        };
        Rule::new(&self.text, self.enabled, self.fade, scope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(src: &str, hay: &str) -> bool {
        parse(src).expect("parses").eval(hay)
    }

    #[test]
    fn operators_precedence_and_errors() {
        let flask = "lifeflask\n20% increased flask charges gained";
        assert!(m("flask", flask));
        assert!(m("flask AND charges", flask));
        assert!(m("flask charges", flask)); // implicit AND
        assert!(!m("flask AND NOT charges", flask));
        assert!(m("charm OR flask", flask));
        // NOT binds tighter than AND, AND tighter than OR.
        assert!(m("fire AND cold OR flask", flask));
        assert!(!m("fire AND (cold OR flask)", flask));
        assert!(m("\"flask charges\"", flask));
        assert!(m("FLASK", flask)); // terms are case-insensitive
        assert!(parse("flask AND").is_err());
        assert!(parse("(flask").is_err());
        assert!(parse("   ").is_err());
    }
}
