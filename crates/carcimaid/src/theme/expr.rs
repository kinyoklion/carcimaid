//! The small expression language that the theme classes (`resources/theme`)
//! and the stylesheets (`resources/style`) are written in.
//!
//! It has just what mermaid's sources use to compute them: variables,
//! `'literals'`, numbers, `||`, `??`, `==`, `~` (contains), `a ? b : c` and calls of khroma's colour
//! functions. In a loop, `#` in a name stands for the index, `#+1` and `#-1`
//! for its neighbours and `#%8` for the remainder.

use crate::color::{adjust, adjust_rgb, fade, invert, is_dark, lighten};

/// Whether JavaScript would take a configuration value as true.
pub(super) fn truthy(v: &str) -> bool {
    !matches!(v, "" | "false" | "0" | "null")
}

/// Evaluate `source` with the variables `lookup` finds. `None` is JavaScript's
/// `undefined`.
pub(super) fn eval<'a>(
    source: &str,
    lookup: &'a dyn Fn(&str) -> Option<&'a str>,
) -> Option<String> {
    let mut p = Parser {
        rest: source,
        lookup,
    };
    let v = p.ternary();
    debug_assert!(p.rest.trim().is_empty(), "left over in `{source}`");
    v
}

/// `source` with the `#`s outside its literals replaced for the index `i`.
pub(super) fn at_index(source: &str, i: i64) -> String {
    let mut out = String::with_capacity(source.len());
    let mut quoted = false;
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '#' if !quoted => {
                let (n, used) = match rest.as_bytes() {
                    [op @ (b'+' | b'-' | b'%'), d @ b'0'..=b'9', ..] => {
                        let d = i64::from(d - b'0');
                        let n = match op {
                            b'+' => i + d,
                            b'-' => i - d,
                            _ => i % d,
                        };
                        (n, 2)
                    }
                    _ => (i, 0),
                };
                out.push_str(&n.to_string());
                rest = &rest[used..];
            }
            _ => {
                quoted ^= c == '\'';
                out.push(c);
            }
        }
    }
    out
}

struct Parser<'s, 'a> {
    rest: &'s str,
    lookup: &'a dyn Fn(&str) -> Option<&'a str>,
}

impl<'s> Parser<'s, '_> {
    fn eat(&mut self, token: &str) -> bool {
        self.rest = self.rest.trim_start();
        match self.rest.strip_prefix(token) {
            Some(r) => {
                self.rest = r;
                true
            }
            None => false,
        }
    }

    fn ternary(&mut self) -> Option<String> {
        let condition = self.either();
        if !self.eat("?") {
            return condition;
        }
        let yes = self.ternary();
        self.eat(":");
        let no = self.ternary();
        if condition.is_some_and(|c| truthy(&c)) {
            yes
        } else {
            no
        }
    }

    fn either(&mut self) -> Option<String> {
        let mut v = self.comparison();
        loop {
            if self.eat("||") {
                let other = self.comparison();
                if !v.as_deref().is_some_and(truthy) {
                    v = other;
                }
            } else if self.eat("??") {
                let other = self.comparison();
                v = v.or(other);
            } else {
                return v;
            }
        }
    }

    fn comparison(&mut self) -> Option<String> {
        let v = self.value();
        if self.eat("==") {
            return Some((v == self.value()).to_string());
        }
        if self.eat("~") {
            let part = self.value().unwrap_or_default();
            return Some(v.is_some_and(|v| v.contains(&part)).to_string());
        }
        v
    }

    fn value(&mut self) -> Option<String> {
        if self.eat("(") {
            let v = self.ternary();
            self.eat(")");
            return v;
        }
        if self.eat("'") {
            let (text, rest) = self.rest.split_once('\'').unwrap_or((self.rest, ""));
            self.rest = rest;
            return Some(text.to_string());
        }
        let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        let end = self.rest.find(|c| !word(c)).unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        if rest.starts_with('(') {
            return self.call(name);
        }
        if matches!(name, "true" | "false")
            || name.starts_with(|c: char| c == '-' || c.is_ascii_digit())
        {
            return Some(name.to_string());
        }
        (self.lookup)(name).map(str::to_string)
    }

    fn call(&mut self, name: &str) -> Option<String> {
        self.eat("(");
        let mut args = Vec::new();
        while !self.eat(")") {
            args.push(self.ternary().unwrap_or_default());
            if !self.eat(",") && !self.rest.trim_start().starts_with(')') {
                break;
            }
        }
        let color = args.first().map_or("", String::as_str);
        let n = |i: usize| args.get(i).and_then(|a| a.parse::<f64>().ok());
        Some(match name {
            // Without an amount, khroma makes the lightness `NaN`.
            "lighten" => lighten(color, n(1).unwrap_or(f64::NAN)),
            "darken" => lighten(color, -n(1).unwrap_or(f64::NAN)),
            "invert" => invert(color),
            "isDark" => is_dark(color).to_string(),
            "fade" => fade(color, n(1)?),
            "adjust" => adjust(color, n(1)?, n(2)?, n(3)?),
            "adjustRgb" => adjust_rgb(color, [n(1)?, n(2)?, n(3)?]),
            "rgba" => fade(&format!("rgb({color},{},{})", n(1)?, n(2)?), n(3)?),
            // `mkBorder` of `theme-helpers.js`.
            "border" => {
                let dark = (self.lookup)("darkMode").is_some_and(truthy);
                adjust(color, 0.0, -40.0, if dark { 10.0 } else { -10.0 })
            }
            // `url(#drop-shadow)` names the filter mermaid defines, whose id
            // starts with the diagram's.
            "scoped" if truthy(color) => {
                color.replace("url(#drop-shadow)", "url(#my-svg-drop-shadow)")
            }
            "scoped" => "none".into(),
            // `scale(i, a, b)` is the number `a + b * i`.
            "scale" => (n(1)? + n(2)? * n(0)?).to_string(),
            "max" => n(0)?.max(n(1)?).to_string(),
            _ => {
                debug_assert!(false, "unknown function `{name}`");
                return None;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> Option<String> {
        let lookup = |name: &str| match name {
            "white" => Some("#ffffff"),
            "empty" => Some(""),
            "theme" => Some("redux-dark"),
            "scale3" => Some("three"),
            _ => None,
        };
        eval(source, &lookup)
    }

    #[test]
    fn evaluates_expressions() {
        for (source, want) in [
            ("white", Some("#ffffff")),
            ("nothing", None),
            ("nothing || empty || 'x'", Some("x")),
            ("empty ?? 'x'", Some("")),
            ("nothing ?? 'x'", Some("x")),
            ("theme == 'redux' ? 1 : 2", Some("2")),
            ("theme ~ 'redux' ? invert(white) : 2", Some("#000000")),
            ("theme ~ 'neo' ? 1 : theme ~ 'dark' ? 'b' : 'c'", Some("b")),
            ("(nothing || theme == 'redux-dark') ? 1 : 2", Some("1")),
            ("max(scale(3, 10, -4), 2)", Some("2")),
            ("lighten(white)", Some("hsl(0, 0%, NaN%)")),
        ] {
            assert_eq!(run(source).as_deref(), want, "{source}");
        }
        assert_eq!(run(&at_index("scale#", 3)).as_deref(), Some("three"));
        assert_eq!(run(&at_index("scale#%4", 7)).as_deref(), Some("three"));
        assert_eq!(at_index("a#-1 '#fff' #+1", 0), "a-1 '#fff' 1");
    }
}
