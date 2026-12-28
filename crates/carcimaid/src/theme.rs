//! mermaid's theme variables.
//!
//! Each mermaid theme is a class that starts from a few colours and computes
//! the rest from them, so `themeVariables: {primaryColor: …}` changes much
//! more than one colour. This is a port of the five classic theme classes
//! (`theme-base.js`, `theme-default.js`, `theme-dark.js`, `theme-forest.js`
//! and `theme-neutral.js`, mermaid 11.15.0) for the variables the flowchart,
//! sequence, gantt and venn diagrams, Wardley maps and event models read, and
//! those they are computed from.
//!
//! The classes are written here as tables of assignments, one per line of
//! mermaid's source and in its order: the constructor's, then those of
//! `updateColors()`, which runs after the overrides are assigned. The
//! overrides are then assigned again, so one always wins over a computed
//! value.

use std::collections::HashMap;

use crate::color::{adjust, css_serialize, fade, invert, lighten};
use crate::ir::{Palette, Theme};

/// How a variable is computed.
#[derive(Clone, Copy)]
enum Value {
    /// A constant.
    Lit(&'static str),
    /// Another variable's value.
    Var(&'static str),
    /// `lighten(variable, amount)`; negative is `darken`.
    Lighten(&'static str, f64),
    /// `invert(variable)`.
    Invert(&'static str),
    /// `adjust(variable, {h, l})`.
    Adjust(&'static str, f64, f64),
    /// `mkBorder(variable, darkMode)`.
    Border(&'static str),
    /// `darkMode ? a : b`.
    IfDark(&'static Value, &'static Value),
    /// `variable || value`.
    Or(&'static str, &'static Value),
}

use Value::{Adjust, Border, IfDark, Invert, Lighten, Lit, Or, Var};

type Assign = (&'static str, Value);

struct ThemeClass {
    /// The constructor.
    init: &'static [Assign],
    /// `updateColors()`.
    update: &'static [Assign],
    /// Whether `updateColors()` only fills in what is unset (`this.x =
    /// this.x || …`), as the base theme's does.
    keep_set: bool,
}

const FONT_FAMILY: Assign = (
    "fontFamily",
    Lit(r#""trebuchet ms", verdana, arial, sans-serif"#),
);
const FONT_SIZE: Assign = ("fontSize", Lit("16px"));
const STROKE_WIDTH: Assign = ("strokeWidth", Lit("1"));
const NOTE_FONT_WEIGHT: Assign = ("noteFontWeight", Lit("normal"));
const TASK_TEXT_CLICKABLE: Assign = ("taskTextClickableColor", Lit("#003163"));
const DROP_SHADOW: Assign = (
    "dropShadow",
    Lit("drop-shadow( 1px 2px 2px rgba(185,185,185,1))"),
);

static BASE: ThemeClass = ThemeClass {
    keep_set: true,
    init: &[
        ("background", Lit("#f4f4f4")),
        ("primaryColor", Lit("#fff4dd")),
        ("noteBkgColor", Lit("#fff5ad")),
        ("noteTextColor", Lit("#333")),
        STROKE_WIDTH,
        FONT_FAMILY,
        FONT_SIZE,
        ("useGradient", Lit("true")),
        DROP_SHADOW,
    ],
    update: &[
        ("primaryTextColor", IfDark(&Lit("#eee"), &Lit("#333"))),
        ("secondaryColor", Adjust("primaryColor", -120.0, 0.0)),
        ("tertiaryColor", Adjust("primaryColor", 180.0, 5.0)),
        ("primaryBorderColor", Border("primaryColor")),
        ("secondaryBorderColor", Border("secondaryColor")),
        ("tertiaryBorderColor", Border("tertiaryColor")),
        ("noteBorderColor", Border("noteBkgColor")),
        ("noteBkgColor", Lit("#fff5ad")),
        ("noteTextColor", Lit("#333")),
        ("secondaryTextColor", Invert("secondaryColor")),
        ("tertiaryTextColor", Invert("tertiaryColor")),
        ("lineColor", Invert("background")),
        ("arrowheadColor", Invert("background")),
        ("textColor", Var("primaryTextColor")),
        ("border2", Var("tertiaryBorderColor")),
        ("mainBkg", Var("primaryColor")),
        ("nodeBorder", Var("primaryBorderColor")),
        ("clusterBkg", Var("tertiaryColor")),
        ("clusterBorder", Var("tertiaryBorderColor")),
        ("titleColor", Var("tertiaryTextColor")),
        (
            "edgeLabelBackground",
            IfDark(&Lighten("secondaryColor", -30.0), &Var("secondaryColor")),
        ),
        ("nodeTextColor", Var("primaryTextColor")),
        ("actorBorder", Var("primaryBorderColor")),
        ("actorBkg", Var("mainBkg")),
        ("actorTextColor", Var("primaryTextColor")),
        ("actorLineColor", Var("actorBorder")),
        ("labelBoxBkgColor", Var("actorBkg")),
        ("signalColor", Var("textColor")),
        ("signalTextColor", Var("textColor")),
        ("labelBoxBorderColor", Var("actorBorder")),
        ("labelTextColor", Var("actorTextColor")),
        ("loopTextColor", Var("actorTextColor")),
        ("activationBorderColor", Lighten("secondaryColor", -10.0)),
        ("activationBkgColor", Var("secondaryColor")),
        ("sequenceNumberColor", Invert("lineColor")),
        ("sectionBkgColor", Var("tertiaryColor")),
        ("altSectionBkgColor", Lit("white")),
        ("sectionBkgColor2", Var("primaryColor")),
        ("excludeBkgColor", Lit("#eeeeee")),
        ("taskBorderColor", Var("primaryBorderColor")),
        ("taskBkgColor", Var("primaryColor")),
        ("activeTaskBorderColor", Var("primaryColor")),
        ("activeTaskBkgColor", Lighten("primaryColor", 23.0)),
        ("gridColor", Lit("lightgrey")),
        ("doneTaskBkgColor", Lit("lightgrey")),
        ("doneTaskBorderColor", Lit("grey")),
        ("critBorderColor", Lit("#ff8888")),
        ("critBkgColor", Lit("red")),
        ("todayLineColor", Lit("red")),
        ("vertLineColor", Lit("navy")),
        ("taskTextColor", Var("textColor")),
        ("taskTextOutsideColor", Var("textColor")),
        ("taskTextLightColor", Var("textColor")),
        ("taskTextDarkColor", Var("textColor")),
        TASK_TEXT_CLICKABLE,
        NOTE_FONT_WEIGHT,
        ("errorBkgColor", Var("tertiaryColor")),
        ("errorTextColor", Var("tertiaryTextColor")),
        ("gradientStart", Var("primaryBorderColor")),
        ("gradientStop", Var("secondaryBorderColor")),
        ("venn1", Adjust("primaryColor", 0.0, -30.0)),
        ("venn2", Adjust("secondaryColor", 0.0, -30.0)),
        ("venn3", Adjust("tertiaryColor", 0.0, -30.0)),
        ("venn4", Adjust("primaryColor", 60.0, -30.0)),
        ("venn5", Adjust("primaryColor", -60.0, -30.0)),
        ("venn6", Adjust("secondaryColor", 60.0, -30.0)),
        ("venn7", Adjust("primaryColor", 120.0, -30.0)),
        ("venn8", Adjust("secondaryColor", 120.0, -30.0)),
        ("vennTitleTextColor", Var("titleColor")),
        ("vennSetTextColor", Var("textColor")),
    ],
};

static DEFAULT: ThemeClass = ThemeClass {
    keep_set: false,
    init: &[
        ("primaryColor", Lit("#ECECFF")),
        ("secondaryColor", Lit("#ffffde")),
        ("tertiaryColor", Adjust("primaryColor", -160.0, 0.0)),
        ("primaryBorderColor", Border("primaryColor")),
        ("secondaryBorderColor", Border("secondaryColor")),
        ("tertiaryBorderColor", Border("tertiaryColor")),
        ("primaryTextColor", Invert("primaryColor")),
        ("secondaryTextColor", Invert("secondaryColor")),
        ("tertiaryTextColor", Invert("tertiaryColor")),
        ("background", Lit("white")),
        ("mainBkg", Lit("#ECECFF")),
        ("secondBkg", Lit("#ffffde")),
        ("lineColor", Lit("#333333")),
        ("border1", Lit("#9370DB")),
        ("border2", Lit("#aaaa33")),
        ("arrowheadColor", Lit("#333333")),
        FONT_FAMILY,
        FONT_SIZE,
        ("labelBackground", Lit("rgba(232,232,232, 0.8)")),
        ("textColor", Lit("#333")),
        STROKE_WIDTH,
        ("actorTextColor", Lit("black")),
        ("noteBkgColor", Lit("#fff5ad")),
        ("activationBorderColor", Lit("#666")),
        ("activationBkgColor", Lit("#f4f4f4")),
        ("sequenceNumberColor", Lit("white")),
        ("excludeBkgColor", Lit("#eeeeee")),
        ("sectionBkgColor", Lit("rgba(102, 102, 255, 0.49)")),
        ("altSectionBkgColor", Lit("white")),
        ("sectionBkgColor2", Lit("#fff400")),
        ("taskBorderColor", Lit("#534fbc")),
        ("taskBkgColor", Lit("#8a90dd")),
        ("taskTextLightColor", Lit("white")),
        ("taskTextDarkColor", Lit("black")),
        TASK_TEXT_CLICKABLE,
        ("activeTaskBorderColor", Lit("#534fbc")),
        ("activeTaskBkgColor", Lit("#bfc7ff")),
        ("gridColor", Lit("lightgrey")),
        ("doneTaskBkgColor", Lit("lightgrey")),
        ("doneTaskBorderColor", Lit("grey")),
        ("critBorderColor", Lit("#ff8888")),
        ("critBkgColor", Lit("red")),
        ("todayLineColor", Lit("red")),
        ("vertLineColor", Lit("navy")),
        NOTE_FONT_WEIGHT,
        ("errorBkgColor", Lit("#552222")),
        ("errorTextColor", Lit("#552222")),
        ("useGradient", Lit("false")),
        ("gradientStart", Var("primaryBorderColor")),
        ("gradientStop", Var("secondaryBorderColor")),
        (
            "dropShadow",
            Lit("drop-shadow(1px 2px 2px rgba(185, 185, 185, 1))"),
        ),
    ],
    update: &[
        ("nodeBorder", Var("border1")),
        ("clusterBkg", Var("secondBkg")),
        ("clusterBorder", Var("border2")),
        ("titleColor", Var("textColor")),
        ("edgeLabelBackground", Var("labelBackground")),
        ("actorBorder", Var("border1")),
        ("actorBkg", Var("mainBkg")),
        ("labelBoxBkgColor", Var("actorBkg")),
        ("signalColor", Var("textColor")),
        ("signalTextColor", Var("textColor")),
        ("labelBoxBorderColor", Var("actorBorder")),
        ("labelTextColor", Var("actorTextColor")),
        ("loopTextColor", Var("actorTextColor")),
        ("noteBorderColor", Var("border2")),
        ("noteTextColor", Var("actorTextColor")),
        ("actorLineColor", Var("actorBorder")),
        ("taskTextColor", Var("taskTextLightColor")),
        ("taskTextOutsideColor", Var("taskTextDarkColor")),
        ("venn1", Adjust("primaryColor", 0.0, -30.0)),
        ("venn2", Adjust("secondaryColor", 0.0, -30.0)),
        ("venn3", Adjust("tertiaryColor", 0.0, -40.0)),
        ("venn4", Adjust("primaryColor", 60.0, -30.0)),
        ("venn5", Adjust("primaryColor", -60.0, -30.0)),
        ("venn6", Adjust("secondaryColor", 60.0, -30.0)),
        ("venn7", Adjust("primaryColor", 120.0, -30.0)),
        ("venn8", Adjust("secondaryColor", 120.0, -30.0)),
        ("vennTitleTextColor", Var("titleColor")),
        ("vennSetTextColor", Var("textColor")),
    ],
};

static DARK: ThemeClass = ThemeClass {
    keep_set: false,
    init: &[
        ("background", Lit("#333")),
        ("primaryColor", Lit("#1f2020")),
        ("secondaryColor", Lighten("primaryColor", 16.0)),
        ("tertiaryColor", Adjust("primaryColor", -160.0, 0.0)),
        ("primaryBorderColor", Invert("background")),
        ("secondaryBorderColor", Border("secondaryColor")),
        ("tertiaryBorderColor", Border("tertiaryColor")),
        ("primaryTextColor", Invert("primaryColor")),
        ("secondaryTextColor", Invert("secondaryColor")),
        ("tertiaryTextColor", Invert("tertiaryColor")),
        ("mainBkg", Lit("#1f2020")),
        ("mainContrastColor", Lit("lightgrey")),
        // `lighten(invert("#323D47"), 10)`
        ("darkTextColor", Lit("#cdc2b8")),
        ("darkTextColor", Lighten("darkTextColor", 10.0)),
        ("border1", Lit("#ccc")),
        ("border2", Lit("rgba(255, 255, 255, 0.25)")),
        FONT_FAMILY,
        FONT_SIZE,
        ("labelBackground", Lit("#181818")),
        ("textColor", Lit("#ccc")),
        STROKE_WIDTH,
        ("titleColor", Lit("#F9FFFE")),
        ("sequenceNumberColor", Lit("black")),
        ("sectionBkgColor2", Lit("#EAE8D9")),
        ("sectionBkgColor", Lighten("sectionBkgColor2", -30.0)),
        ("excludeBkgColor", Lighten("sectionBkgColor", -10.0)),
        ("taskBorderColor", Lit("#ffffff")),
        TASK_TEXT_CLICKABLE,
        ("activeTaskBorderColor", Lit("#ffffff")),
        ("activeTaskBkgColor", Lit("#81B1DB")),
        ("doneTaskBorderColor", Lit("grey")),
        ("critBorderColor", Lit("#E83737")),
        ("critBkgColor", Lit("#E83737")),
        ("todayLineColor", Lit("#DB5757")),
        ("vertLineColor", Lit("#00BFFF")),
        ("errorBkgColor", Lit("#a44141")),
        ("errorTextColor", Lit("#ddd")),
        ("useGradient", Lit("true")),
        ("gradientStart", Var("primaryBorderColor")),
        ("gradientStop", Var("secondaryBorderColor")),
        DROP_SHADOW,
        NOTE_FONT_WEIGHT,
    ],
    update: &[
        ("secondBkg", Lighten("mainBkg", 16.0)),
        ("lineColor", Var("mainContrastColor")),
        ("arrowheadColor", Var("mainContrastColor")),
        ("nodeBorder", Var("border1")),
        ("clusterBkg", Var("secondBkg")),
        ("clusterBorder", Var("border2")),
        ("edgeLabelBackground", Lighten("labelBackground", 25.0)),
        ("actorBorder", Var("border1")),
        ("actorBkg", Var("mainBkg")),
        ("actorTextColor", Var("mainContrastColor")),
        ("actorLineColor", Var("actorBorder")),
        ("signalColor", Var("mainContrastColor")),
        ("signalTextColor", Var("mainContrastColor")),
        ("labelBoxBkgColor", Var("actorBkg")),
        ("labelBoxBorderColor", Var("actorBorder")),
        ("labelTextColor", Var("mainContrastColor")),
        ("loopTextColor", Var("mainContrastColor")),
        ("noteBorderColor", Var("secondaryBorderColor")),
        ("noteBkgColor", Var("secondBkg")),
        ("noteTextColor", Var("secondaryTextColor")),
        ("activationBorderColor", Var("border1")),
        ("activationBkgColor", Var("secondBkg")),
        ("altSectionBkgColor", Var("background")),
        ("taskBkgColor", Lighten("mainBkg", 23.0)),
        ("taskTextColor", Var("darkTextColor")),
        ("taskTextLightColor", Var("mainContrastColor")),
        ("taskTextOutsideColor", Var("taskTextLightColor")),
        ("gridColor", Var("mainContrastColor")),
        ("doneTaskBkgColor", Var("mainContrastColor")),
        ("taskTextDarkColor", Invert("doneTaskBkgColor")),
        ("cScale0", Or("cScale0", &Var("primaryColor"))),
        ("cScale1", Or("cScale1", &Lit("#0b0000"))),
        ("cScale2", Or("cScale2", &Lit("#4d1037"))),
        ("cScale3", Or("cScale3", &Lit("#3f5258"))),
        ("cScale4", Or("cScale4", &Lit("#4f2f1b"))),
        ("cScale5", Or("cScale5", &Lit("#6e0a0a"))),
        ("cScale6", Or("cScale6", &Lit("#3b0048"))),
        ("cScale7", Or("cScale7", &Lit("#995a01"))),
        ("venn1", Lighten("cScale0", 30.0)),
        ("venn2", Lighten("cScale1", 30.0)),
        ("venn3", Lighten("cScale2", 30.0)),
        ("venn4", Lighten("cScale3", 30.0)),
        ("venn5", Lighten("cScale4", 30.0)),
        ("venn6", Lighten("cScale5", 30.0)),
        ("venn7", Lighten("cScale6", 30.0)),
        ("venn8", Lighten("cScale7", 30.0)),
        ("vennTitleTextColor", Var("titleColor")),
        ("vennSetTextColor", Var("textColor")),
    ],
};

static FOREST: ThemeClass = ThemeClass {
    keep_set: false,
    init: &[
        ("primaryColor", Lit("#cde498")),
        ("secondaryColor", Lit("#cdffb2")),
        ("background", Lit("white")),
        ("mainBkg", Lit("#cde498")),
        ("secondBkg", Lit("#cdffb2")),
        ("border1", Lit("#13540c")),
        ("border2", Lit("#6eaa49")),
        ("arrowheadColor", Lit("green")),
        FONT_FAMILY,
        FONT_SIZE,
        ("tertiaryColor", Lighten("primaryColor", 10.0)),
        ("primaryBorderColor", Border("primaryColor")),
        ("secondaryBorderColor", Border("secondaryColor")),
        ("tertiaryBorderColor", Border("tertiaryColor")),
        ("primaryTextColor", Invert("primaryColor")),
        ("secondaryTextColor", Invert("secondaryColor")),
        ("tertiaryTextColor", Invert("primaryColor")),
        ("lineColor", Invert("background")),
        ("textColor", Invert("background")),
        STROKE_WIDTH,
        ("titleColor", Lit("#333")),
        ("edgeLabelBackground", Lit("#e8e8e8")),
        ("actorTextColor", Lit("black")),
        ("signalColor", Lit("#333")),
        ("signalTextColor", Lit("#333")),
        ("labelBoxBorderColor", Lit("#326932")),
        ("noteBkgColor", Lit("#fff5ad")),
        ("activationBorderColor", Lit("#666")),
        ("activationBkgColor", Lit("#f4f4f4")),
        ("sequenceNumberColor", Lit("white")),
        ("sectionBkgColor", Lit("#6eaa49")),
        ("altSectionBkgColor", Lit("white")),
        ("sectionBkgColor2", Lit("#6eaa49")),
        ("excludeBkgColor", Lit("#eeeeee")),
        ("taskBkgColor", Lit("#487e3a")),
        ("taskTextLightColor", Lit("white")),
        ("taskTextDarkColor", Lit("black")),
        TASK_TEXT_CLICKABLE,
        ("gridColor", Lit("lightgrey")),
        ("doneTaskBkgColor", Lit("lightgrey")),
        ("doneTaskBorderColor", Lit("grey")),
        ("critBorderColor", Lit("#ff8888")),
        ("critBkgColor", Lit("red")),
        ("todayLineColor", Lit("red")),
        ("vertLineColor", Lit("#00BFFF")),
        NOTE_FONT_WEIGHT,
        ("errorBkgColor", Lit("#552222")),
        ("errorTextColor", Lit("#552222")),
        ("useGradient", Lit("true")),
        ("gradientStart", Var("primaryBorderColor")),
        ("gradientStop", Var("secondaryBorderColor")),
        (
            "dropShadow",
            Lit("drop-shadow( 1px 2px 2px rgba(185,185,185,0.5))"),
        ),
    ],
    update: &[
        ("actorBorder", Lighten("mainBkg", -20.0)),
        ("actorBkg", Var("mainBkg")),
        ("labelBoxBkgColor", Var("actorBkg")),
        ("labelTextColor", Var("actorTextColor")),
        ("loopTextColor", Var("actorTextColor")),
        ("noteBorderColor", Var("border2")),
        ("noteTextColor", Var("actorTextColor")),
        ("actorLineColor", Var("actorBorder")),
        ("nodeBorder", Var("border1")),
        ("clusterBkg", Var("secondBkg")),
        ("clusterBorder", Var("border2")),
        ("taskBorderColor", Var("border1")),
        ("taskTextColor", Var("taskTextLightColor")),
        ("taskTextOutsideColor", Var("taskTextDarkColor")),
        ("activeTaskBorderColor", Var("taskBorderColor")),
        ("activeTaskBkgColor", Var("mainBkg")),
        ("venn1", Adjust("primaryColor", 0.0, -30.0)),
        ("venn2", Adjust("secondaryColor", 0.0, -30.0)),
        ("venn3", Adjust("tertiaryColor", 0.0, -30.0)),
        ("venn4", Adjust("primaryColor", 60.0, -30.0)),
        ("venn5", Adjust("primaryColor", -60.0, -30.0)),
        ("venn6", Adjust("secondaryColor", 60.0, -30.0)),
        ("venn7", Adjust("primaryColor", 120.0, -30.0)),
        ("venn8", Adjust("secondaryColor", 120.0, -30.0)),
        ("vennTitleTextColor", Var("titleColor")),
        ("vennSetTextColor", Var("textColor")),
    ],
};

static NEUTRAL: ThemeClass = ThemeClass {
    keep_set: false,
    init: &[
        ("primaryColor", Lit("#eee")),
        ("contrast", Lit("#707070")),
        ("secondaryColor", Lighten("contrast", 55.0)),
        ("background", Lit("#ffffff")),
        ("tertiaryColor", Adjust("primaryColor", -160.0, 0.0)),
        ("primaryBorderColor", Border("primaryColor")),
        ("secondaryBorderColor", Border("secondaryColor")),
        ("tertiaryBorderColor", Border("tertiaryColor")),
        ("primaryTextColor", Invert("primaryColor")),
        ("secondaryTextColor", Invert("secondaryColor")),
        ("tertiaryTextColor", Invert("tertiaryColor")),
        ("textColor", Invert("background")),
        ("mainBkg", Lit("#eee")),
        ("lineColor", Lit("#666")),
        ("border1", Lit("#999")),
        ("text", Lit("#333")),
        ("critical", Lit("#d42")),
        ("done", Lit("#bbb")),
        ("arrowheadColor", Lit("#333333")),
        FONT_FAMILY,
        FONT_SIZE,
        STROKE_WIDTH,
        ("edgeLabelBackground", Lit("white")),
        ("activationBorderColor", Lit("#666")),
        ("activationBkgColor", Lit("#f4f4f4")),
        ("sequenceNumberColor", Lit("white")),
        ("altSectionBkgColor", Lit("white")),
        ("excludeBkgColor", Lit("#eeeeee")),
        ("taskTextLightColor", Lit("white")),
        TASK_TEXT_CLICKABLE,
        NOTE_FONT_WEIGHT,
        ("errorBkgColor", Lit("#552222")),
        ("errorTextColor", Lit("#552222")),
        ("useGradient", Lit("true")),
        ("gradientStart", Var("primaryBorderColor")),
        ("gradientStop", Var("secondaryBorderColor")),
        DROP_SHADOW,
    ],
    update: &[
        ("secondBkg", Lighten("contrast", 55.0)),
        ("border2", Var("contrast")),
        ("actorBorder", Lighten("border1", 23.0)),
        ("actorBkg", Var("mainBkg")),
        ("actorTextColor", Var("text")),
        ("actorLineColor", Var("actorBorder")),
        ("signalColor", Var("text")),
        ("signalTextColor", Var("text")),
        ("labelBoxBkgColor", Var("actorBkg")),
        ("labelBoxBorderColor", Var("actorBorder")),
        ("labelTextColor", Var("text")),
        ("loopTextColor", Var("text")),
        ("noteBorderColor", Lit("#999")),
        ("noteBkgColor", Lit("#666")),
        ("noteTextColor", Lit("#fff")),
        ("nodeBorder", Var("border1")),
        ("clusterBkg", Var("secondBkg")),
        ("clusterBorder", Var("border2")),
        ("titleColor", Var("text")),
        ("sectionBkgColor", Lighten("contrast", 30.0)),
        ("sectionBkgColor2", Lighten("contrast", 30.0)),
        ("taskBorderColor", Lighten("contrast", -10.0)),
        ("taskBkgColor", Var("contrast")),
        ("taskTextColor", Var("taskTextLightColor")),
        ("taskTextDarkColor", Var("text")),
        ("taskTextOutsideColor", Var("taskTextDarkColor")),
        ("activeTaskBorderColor", Var("taskBorderColor")),
        ("activeTaskBkgColor", Var("mainBkg")),
        ("gridColor", Lighten("border1", 30.0)),
        ("doneTaskBkgColor", Var("done")),
        ("doneTaskBorderColor", Var("lineColor")),
        ("critBkgColor", Var("critical")),
        ("critBorderColor", Lighten("critBkgColor", -10.0)),
        ("todayLineColor", Var("critBkgColor")),
        ("vertLineColor", Var("critBkgColor")),
        ("cScale0", Or("cScale0", &Lit("#555"))),
        ("cScale1", Or("cScale1", &Lit("#F4F4F4"))),
        ("cScale2", Or("cScale2", &Lit("#555"))),
        ("cScale3", Or("cScale3", &Lit("#BBB"))),
        ("cScale4", Or("cScale4", &Lit("#777"))),
        ("cScale5", Or("cScale5", &Lit("#999"))),
        ("cScale6", Or("cScale6", &Lit("#DDD"))),
        ("cScale7", Or("cScale7", &Lit("#FFF"))),
        ("venn1", Var("cScale0")),
        ("venn2", Var("cScale1")),
        ("venn3", Var("cScale2")),
        ("venn4", Var("cScale3")),
        ("venn5", Var("cScale4")),
        ("venn6", Var("cScale5")),
        ("venn7", Var("cScale6")),
        ("venn8", Var("cScale7")),
        ("vennTitleTextColor", Var("titleColor")),
        ("vennSetTextColor", Var("textColor")),
    ],
};

/// The `wardley` object, which every theme's `updateColors()` fills in the same
/// way, but for the dark one's fills and evolution colour.
const WARDLEY: [Assign; 12] = [
    ("backgroundColor", Var("background")),
    ("axisColor", Var("lineColor")),
    ("axisTextColor", Var("primaryTextColor")),
    ("gridColor", Var("gridColor")),
    ("componentFill", Var("background")),
    ("componentStroke", Var("lineColor")),
    ("componentLabelColor", Var("primaryTextColor")),
    ("linkStroke", Var("lineColor")),
    ("evolutionStroke", Var("wardleyEvolutionColor")),
    ("annotationStroke", Var("lineColor")),
    ("annotationTextColor", Var("primaryTextColor")),
    ("annotationFill", Var("background")),
];

/// The colours of an event model's boxes: in the dark theme they are the second
/// value, lightened by the number after it.
const EVENT_MODELING: [(&str, &str, &str, f64); 10] = [
    ("emUiFill", "white", "#2d2d2d", 0.0),
    ("emUiStroke", "#dbdada", "#555", 0.0),
    ("emProcessorFill", "#edb3f6", "#5a3d5c", 10.0),
    ("emProcessorStroke", "#b88cbf", "#8a6d8c", 0.0),
    ("emReadModelFill", "#d3f1a2", "#3d5a2d", 10.0),
    ("emReadModelStroke", "#a3b732", "#6d8c5c", 0.0),
    ("emCommandFill", "#bcd6fe", "#2d3d5a", 10.0),
    ("emCommandStroke", "#679ac3", "#5c6d8c", 0.0),
    ("emEventFill", "#ffb778", "#5a452d", 10.0),
    ("emEventStroke", "#c19a0f", "#8c755c", 0.0),
];

/// Whether JavaScript would take a configuration value as true.
fn truthy(v: &str) -> bool {
    !matches!(v, "" | "false" | "0" | "null")
}

/// The theme variables a diagram is drawn with: its theme's, with the
/// configuration's `themeVariables` applied.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeVariables {
    vars: HashMap<String, String>,
}

impl ThemeVariables {
    /// The variables of `theme` with `overrides` (`themeVariables` entries).
    ///
    /// `named` says whether the diagram's own configuration names the theme.
    /// Only then does mermaid compute the theme from the overrides; without a
    /// `theme` it lays them over the finished default theme, so that
    /// `primaryColor` alone, say, changes nothing that was derived from it.
    pub fn new(theme: Theme, named: bool, overrides: &[(String, String)]) -> ThemeVariables {
        let class = match theme {
            Theme::Default => &DEFAULT,
            Theme::Base => &BASE,
            Theme::Dark => &DARK,
            Theme::Forest => &FOREST,
            Theme::Neutral => &NEUTRAL,
        };
        let mut t = ThemeVariables::default();
        for (name, value) in class.init {
            t.assign(name, *value);
        }
        if theme == Theme::Default {
            // This one's constructor ends with an `updateColors()` of its own,
            // so what that only fills in is there before the overrides are.
            t.update_colors(theme, class);
        }
        if named {
            t.vars.extend(overrides.iter().cloned());
        }
        t.update_colors(theme, class);
        // Overrides replace the computed `wardley` object where the theme was
        // computed from them, and are merged into it otherwise.
        let is_wardley = |name: &str| name.starts_with("wardley.");
        if named && overrides.iter().any(|(name, _)| is_wardley(name)) {
            t.vars.retain(|name, _| !is_wardley(name));
        }
        t.vars.extend(overrides.iter().cloned());
        t
    }

    fn update_colors(&mut self, theme: Theme, class: &ThemeClass) {
        for (name, value) in class.update {
            if !(class.keep_set && truthy(self.get(name))) {
                self.assign(name, *value);
            }
        }
        self.fill_in_wardley(theme);
        self.fill_in_event_modeling(theme);
    }

    /// Compute the variables of the `wardley` object that are not set, as
    /// `wardley.axisColor`, …
    fn fill_in_wardley(&mut self, theme: Theme) {
        let dark = theme == Theme::Dark;
        let evolution = Lit(if dark { "#ff6b6b" } else { "#dc3545" });
        if !truthy(self.get("wardleyEvolutionColor")) {
            self.assign("wardleyEvolutionColor", evolution);
        }
        for (name, value) in WARDLEY {
            let value = match name {
                "componentFill" | "annotationFill" if dark => Var("mainBkg"),
                _ => value,
            };
            let name = format!("wardley.{name}");
            if !truthy(self.get(&name)) {
                self.assign(&name, value);
            }
        }
    }

    /// Compute the `em…` variables that are not set, which every theme's
    /// `updateColors()` fills in the same way but for the dark one.
    fn fill_in_event_modeling(&mut self, theme: Theme) {
        let dark = theme == Theme::Dark;
        for (name, light, dark_value, lighter) in EVENT_MODELING {
            if truthy(self.get(name)) {
                continue;
            }
            let value = match (dark, lighter) {
                (true, 0.0) => dark_value.to_string(),
                (true, by) => lighten(dark_value, by),
                (false, _) => light.to_string(),
            };
            self.vars.insert(name.to_string(), value);
        }
        for (name, light, lighter) in [
            ("emSwimlaneBackgroundOdd", "rgb(250,250,250)", 5.0),
            ("emSwimlaneBackgroundStroke", "rgb(240,240,240)", 12.0),
        ] {
            if !truthy(self.get(name)) {
                let value = if dark {
                    Lighten("background", lighter)
                } else {
                    Lit(light)
                };
                self.assign(name, value);
            }
        }
        for name in ["emArrowhead", "emRelationStroke"] {
            if !truthy(self.get(name)) {
                self.assign(name, Var("lineColor"));
            }
        }
    }

    /// A variable's value, unless nothing sets it.
    pub(crate) fn find(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str)
    }

    /// A variable's value, empty when the theme does not set it.
    pub fn get(&self, name: &str) -> &str {
        self.vars.get(name).map_or("", String::as_str)
    }

    fn assign(&mut self, name: &str, value: Value) {
        let v = self.eval(value);
        self.vars.insert(name.to_string(), v);
    }

    fn eval(&self, value: Value) -> String {
        let dark = truthy(self.get("darkMode"));
        match value {
            Lit(v) => v.to_string(),
            Var(n) => self.get(n).to_string(),
            Lighten(n, amount) => lighten(self.get(n), amount),
            Invert(n) => invert(self.get(n)),
            Adjust(n, h, l) => adjust(self.get(n), h, 0.0, l),
            Border(n) => adjust(self.get(n), 0.0, -40.0, if dark { 10.0 } else { -10.0 }),
            IfDark(a, b) => self.eval(if dark { *a } else { *b }),
            Or(n, _) if truthy(self.get(n)) => self.get(n).to_string(),
            Or(_, v) => self.eval(*v),
        }
    }

    /// The colours the flowchart renderer writes onto elements.
    pub(crate) fn palette(&self) -> Palette<'_> {
        Palette {
            node_bkg: self.get("mainBkg"),
            node_border: self.get("nodeBorder"),
            cluster_bkg: self.get("clusterBkg"),
            cluster_border: self.get("clusterBorder"),
            line_color: self.get("lineColor"),
            line_color_css: self.get("lineColor"),
            text_color: self.get("textColor"),
            edge_label_bg: self.get("edgeLabelBackground"),
            gradient_stops: truthy(self.get("useGradient"))
                .then(|| (self.get("gradientStart"), self.get("gradientStop"))),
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

    /// One of mermaid's stylesheets with its `${variable}` placeholders
    /// filled in, escaped for the `<style>` element they go into. A declaration
    /// whose value comes out empty is left out, as mermaid's CSS preprocessor
    /// does.
    pub(crate) fn stylesheet(&self, template: &str) -> String {
        let mut out = String::with_capacity(template.len() + 1024);
        let mut rest = template.trim_end();
        while let Some(i) = rest.find("${") {
            out.push_str(&rest[..i]);
            let end = rest[i..].find('}').map_or(rest.len(), |e| i + e);
            let name = &rest[i + 2..end];
            rest = rest.get(end + 1..).unwrap_or("");
            let value = match name {
                "edgeLabelBackgroundFaded" => fade(self.get("edgeLabelBackground"), 0.5),
                "labelColor" if truthy(self.get("nodeTextColor")) => {
                    self.get("nodeTextColor").to_string()
                }
                "labelColor" => self.get("textColor").to_string(),
                // The configuration's own `fontFamily`, not the theme's.
                "rootFontFamily" if self.get(name).is_empty() => {
                    r#""trebuchet ms",verdana,arial,sans-serif"#.into()
                }
                // The `neo` look's stroke.
                "neoStroke" if truthy(self.get("useGradient")) => "url(#my-svg-gradient)".into(),
                "neoStroke" => self.get("nodeBorder").to_string(),
                _ => tighten_commas(self.get(name)),
            };
            if value.is_empty() {
                let start = out.rfind(['{', ';']).map_or(0, |p| p + 1);
                out.truncate(start);
                let skip = rest.find(['}', ';']).unwrap_or(rest.len());
                rest = rest[skip..].strip_prefix(';').unwrap_or(&rest[skip..]);
            } else {
                // As the browser serializes text (quotes stay as they are).
                let value = value.replace('&', "&amp;");
                out.push_str(&value.replace('<', "&lt;").replace('>', "&gt;"));
            }
        }
        out.push_str(rest);
        out
    }
}

/// `a, b(c, d)` as mermaid's CSS preprocessor writes it: `a,b(c, d)`.
fn tighten_commas(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut depth = 0;
    let mut after_comma = false;
    for c in v.trim().chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ' ' if after_comma && depth == 0 => continue,
            _ => {}
        }
        after_comma = c == ',';
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variable of every theme, for several sets of overrides, against
    /// the values mermaid 11.15.0's own `getThemeVariables` returns.
    #[test]
    fn computes_the_variables_mermaid_does() {
        let mut vars = ThemeVariables::default();
        let mut case = "";
        let mut checked = 0;
        for line in include_str!("../resources/theme/expected-variables.tsv").lines() {
            if line.starts_with("# ") {
                continue;
            }
            if let Some(header) = line.strip_prefix('[') {
                let (name, sets) = header.split_once(']').unwrap();
                let theme = crate::parser::theme_from_str(name).unwrap();
                let overrides: Vec<(String, String)> = sets
                    .split(';')
                    .filter_map(|p| p.trim().split_once('='))
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                vars = ThemeVariables::new(theme, true, &overrides);
                case = line;
                continue;
            }
            let (name, want) = line.split_once('\t').unwrap();
            assert_eq!(vars.get(name), want, "{name} in {case}");
            checked += 1;
        }
        assert!(checked > 1000);
    }

    /// The whole flowchart and sequence stylesheets, for a dark set of
    /// overrides, against the oracle's. (Gantt's are checked per theme in
    /// `render/gantt.rs`; the comparison harness ignores `<style>`.)
    #[test]
    fn stylesheets_are_mermaids() {
        let overrides = [
            ("darkMode", "true"),
            ("background", "#222222"),
            ("primaryColor", "#224466"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()));
        for (template, want) in [
            (
                include_str!("../resources/flowchart/style.css"),
                include_str!("../resources/flowchart/base-dark.css"),
            ),
            (
                include_str!("../resources/sequence/style.css"),
                include_str!("../resources/sequence/base-dark.css"),
            ),
        ] {
            let vars = ThemeVariables::new(Theme::Base, true, &overrides);
            assert_eq!(vars.stylesheet(template), want.trim_end());
        }
    }

    #[test]
    fn agrees_with_the_static_palettes() {
        for theme in [
            Theme::Default,
            Theme::Base,
            Theme::Dark,
            Theme::Forest,
            Theme::Neutral,
        ] {
            let vars = ThemeVariables::new(theme, false, &[]);
            let (got, want) = (vars.palette(), theme.palette());
            assert_eq!(got.node_bkg, want.node_bkg);
            assert_eq!(got.node_border, want.node_border);
            assert_eq!(got.cluster_bkg, want.cluster_bkg);
            assert_eq!(got.cluster_border, want.cluster_border);
            assert_eq!(got.line_color, want.line_color);
            assert_eq!(got.text_color, want.text_color);
            assert_eq!(got.gradient_stops, want.gradient_stops);
        }
    }

    #[test]
    fn derives_only_for_a_named_theme() {
        let set = [("primaryColor".to_string(), "#ffcccc".to_string())];
        let named = ThemeVariables::new(Theme::Base, true, &set);
        assert_eq!(named.get("mainBkg"), "#ffcccc");
        let unnamed = ThemeVariables::new(Theme::Default, false, &set);
        assert_eq!(unnamed.get("primaryColor"), "#ffcccc");
        assert_eq!(unnamed.get("mainBkg"), "#ECECFF");
    }

    #[test]
    fn drops_declarations_without_a_value() {
        let set = [("fontFamily".to_string(), String::new())];
        let t = ThemeVariables::new(Theme::Default, true, &set);
        assert_eq!(
            t.stylesheet(
                "a{font-family:${fontFamily};fill:${textColor};}b{fill:${nope}!important;}"
            ),
            "a{fill:#333;}b{}"
        );
    }
}
