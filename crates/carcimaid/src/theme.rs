//! mermaid's theme variables, and the stylesheets they fill in.
//!
//! Each mermaid theme is a class that starts from a few colours and computes
//! the rest from them, so `themeVariables: {primaryColor: …}` changes much
//! more than one colour. `resources/theme/*.theme` is a port of all eleven
//! (`theme-base.js`, `theme-default.js`, …, mermaid 11.15.0), written as
//! assignments, one per line of mermaid's source and in its order: the
//! constructor's, then those of `updateColors()`, which runs after the
//! overrides are assigned. The overrides are then assigned again, so one
//! always wins over a computed value. [`expr`] evaluates them.
//!
//! The stylesheets are mermaid's too, as its CSS preprocessor writes them,
//! with the same expressions for whatever depends on the theme.

mod css;
mod expr;

use std::collections::HashMap;

use crate::color::css_serialize;
use crate::ir::{Look, Palette, Theme, Theming};
use expr::truthy;

/// The rules every stylesheet starts and ends with.
const HEAD: &str = include_str!("../resources/style/head.css");
const TAIL: &str = include_str!("../resources/style/tail.css");
const SHARED: &str = include_str!("../resources/theme/shared.theme");

/// The variables that are objects; theirs are named `radar.axisColor`, ….
const OBJECTS: [&str; 6] = [
    "packet", "radar", "treeView", "treemap", "wardley", "xyChart",
];

fn source(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../resources/theme/default.theme"),
        Theme::Base => include_str!("../resources/theme/base.theme"),
        Theme::Dark => include_str!("../resources/theme/dark.theme"),
        Theme::Forest => include_str!("../resources/theme/forest.theme"),
        Theme::Neutral => include_str!("../resources/theme/neutral.theme"),
        Theme::Neo => include_str!("../resources/theme/neo.theme"),
        Theme::NeoDark => include_str!("../resources/theme/neo-dark.theme"),
        Theme::Redux => include_str!("../resources/theme/redux.theme"),
        Theme::ReduxDark => include_str!("../resources/theme/redux-dark.theme"),
        Theme::ReduxColor => include_str!("../resources/theme/redux-color.theme"),
        Theme::ReduxDarkColor => include_str!("../resources/theme/redux-dark-color.theme"),
    }
}

/// The assignments of `[name]` in a `.theme` file.
fn section(text: &'static str, name: &str) -> impl Iterator<Item = &'static str> {
    let header = format!("[{name}]");
    text.lines()
        .skip_while(move |l| *l != header)
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// The theme variables a diagram is drawn with: its theme's, with the
/// configuration's `themeVariables` applied.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeVariables {
    vars: HashMap<String, String>,
    theme: Theme,
    look: Look,
    /// The diagram's own rules (`themeCSS`), ready to append.
    css: String,
}

impl ThemeVariables {
    /// The variables of a diagram's theme with its `themeVariables`.
    ///
    /// Only where the diagram's own configuration names the theme does mermaid
    /// compute the theme from the overrides; without a `theme` it lays them
    /// over the finished default theme, so that `primaryColor` alone, say,
    /// changes nothing that was derived from it.
    pub fn new(theming: &Theming) -> ThemeVariables {
        let (named, overrides) = (theming.explicit, &theming.variables);
        let mut t = ThemeVariables {
            theme: theming.theme,
            look: theming.look,
            css: theming.css.as_deref().map(css::scope).unwrap_or_default(),
            ..Default::default()
        };
        let text = source(theming.theme);
        t.assign_all(section(text, "init"));
        if theming.theme == Theme::Default {
            // This one's constructor ends with an `updateColors()` of its own,
            // so what that only fills in is there before the overrides are,
            // but for the variables marked as yet to be calculated.
            t.assign_all(section(text, "update"));
            t.vars.retain(|_, v| v != "calculated");
        }
        if named {
            t.vars.extend(overrides.iter().cloned());
        }
        t.assign_all(section(text, "update"));
        // Overrides replace a computed object where the theme was computed from
        // them, and are merged into it otherwise.
        if named {
            for object in OBJECTS {
                let within = |name: &str| {
                    name.strip_prefix(object)
                        .is_some_and(|r| r.starts_with('.'))
                };
                if overrides.iter().any(|(name, _)| within(name)) {
                    t.vars.retain(|name, _| !within(name));
                }
            }
        }
        t.vars.extend(overrides.iter().cloned());
        t
    }

    fn assign_all(&mut self, lines: impl Iterator<Item = &'static str>) {
        for line in lines {
            if let Some(name) = line.strip_prefix("use ") {
                self.assign_all(section(SHARED, name));
                continue;
            }
            // `12x cScale# = …` is a loop.
            let count = line
                .split_once("x ")
                .and_then(|(n, rest)| Some((n.parse::<i64>().ok()?, rest)));
            match count {
                Some((n, line)) => {
                    for i in 0..n {
                        self.assign(&expr::at_index(line, i));
                    }
                }
                None => self.assign(line),
            }
        }
    }

    /// Run `name = expression`, `name ||= …` or `name ??= …`.
    fn assign(&mut self, line: &str) {
        let (target, value) = line.split_once("= ").unwrap_or((line, ""));
        let (name, op) = target.split_once(' ').unwrap_or((target, ""));
        let keep = match op {
            "||" => self.find(name).is_some_and(truthy),
            "??" => self.find(name).is_some(),
            _ => false,
        };
        if keep {
            return;
        }
        match self.eval(value) {
            Some(v) => self.vars.insert(name.to_string(), v),
            None => self.vars.remove(name),
        };
    }

    fn eval(&self, source: &str) -> Option<String> {
        expr::eval(source, &|name| match name {
            "theme" => Some(self.theme.name()),
            "look" => Some(self.look.name()),
            // The configuration's own `fontFamily`, not the theme's.
            "rootFontFamily" => self
                .find(name)
                .or(Some(r#""trebuchet ms", verdana, arial, sans-serif"#)),
            _ => self.find(name),
        })
    }

    /// The theme they come from.
    pub fn theme(&self) -> Theme {
        self.theme
    }

    /// The look the diagram is drawn in.
    pub fn look(&self) -> Look {
        self.look
    }

    /// A variable's value, unless nothing sets it.
    pub(crate) fn find(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str)
    }

    /// A variable's value, empty when the theme does not set it.
    pub fn get(&self, name: &str) -> &str {
        self.find(name).unwrap_or("")
    }

    /// Whether a variable is set to something JavaScript takes as true.
    pub(crate) fn is_set(&self, name: &str) -> bool {
        truthy(self.get(name))
    }

    /// The first of `names` that is set, as `a || b` picks it.
    pub(crate) fn first(&self, names: &[&str]) -> &str {
        names
            .iter()
            .map(|n| self.get(n))
            .find(|v| truthy(v))
            .unwrap_or("")
    }

    /// A numeric variable (`strokeWidth`, `radius`), or `default`.
    pub(crate) fn number(&self, name: &str, default: f64) -> f64 {
        self.find(name)
            .and_then(|v| v.trim().parse().ok())
            .filter(|v: &f64| v.is_finite())
            .unwrap_or(default)
    }

    /// The colours the flowchart renderer writes onto elements.
    pub(crate) fn palette(&self) -> Palette<'_> {
        Palette {
            look: self.look,
            radius: self.radius(),
            node_shadow: self.is_set("nodeShadow"),
            node_bkg: self.get("mainBkg"),
            node_border: self.get("nodeBorder"),
            state_border: self.first(&["stateBorder", "nodeBorder"]),
            cluster_bkg: self.get("clusterBkg"),
            cluster_border: self.get("clusterBorder"),
            line_color: self.get("lineColor"),
            text_color: self.get("textColor"),
            edge_label_bg: self.get("edgeLabelBackground"),
            gradient_stops: self.gradient(),
        }
    }

    /// The stops of the gradient the `neo` look draws borders with, in the
    /// themes that have one.
    pub(crate) fn gradient(&self) -> Option<(&str, &str)> {
        self.is_set("useGradient")
            .then(|| (self.get("gradientStart"), self.get("gradientStop")))
    }

    /// The attribute the colourful themes tell the `i`th node by, so that their
    /// stylesheets can give each its own colour.
    pub(crate) fn color_id(&self, i: usize) -> String {
        if self.theme.is_colorful() {
            format!(r#" data-color-id="color-{}""#, i % 12)
        } else {
            String::new()
        }
    }

    /// The corner radius of rounded nodes.
    pub(crate) fn radius(&self) -> f64 {
        self.number("radius", 5.0)
    }

    /// The `style` attribute of the small circles that start and end a flow.
    /// The `redux` themes give them a shadow, in every look but the hand-drawn.
    pub(crate) fn dot_style(&self) -> String {
        if self.is_set("nodeShadow") {
            format!(
                r#" style="filter:url(#{}-drop-shadow-small)""#,
                crate::render::ID
            )
        } else {
            String::new()
        }
    }

    /// The colour of the drop shadows most renderers define: white on the dark
    /// themes.
    pub(crate) fn flood(&self) -> &'static str {
        if self.theme.is_dark() {
            "#FFFFFF"
        } else {
            "#000000"
        }
    }

    /// A variable the way a browser writes it back from an inline `style`.
    pub(crate) fn inline_color(&self, name: &str) -> String {
        css_serialize(self.get(name))
    }

    /// The font diagram text is drawn in where only the stylesheet sets it.
    pub(crate) fn font(&self) -> crate::text::Font {
        crate::text::Font::from_css(self.get("fontFamily"), self.get("fontSize"))
    }

    /// A diagram's whole stylesheet, given the template of its own rules,
    /// escaped for the `<style>` element it goes into.
    pub(crate) fn stylesheet(&self, template: &str) -> String {
        self.stylesheet_with(template, "")
    }

    /// The same with `rules` that `classDef`s add, which go last.
    pub(crate) fn stylesheet_with(&self, template: &str, rules: &str) -> String {
        let mut out = String::with_capacity(template.len() + HEAD.len() + TAIL.len());
        for part in [HEAD, template, TAIL] {
            css::fill_in(part.trim_end(), &|e| self.eval(e), &mut out);
        }
        // Put before the font's rule, which is mermaid's own.
        let at = out.rfind("#my-svg :root{").unwrap_or(out.len());
        out.insert_str(at, &self.css);
        out.push_str(rules);
        // As the browser serializes text (quotes stay as they are).
        out.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theming(theme: Theme, explicit: bool, set: &[(&str, &str)]) -> Theming {
        Theming {
            theme,
            explicit,
            variables: set
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Default::default()
        }
    }

    /// Every variable of every theme, for several sets of overrides, against
    /// the values mermaid 11.15.0's own `getThemeVariables` returns. The file
    /// lists a theme's variables, then for each set only those that change.
    #[test]
    fn computes_the_variables_mermaid_does() {
        let mut plain: HashMap<String, String> = HashMap::new();
        let mut want: HashMap<String, String> = HashMap::new();
        let mut case: Option<(String, ThemeVariables)> = None;
        let mut checked = 0;
        let text = include_str!("../resources/theme/expected-variables.tsv");
        for line in text.lines().chain(["[default]"]) {
            if line.starts_with("# ") {
                continue;
            }
            let Some(header) = line.strip_prefix('[') else {
                let (name, value) = line.split_once('\t').unwrap();
                want.insert(name.to_string(), value.to_string());
                continue;
            };
            if let Some((case, got)) = case.take() {
                for (name, value) in &want {
                    assert_eq!(got.get(name), value, "{name} in {case}");
                    checked += 1;
                }
                if case.ends_with(']') {
                    plain.clone_from(&want);
                }
            }
            let (name, set) = header.split_once(']').unwrap();
            let theme = Theme::from_name(name).unwrap();
            let set: Vec<(&str, &str)> = set
                .split(';')
                .filter_map(|p| p.trim().split_once('='))
                .collect();
            want.clone_from(&plain);
            if set.is_empty() {
                want.clear();
            }
            let vars = ThemeVariables::new(&theming(theme, true, &set));
            case = Some((line.to_string(), vars));
        }
        assert!(checked > 10_000, "{checked}");
    }

    #[test]
    fn derives_only_for_a_named_theme() {
        let set = [("primaryColor", "#ffcccc")];
        let named = ThemeVariables::new(&theming(Theme::Base, true, &set));
        assert_eq!(named.get("mainBkg"), "#ffcccc");
        let unnamed = ThemeVariables::new(&theming(Theme::Default, false, &set));
        assert_eq!(unnamed.get("primaryColor"), "#ffcccc");
        assert_eq!(unnamed.get("mainBkg"), "#ECECFF");
    }

    #[test]
    fn overriding_an_object_replaces_it_in_a_named_theme() {
        let set = [("radar.axisColor", "red")];
        let named = ThemeVariables::new(&theming(Theme::Base, true, &set));
        assert_eq!(named.get("radar.axisColor"), "red");
        assert_eq!(named.find("radar.curveOpacity"), None);
        let unnamed = ThemeVariables::new(&theming(Theme::Default, false, &set));
        assert_eq!(unnamed.get("radar.curveOpacity"), "0.5");
    }

    #[test]
    fn user_rules_are_scoped_and_come_before_the_font() {
        let mut t = theming(Theme::Default, false, &[("fontFamily", "")]);
        t.css = Some(".node rect { fill: red }".into());
        let css = ThemeVariables::new(&t).stylesheet("#my-svg .a{fill:${textColor};}");
        assert!(css.starts_with("#my-svg{font-size:16px;"), "{css}");
        assert!(css.contains("#my-svg .a{fill:#333;}"));
        let own = css.find("#my-svg .node rect{fill:red;}").unwrap();
        assert!(own < css.find("#my-svg :root{").unwrap());
    }
}
