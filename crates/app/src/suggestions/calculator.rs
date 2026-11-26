//! Min's calculator plugin and its recursive-descent parser.

use super::{Suggestion, SuggestionKind, SuggestionPlugin};

/// Min's calculator plugin: arithmetic-only input returns one result row that is
/// copied to the clipboard when clicked.
pub struct CalculatorPlugin;

impl SuggestionPlugin for CalculatorPlugin {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let text = query.trim();
        if text.len() < 3 || text.len() > 100 {
            return Vec::new();
        }
        let Some(result) = evaluate_expression(text) else {
            return Vec::new();
        };
        vec![Suggestion {
            title: result,
            url: String::new(),
            kind: SuggestionKind::Calculator,
        }]
    }
}

/// Recursive-descent evaluator for `+ - * / % ^`, parentheses, unary minus,
/// decimals and the constants `pi`/`e`. Returns a trimmed result string.
pub fn evaluate_expression(input: &str) -> Option<String> {
    let mut parser = ExprParser {
        bytes: input.as_bytes(),
        position: 0,
    };
    let value = parser.expression()?;
    parser.skip_whitespace();
    if parser.position != parser.bytes.len() || !value.is_finite() {
        return None;
    }
    let text = format!("{value:.10}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    Some(if text.is_empty() {
        "0".to_string()
    } else {
        text.to_string()
    })
}

struct ExprParser<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl ExprParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.position += 1;
        }
    }

    fn expression(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'+') => {
                    self.position += 1;
                    value += self.term()?;
                }
                Some(b'-') => {
                    self.position += 1;
                    value -= self.term()?;
                }
                _ => return Some(value),
            }
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'*') => {
                    self.position += 1;
                    value *= self.unary()?;
                }
                Some(b'/') => {
                    self.position += 1;
                    value /= self.unary()?;
                }
                Some(b'%') => {
                    self.position += 1;
                    value %= self.unary()?;
                }
                _ => return Some(value),
            }
        }
    }

    fn unary(&mut self) -> Option<f64> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'-') => {
                self.position += 1;
                Some(-self.unary()?)
            }
            Some(b'+') => {
                self.position += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.primary()?;
        self.skip_whitespace();
        if self.peek() == Some(b'^') {
            self.position += 1;
            // Right-associative exponent; unary binds looser than `^`.
            return Some(base.powf(self.unary()?));
        }
        Some(base)
    }

    fn primary(&mut self) -> Option<f64> {
        self.skip_whitespace();
        match self.peek()? {
            b'(' => {
                self.position += 1;
                let value = self.expression()?;
                self.skip_whitespace();
                if self.peek() != Some(b')') {
                    return None;
                }
                self.position += 1;
                Some(value)
            }
            b'p' if self.bytes[self.position..].starts_with(b"pi") => {
                self.position += 2;
                Some(std::f64::consts::PI)
            }
            b'e' => {
                self.position += 1;
                Some(std::f64::consts::E)
            }
            b'0'..=b'9' | b'.' => {
                let start = self.position;
                while matches!(self.peek(), Some(b'0'..=b'9' | b'.')) {
                    self.position += 1;
                }
                std::str::from_utf8(&self.bytes[start..self.position])
                    .ok()?
                    .parse()
                    .ok()
            }
            _ => None,
        }
    }
}
