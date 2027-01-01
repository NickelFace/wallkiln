// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! cast.rs — shaders written the way Wallpaper Engine takes them, in strict GLSL.
//!
//! On Windows it makes HLSL of the shaders of scenes, so they get away with what HLSL allows: a vector goes into a
//! smaller one, a fraction into a whole number or a condition, `%` works on fractions, `max(0, colour)` and
//! `mix(0.0, colour, 0.5)` take numbers for vectors, a number has `.xxx`, and words that GLSL keeps for itself are
//! names. A strict compiler refuses all of that. [`strict`] reads such a shader, works out what type everything in it
//! is, and writes it again with every conversion spelled out.
//!
//! It is the last resort, for shaders that do not compile as they are: what it does not understand is an error, and
//! the shader stays as it was. Macros are put in and conditions are worked out on the way, as types can not be told
//! without that.

use anyhow::{bail, ensure, Context, Result};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What a shader in the strict form needs of its own.
const HELPERS: &str = "#version 130
float we_rest(float a, float b) { return a - b * trunc(a / b); }
vec2 we_rest(vec2 a, vec2 b) { return a - b * trunc(a / b); }
vec3 we_rest(vec3 a, vec3 b) { return a - b * trunc(a / b); }
vec4 we_rest(vec4 a, vec4 b) { return a - b * trunc(a / b); }
mat3 we_inverse(mat3 m) {
    vec3 a = cross(m[1], m[2]), b = cross(m[2], m[0]), c = cross(m[0], m[1]);
    return transpose(mat3(a, b, c)) / dot(m[0], a);
}
";

/// Names GLSL 1.30 keeps for itself, which shaders use all the same.
const RESERVED: [&str; 45] = [
    "active",
    "asm",
    "cast",
    "class",
    "common",
    "double",
    "enum",
    "extern",
    "external",
    "filter",
    "fixed",
    "fvec2",
    "fvec3",
    "fvec4",
    "goto",
    "half",
    "hvec2",
    "hvec3",
    "hvec4",
    "inline",
    "input",
    "interface",
    "long",
    "namespace",
    "noinline",
    "output",
    "packed",
    "partition",
    "patch",
    "precise",
    "public",
    "resource",
    "row_major",
    "sample",
    "short",
    "sizeof",
    "subroutine",
    "superp",
    "template",
    "this",
    "typedef",
    "union",
    "unsigned",
    "using",
    "volatile",
];

/// Words before a declaration that say nothing about its type.
const QUALIFIERS: [&str; 15] = [
    "const",
    "uniform",
    "varying",
    "attribute",
    "in",
    "out",
    "inout",
    "flat",
    "smooth",
    "centroid",
    "invariant",
    "lowp",
    "mediump",
    "highp",
    "static",
];

// ── Words, macros and conditions ─────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Word {
    Name(Rc<str>),
    Number(Rc<str>),
    Mark(&'static str),
}

const MARKS: [&str; 46] = [
    "<<=", ">>=", "##", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "^^", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "(", ")", "[", "]", "{", "}", ".", ",", ";", ":", "?", "=", "+", "-", "*", "/", "%", "<", ">", "!", "~", "&", "|", "^",
];

fn words(line: &str) -> Result<Vec<Word>> {
    let mut out = Vec::new();
    let mut rest = line.trim_start();
    while let Some(c) = rest.chars().next() {
        let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let digit = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
        if digit(rest) || c == '.' && digit(&rest[1..]) {
            let hex = rest.starts_with("0x") || rest.starts_with("0X");
            let mut before = ' ';
            let end = rest.find(|c: char| {
                let sign = matches!(c, '+' | '-') && matches!(before, 'e' | 'E') && !hex;
                before = c;
                !(in_name(c) || c == '.' || sign)
            });
            let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
            // Half numbers are written `0.5h` in HLSL.
            out.push(Word::Number(number.trim_end_matches(['h', 'H']).into()));
            rest = after.trim_start();
        } else if in_name(c) {
            let end = rest.find(|c| !in_name(c)).unwrap_or(rest.len());
            out.push(Word::Name(rest[..end].into()));
            rest = rest[end..].trim_start();
        } else if let Some(mark) = MARKS.iter().find(|m| rest.starts_with(**m)) {
            out.push(Word::Mark(mark));
            rest = rest[mark.len()..].trim_start();
        } else if c == '#' || c == '\\' || c == '"' || c == '@' || c == '$' || c == '\'' || !c.is_ascii() {
            // Nothing a shader could mean; compilers of others pass over some of it.
            rest = rest[c.len_utf8()..].trim_start();
        } else {
            bail!("unexpected {c:?}");
        }
    }
    Ok(out)
}

#[derive(Clone)]
struct Macro {
    /// Of one that takes something.
    takes: Option<Vec<Rc<str>>>,
    gives: Vec<Word>,
}

type Macros = HashMap<Rc<str>, Macro>;

/// The source without comments, its lines joined where they go on.
fn uncommented(src: &str) -> String {
    let src = src.replace("\\\r\n", "").replace("\\\n", "");
    let mut out = String::with_capacity(src.len());
    let mut rest = src.as_str();
    while let Some(at) = rest.find('/') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("//") {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
        } else if rest.starts_with("/*") {
            let end = rest.find("*/").map_or(rest.len(), |e| e + 2);
            out.extend(rest[..end].chars().filter(|c| *c == '\n'));
            out.push(' ');
            rest = &rest[end..];
        } else {
            out.push('/');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Macros put in. `busy` are those being put in already.
fn expanded(words: &[Word], macros: &Macros, busy: &mut Vec<Rc<str>>, out: &mut Vec<Word>) -> Result<()> {
    ensure!(out.len() < 400_000 && busy.len() < 200, "macros without end");
    let mut i = 0;
    while let Some(word) = words.get(i) {
        i += 1;
        let Word::Name(name) = word else {
            out.push(word.clone());
            continue;
        };
        let Some(m) = macros.get(name).filter(|_| !busy.contains(name)) else {
            out.push(word.clone());
            continue;
        };
        let mut body = m.gives.clone();
        if let Some(takes) = &m.takes {
            if words.get(i) != Some(&Word::Mark("(")) {
                out.push(word.clone());
                continue;
            }
            let (given, after) = arguments(words, i + 1)?;
            i = after;
            let mut full = Vec::new();
            for a in &given {
                let mut one = Vec::new();
                expanded(a, macros, busy, &mut one)?;
                full.push(one);
            }
            let pasted = |n: usize| matches!(body.get(n), Some(Word::Mark("##")));
            let mut new = Vec::new();
            for (n, w) in body.iter().enumerate() {
                match takes.iter().position(|t| matches!(w, Word::Name(name) if name == t)) {
                    Some(at) if pasted(n + 1) || n > 0 && pasted(n - 1) => new.extend(given.get(at).cloned().unwrap_or_default()),
                    Some(at) => new.extend(full.get(at).cloned().unwrap_or_default()),
                    None => new.push(w.clone()),
                }
            }
            body = new;
        }
        while let Some(at) = body.iter().position(|w| *w == Word::Mark("##")) {
            let text = |w: Option<&Word>| match w {
                Some(Word::Name(t) | Word::Number(t)) => t.to_string(),
                _ => String::new(),
            };
            let one = text(at.checked_sub(1).and_then(|b| body.get(b))) + &text(body.get(at + 1));
            body.splice(at.saturating_sub(1)..(at + 2).min(body.len()), self::words(&one)?);
        }
        // What comes out may be the name of a macro whose arguments follow here.
        let takes_more = body.last().is_some_and(|w| matches!(w, Word::Name(n) if macros.get(n).is_some_and(|m| m.takes.is_some())));
        if takes_more && words.get(i) == Some(&Word::Mark("(")) {
            let (_, after) = arguments(words, i + 1)?;
            body.extend_from_slice(&words[i..after]);
            i = after;
        }
        busy.push(name.clone());
        expanded(&body, macros, busy, out)?;
        busy.pop();
    }
    Ok(())
}

/// What stands between brackets, from the first word after the opening one, and where it goes on.
fn arguments(words: &[Word], from: usize) -> Result<(Vec<Vec<Word>>, usize)> {
    let mut given = vec![Vec::new()];
    let mut deep = 0;
    for (i, w) in words.iter().enumerate().skip(from) {
        match w {
            Word::Mark(")") if deep == 0 => return Ok((given, i + 1)),
            Word::Mark(",") if deep == 0 => given.push(Vec::new()),
            _ => {
                deep += matches!(w, Word::Mark("(" | "[" | "{")) as i32 - matches!(w, Word::Mark(")" | "]" | "}")) as i32;
                given.last_mut().context("no arguments")?.push(w.clone());
            }
        }
    }
    bail!("a bracket is not closed")
}

/// The value of the condition of an `#if`. Names that are not defined are 0, and fractions may take part.
fn condition(words: &[Word], macros: &Macros) -> Result<f64> {
    let mut plain = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        i += 1;
        if *w != Word::Name("defined".into()) {
            plain.push(w.clone());
            continue;
        }
        let bracket = words.get(i) == Some(&Word::Mark("("));
        let Some(Word::Name(name)) = words.get(i + bracket as usize) else { bail!("defined what?") };
        plain.push(Word::Number(if macros.contains_key(name) { "1".into() } else { "0".into() }));
        i += 1 + 2 * bracket as usize;
    }
    let mut full = Vec::new();
    expanded(&plain, macros, &mut Vec::new(), &mut full)?;
    let mut at = 0;
    // What follows a whole condition is passed over.
    weighed(&full, &mut at, 0)
}

const WEIGHTS: [&[&str]; 10] =
    [&["||"], &["&&"], &["|"], &["^"], &["&"], &["==", "!="], &["<", ">", "<=", ">="], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];

fn weighed(words: &[Word], at: &mut usize, level: usize) -> Result<f64> {
    let Some(marks) = WEIGHTS.get(level) else {
        let word = words.get(*at).context("a condition without an end")?;
        *at += 1;
        return Ok(match word {
            Word::Mark("!") => (weighed(words, at, level)? == 0.0) as u8 as f64,
            Word::Mark("-") => -weighed(words, at, level)?,
            Word::Mark("+") => weighed(words, at, level)?,
            Word::Mark("(") => {
                let v = weighed(words, at, 0)?;
                ensure!(words.get(*at) == Some(&Word::Mark(")")), "a bracket is not closed");
                *at += 1;
                v
            }
            Word::Number(n) => n.trim_end_matches(['f', 'F', 'u', 'U']).parse().unwrap_or(0.0),
            Word::Name(n) => (&**n == "true") as u8 as f64,
            Word::Mark(m) => bail!("unexpected {m} in a condition"),
        });
    };
    let mut a = weighed(words, at, level + 1)?;
    while let Some(Word::Mark(mark)) = words.get(*at).filter(|w| matches!(w, Word::Mark(m) if marks.contains(m))) {
        *at += 1;
        let b = weighed(words, at, level + 1)?;
        let (i, j) = (a as i64, b as i64);
        let is = |v: bool| v as u8 as f64;
        a = match *mark {
            "||" => is(a != 0.0 || b != 0.0),
            "&&" => is(a != 0.0 && b != 0.0),
            "|" => (i | j) as f64,
            "^" => (i ^ j) as f64,
            "&" => (i & j) as f64,
            "==" => is(a == b),
            "!=" => is(a != b),
            "<" => is(a < b),
            ">" => is(a > b),
            "<=" => is(a <= b),
            ">=" => is(a >= b),
            "<<" => i.wrapping_shl(j as u32) as f64,
            ">>" => i.wrapping_shr(j as u32) as f64,
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" if b == 0.0 => 0.0,
            "/" => a / b,
            _ if b == 0.0 => 0.0,
            _ => a % b,
        };
    }
    Ok(a)
}

/// The words of a shader with its macros put in, without what its conditions leave out.
fn prepared(src: &str) -> Result<Vec<Word>> {
    /// A part between `#if` and `#endif`.
    struct Part {
        on: bool,
        /// One of its branches was taken.
        taken: bool,
    }
    let src = uncommented(src);
    let mut macros = Macros::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut out = Vec::new();
    // Macros may take what stands on several lines, so text is put together up to the next directive.
    let mut text: Vec<Word> = Vec::new();
    for line in src.lines() {
        let on = parts.iter().all(|p| p.on);
        let Some(asks) = line.trim_start().strip_prefix('#').map(str::trim_start) else {
            if on {
                text.extend(words(line)?);
            }
            continue;
        };
        expanded(&std::mem::take(&mut text), &macros, &mut Vec::new(), &mut out)?;
        let (name, rest) = asks.split_at(asks.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(asks.len()));
        let first = || rest.trim_start().split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("");
        match name {
            "if" | "ifdef" | "ifndef" => {
                let holds = on
                    && match name {
                        "if" => condition(&words(rest)?, &macros)? != 0.0,
                        _ => macros.contains_key(first()) == (name == "ifdef"),
                    };
                parts.push(Part { on: holds, taken: holds || !on });
            }
            "elif" | "else" => {
                let Some(taken) = parts.last().map(|p| p.taken) else { continue };
                let holds = !taken && (name == "else" || condition(&words(rest)?, &macros)? != 0.0);
                if let Some(p) = parts.last_mut() {
                    *p = Part { on: holds, taken: taken || holds };
                }
            }
            "endif" => {
                parts.pop();
            }
            "define" if on => {
                let name = first();
                let after = &rest.trim_start()[name.len()..];
                let takes = after.starts_with('(').then(|| after[1..].split_once(')')).flatten();
                let (takes, gives) = match takes {
                    Some((takes, gives)) => {
                        (Some(takes.split(',').map(|t| t.trim().into()).filter(|t: &Rc<str>| !t.is_empty()).collect()), gives)
                    }
                    None => (None, after),
                };
                macros.insert(name.into(), Macro { takes, gives: words(gives)? });
            }
            "undef" if on => {
                macros.remove(first());
            }
            _ => {}
        }
    }
    expanded(&text, &macros, &mut Vec::new(), &mut out)?;
    Ok(out)
}

// ── Types ────────────────────────────────────────────────────────────────────

/// The kinds of numbers, the wider ones last.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Kind {
    Bool,
    Int,
    Uint,
    Float,
}

#[derive(Clone, Debug, PartialEq)]
enum Type {
    Void,
    /// One number, or a vector of so many.
    Of(Kind, usize),
    /// A matrix of so many columns and rows.
    Matrix(usize, usize),
    Array(Box<Type>),
    /// A structure or a sampler.
    Named(Rc<str>),
    /// Not known: such a thing is left as it is.
    Unknown,
}

const FLOAT: Type = Type::Of(Kind::Float, 1);
const INT: Type = Type::Of(Kind::Int, 1);
const BOOL: Type = Type::Of(Kind::Bool, 1);

impl Type {
    fn named(name: &str) -> Option<Type> {
        use Kind::*;
        let size = |rest: &str| rest.parse::<usize>().ok().filter(|n| (2..=4).contains(n));
        Some(match name {
            "void" => Type::Void,
            "bool" => BOOL,
            "int" => INT,
            "uint" => Type::Of(Uint, 1),
            "float" => FLOAT,
            _ if name.starts_with("sampler") || name.starts_with("isampler") || name.starts_with("usampler") => Type::Named(name.into()),
            _ => {
                let vector =
                    [("vec", Float), ("ivec", Int), ("uvec", Uint), ("bvec", Bool), ("float", Float), ("int", Int), ("bool", Bool)];
                if let Some(t) = vector.iter().find_map(|(p, k)| Some(Type::Of(*k, size(name.strip_prefix(p)?)?))) {
                    return Some(t);
                }
                let sides = name.strip_prefix("mat").or_else(|| name.strip_prefix("float"))?;
                match sides.split_once('x') {
                    Some((c, r)) => Type::Matrix(size(c)?, size(r)?),
                    None => Type::Matrix(size(sides)?, size(sides)?),
                }
            }
        })
    }

    fn text(&self) -> String {
        match self {
            Type::Void => "void".into(),
            Type::Of(k, 1) => ["bool", "int", "uint", "float"][*k as usize].into(),
            Type::Of(k, n) => format!("{}{n}", ["bvec", "ivec", "uvec", "vec"][*k as usize]),
            Type::Matrix(c, r) if c == r => format!("mat{c}"),
            Type::Matrix(c, r) => format!("mat{c}x{r}"),
            Type::Array(t) => t.text(),
            Type::Named(n) => n.to_string(),
            Type::Unknown => String::new(),
        }
    }

    fn kind(&self) -> Option<Kind> {
        if let Type::Of(k, _) = self {
            Some(*k)
        } else {
            None
        }
    }

    fn size(&self) -> Option<usize> {
        if let Type::Of(_, n) = self {
            Some(*n)
        } else {
            None
        }
    }
}

/// An expression as it is written in the strict form.
#[derive(Clone, Debug)]
struct Said {
    text: String,
    of: Type,
    /// Made of numbers and constants alone.
    fixed: bool,
}

impl Said {
    fn new(text: impl Into<String>, of: Type, fixed: bool) -> Said {
        Said { text: text.into(), of, fixed }
    }

    /// The same as another type: cut to size, or the same number everywhere.
    fn to(self, want: &Type) -> Said {
        let text = match (&self.of, want) {
            (a, b) if a == b => return self,
            (Type::Of(_, 2..), Type::Of(_, n)) if self.of.size() < Some(*n) => {
                let rest = ", 0".repeat(n - self.of.size().unwrap_or(0));
                format!("{}({}{rest})", want.text(), self.text)
            }
            (Type::Of(..), Type::Of(..)) | (Type::Matrix(..), Type::Matrix(..)) => format!("{}({})", want.text(), self.text),
            _ => return self,
        };
        Said { text, of: want.clone(), fixed: self.fixed }
    }

    fn into_kind(self, kind: Kind) -> Said {
        match self.of {
            Type::Of(_, n) => self.to(&Type::Of(kind, n)),
            _ => self,
        }
    }

    /// As the condition of something.
    fn holds(self) -> Said {
        match self.of {
            Type::Of(_, 1) => self.to(&BOOL),
            Type::Of(_, n) => Said::new(format!("all({})", self.to(&Type::Of(Kind::Bool, n)).text), BOOL, false),
            _ => self,
        }
    }
}

/// The type two numbers or vectors get when something is done with both: the wider kind, the size of the smaller
/// vector. `None` when one is neither.
fn common<'a>(all: impl IntoIterator<Item = &'a Type>) -> Option<(Kind, usize)> {
    let mut out: Option<(Kind, usize)> = None;
    for t in all {
        let Type::Of(k, n) = t else { return None };
        out = Some(match out {
            None => (*k, *n),
            Some((kind, size)) => (if *k > kind { *k } else { kind }, if size == 1 || *n == 1 { size.max(*n) } else { size.min(*n) }),
        });
    }
    out
}

// ── The shader ───────────────────────────────────────────────────────────────

struct Function {
    gives: Type,
    /// With whether it gives something back through it.
    takes: Vec<(Type, bool)>,
}

struct Variable {
    of: Type,
    fixed: bool,
}

struct Reader {
    words: Vec<Word>,
    at: usize,
    out: String,
    functions: HashMap<Rc<str>, Vec<Function>>,
    structures: HashMap<Rc<str>, HashMap<Rc<str>, Type>>,
    scopes: Vec<HashMap<Rc<str>, Variable>>,
    /// Uniforms named so far: a shader and its headers may name the same ones.
    uniforms: HashSet<Rc<str>>,
    /// What the function being read gives.
    gives: Type,
}

/// The shader with its conversions written out.
pub fn strict(src: &str) -> Result<String> {
    let words = prepared(src)?;
    let mut r = Reader {
        words,
        at: 0,
        out: HELPERS.to_owned(),
        functions: HashMap::new(),
        structures: HashMap::new(),
        scopes: vec![HashMap::new()],
        uniforms: HashSet::new(),
        gives: Type::Void,
    };
    let vec4 = Type::Of(Kind::Float, 4);
    for (name, of) in [
        ("gl_FragColor", vec4.clone()),
        ("gl_Position", vec4.clone()),
        ("gl_FragCoord", vec4.clone()),
        ("gl_FragData", Type::Array(Box::new(vec4))),
        ("gl_PointCoord", Type::Of(Kind::Float, 2)),
        ("gl_PointSize", FLOAT),
        ("gl_FragDepth", FLOAT),
        ("gl_VertexID", INT),
        ("gl_InstanceID", INT),
        ("gl_FrontFacing", BOOL),
    ] {
        r.know(name.into(), of, false);
    }
    while r.at < r.words.len() {
        r.outside()?;
    }
    Ok(r.out)
}

impl Reader {
    fn know(&mut self, name: Rc<str>, of: Type, fixed: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, Variable { of, fixed });
        }
    }

    fn variable(&self, name: &str) -> Option<&Variable> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    fn is(&self, mark: &str) -> bool {
        matches!(self.words.get(self.at), Some(Word::Mark(m)) if *m == mark)
    }

    fn take(&mut self, mark: &str) -> bool {
        let is = self.is(mark);
        self.at += is as usize;
        is
    }

    fn need(&mut self, mark: &str) -> Result<()> {
        let near = || self.words[self.at.saturating_sub(6)..(self.at + 4).min(self.words.len())].iter();
        ensure!(self.is(mark), "{mark} is missing near {:?}", near().map(|w| w.to_string()).collect::<Vec<_>>().join(" "));
        self.at += 1;
        Ok(())
    }

    fn word(&self, ahead: usize) -> Option<&Rc<str>> {
        if let Some(Word::Name(n)) = self.words.get(self.at + ahead) {
            Some(n)
        } else {
            None
        }
    }

    fn takes_word(&mut self, word: &str) -> bool {
        let is = self.word(0).is_some_and(|w| &**w == word);
        self.at += is as usize;
        is
    }

    fn name(&mut self) -> Result<Rc<str>> {
        let name = self.word(0).cloned().with_context(|| format!("no name but {:?}", self.words.get(self.at)))?;
        self.at += 1;
        Ok(spelled(name))
    }

    fn type_at(&self, ahead: usize) -> Option<Type> {
        let name = self.word(ahead)?;
        Type::named(name).or_else(|| self.structures.contains_key(name).then(|| Type::Named(name.clone())))
    }

    /// Whether a declaration begins here.
    fn declares(&self) -> bool {
        let Some(word) = self.word(0) else { return false };
        QUALIFIERS.contains(&&**word)
            || self.type_at(0).is_some() && (self.word(1).is_some() || self.array_ahead().is_some_and(|after| self.word(after).is_some()))
    }

    /// Where it goes on after the `[3]` of a type that is an array.
    fn array_ahead(&self) -> Option<usize> {
        let mark = |ahead: usize, m: &str| matches!(self.words.get(self.at + ahead), Some(Word::Mark(x)) if *x == m);
        let mut ahead = 1;
        mark(ahead, "[").then_some(())?;
        while !mark(ahead, "]") {
            ahead += 1;
            (self.at + ahead < self.words.len()).then_some(())?;
        }
        Some(ahead + 1)
    }

    fn qualifiers(&mut self) -> Vec<Rc<str>> {
        let mut out = Vec::new();
        while let Some(word) = self.word(0).filter(|w| QUALIFIERS.contains(&&***w)).cloned() {
            self.at += 1;
            out.push(word);
        }
        out
    }

    /// Something outside of functions.
    fn outside(&mut self) -> Result<()> {
        if self.take(";") {
            return Ok(());
        }
        if self.takes_word("precision") {
            while !self.take(";") {
                self.at += 1;
                ensure!(self.at < self.words.len(), "precision without an end");
            }
            return Ok(());
        }
        if self.takes_word("struct") {
            return self.structure();
        }
        let begin = self.at;
        let qualifiers = self.qualifiers();
        let function = self.type_at(0).is_some() && self.word(1).is_some() && self.words.get(self.at + 2) == Some(&Word::Mark("("));
        if function {
            return self.function();
        }
        self.at = begin;
        if qualifiers.iter().any(|q| &**q == "uniform") {
            if let Some(name) = self.word(qualifiers.len() + 1).cloned() {
                let more = self.words.get(self.at + qualifiers.len() + 2) == Some(&Word::Mark(","));
                if !more && !self.uniforms.insert(name) {
                    while !self.take(";") {
                        self.at += 1;
                        ensure!(self.at < self.words.len(), "a uniform without an end");
                    }
                    return Ok(());
                }
            }
        }
        let text = self.declaration()?;
        self.out.push_str(&text);
        self.out.push('\n');
        Ok(())
    }

    fn structure(&mut self) -> Result<()> {
        let name = self.name()?;
        self.need("{")?;
        let mut fields = HashMap::new();
        let mut text = format!("struct {name} {{\n");
        while !self.take("}") {
            self.qualifiers();
            let of = self.type_at(0).context("a field without a type")?;
            self.at += 1;
            loop {
                let field = self.name()?;
                let (of, sides) = self.sides(of.clone())?;
                text.push_str(&format!("{} {field}{sides};\n", of.text()));
                fields.insert(field, of);
                if !self.take(",") {
                    break;
                }
            }
            self.need(";")?;
        }
        self.need(";")?;
        self.out.push_str(&text);
        self.out.push_str("};\n");
        self.structures.insert(name, fields);
        Ok(())
    }

    /// The `[3]` after a name.
    fn sides(&mut self, of: Type) -> Result<(Type, String)> {
        let (mut of, mut text) = (of, String::new());
        while self.take("[") {
            if self.take("]") {
                text.push_str("[]");
            } else {
                text.push_str(&format!("[{}]", self.expression()?.to(&INT).text));
                self.need("]")?;
            }
            of = Type::Array(Box::new(of));
        }
        Ok((of, text))
    }

    fn function(&mut self) -> Result<()> {
        let gives = self.type_at(0).context("a function without a type")?;
        self.at += 1;
        let name = self.name()?;
        self.need("(")?;
        let mut takes = Vec::new();
        let mut text = Vec::new();
        let mut scope = HashMap::new();
        while !self.take(")") {
            let how = self.qualifiers();
            let of = self.type_at(0).context("an argument without a type")?;
            self.at += 1;
            if of == Type::Void {
                continue;
            }
            let own = if self.word(0).is_some() { self.name()? } else { "".into() };
            let (of, sides) = self.sides(of)?;
            let back = how.iter().any(|q| matches!(&**q, "out" | "inout"));
            let how: String = how.iter().filter(|q| matches!(&***q, "out" | "inout" | "in")).map(|q| format!("{q} ")).collect();
            text.push(format!("{how}{} {own}{sides}", of.text()));
            takes.push((of.clone(), back));
            scope.insert(own, Variable { of, fixed: false });
            if !self.take(",") {
                self.need(")")?;
                break;
            }
        }
        let same = |f: &Function| f.takes == takes;
        let known = self.functions.entry(name.clone()).or_default();
        if !known.iter().any(same) {
            known.push(Function { gives: gives.clone(), takes });
        }
        self.out.push_str(&format!("{} {name}({})", gives.text(), text.join(", ")));
        if self.take(";") {
            self.out.push_str(";\n");
            return Ok(());
        }
        self.gives = gives;
        self.scopes.push(scope);
        let body = self.block()?;
        self.scopes.pop();
        self.out.push_str(&body);
        Ok(())
    }

    fn block(&mut self) -> Result<String> {
        self.need("{")?;
        self.scopes.push(HashMap::new());
        let mut out = String::from("{\n");
        while !self.take("}") {
            ensure!(self.at < self.words.len(), "a block is not closed");
            out.push_str(&self.statement()?);
        }
        self.scopes.pop();
        out.push_str("}\n");
        Ok(out)
    }

    fn statement(&mut self) -> Result<String> {
        if self.is("{") {
            return self.block();
        }
        if self.take(";") {
            return Ok(";\n".into());
        }
        // `[unroll]` and the like, which HLSL has before loops.
        if self.take("[") {
            while !self.take("]") {
                self.at += 1;
                ensure!(self.at < self.words.len(), "a bracket is not closed");
            }
            return self.statement();
        }
        let word = self.word(0).cloned().unwrap_or_else(|| "".into());
        match &*word {
            "if" => {
                self.at += 1;
                let when = self.condition()?;
                let then = self.scoped()?;
                let other = if self.takes_word("else") { format!("else {}", self.scoped()?) } else { String::new() };
                return Ok(format!("if ({when}) {then}{other}"));
            }
            "while" => {
                self.at += 1;
                let when = self.condition()?;
                return Ok(format!("while ({when}) {}", self.scoped()?));
            }
            "do" => {
                self.at += 1;
                let body = self.scoped()?;
                ensure!(self.takes_word("while"), "do without while");
                let when = self.condition()?;
                self.need(";")?;
                return Ok(format!("do {body} while ({when});\n"));
            }
            "for" => {
                self.at += 1;
                self.need("(")?;
                self.scopes.push(HashMap::new());
                let first = if self.declares() {
                    self.declaration()?
                } else if self.take(";") {
                    ";".into()
                } else {
                    let text = self.sequence()?.text;
                    self.need(";")?;
                    format!("{text};")
                };
                let when = if self.is(";") { String::new() } else { self.sequence()?.holds().text };
                self.need(";")?;
                let step = if self.is(")") { String::new() } else { self.sequence()?.text };
                self.need(")")?;
                let body = self.scoped()?;
                self.scopes.pop();
                return Ok(format!("for ({first} {when}; {step}) {body}"));
            }
            "return" => {
                self.at += 1;
                let gives = self.gives.clone();
                let text = if self.is(";") { String::new() } else { self.sequence()?.to(&gives).text };
                self.need(";")?;
                return Ok(format!("return {text};\n"));
            }
            "break" | "continue" | "discard" => {
                self.at += 1;
                self.need(";")?;
                return Ok(format!("{word};\n"));
            }
            "switch" => {
                self.at += 1;
                self.need("(")?;
                let of = self.sequence()?.to(&INT).text;
                self.need(")")?;
                return Ok(format!("switch ({of}) {}", self.block()?));
            }
            "case" => {
                self.at += 1;
                let of = self.expression()?.to(&INT).text;
                self.need(":")?;
                return Ok(format!("case {of}:\n"));
            }
            "default" => {
                self.at += 1;
                self.need(":")?;
                return Ok("default:\n".into());
            }
            _ => {}
        }
        if self.declares() {
            return Ok(self.declaration()? + "\n");
        }
        let text = self.sequence()?.text;
        self.need(";")?;
        Ok(format!("{text};\n"))
    }

    /// What a condition or a loop has in it: its names end with it.
    fn scoped(&mut self) -> Result<String> {
        self.scopes.push(HashMap::new());
        let out = self.statement();
        self.scopes.pop();
        out
    }

    fn condition(&mut self) -> Result<String> {
        self.need("(")?;
        let out = self.sequence()?.holds().text;
        self.need(")")?;
        Ok(out)
    }

    /// `const vec2 a = b, c[2];`, up to and with the semicolon.
    fn declaration(&mut self) -> Result<String> {
        let mut how = self.qualifiers();
        how.retain(|q| &**q != "static");
        let constant = how.iter().any(|q| &**q == "const");
        how.retain(|q| &**q != "const");
        let how: String = how.iter().map(|q| format!("{q} ")).collect();
        let base = self.type_at(0).with_context(|| format!("no type but {:?}", self.words.get(self.at)))?;
        self.at += 1;
        let (base, before) = self.sides(base)?;
        let mut out = String::new();
        loop {
            if self.is(";") {
                break;
            }
            let name = self.name()?;
            let (mut of, sides) = self.sides(base.clone())?;
            if !before.is_empty() && !sides.is_empty() {
                bail!("an array of arrays");
            }
            let value = if !self.take("=") {
                None
            } else if self.is("{") {
                Some(self.list(&of)?)
            } else {
                Some(self.expression()?.to(&of))
            };
            // One of an open size gets it from what it is given.
            if let (Type::Array(_), Some(Said { of: Type::Array(new), .. })) = (&of, &value) {
                of = Type::Array(new.clone());
            }
            // HLSL takes anything for the value of a constant.
            let fixed = constant && value.as_ref().is_some_and(|v| v.fixed);
            out.push_str(&format!("{}{how}{} {name}{before}{sides}", if fixed { "const " } else { "" }, of.text()));
            if let Some(v) = value {
                out.push_str(&format!(" = {}", v.text));
            }
            out.push(';');
            self.know(name, of, fixed);
            if !self.take(",") {
                break;
            }
            out.push(' ');
        }
        self.need(";")?;
        Ok(out)
    }

    /// `{1.0, 2.0}`, the value of an array or a vector.
    fn list(&mut self, of: &Type) -> Result<Said> {
        self.need("{")?;
        let one = if let Type::Array(one) = of { (**one).clone() } else { Type::Unknown };
        let mut all = Vec::new();
        while !self.take("}") {
            let v = if self.is("{") { self.list(&one)? } else { self.expression()?.to(&one) };
            all.push(v);
            if !self.take(",") {
                self.need("}")?;
                break;
            }
        }
        let fixed = all.iter().all(|v| v.fixed);
        let text = all.iter().map(|v| v.text.as_str()).collect::<Vec<_>>().join(", ");
        let name = if matches!(of, Type::Array(_)) { format!("{}[{}]", of.text(), all.len()) } else { of.text() };
        Ok(Said::new(format!("{name}({text})"), of.clone(), fixed))
    }

    // ── Expressions ──────────────────────────────────────────────────────────

    /// Several of them with commas between: the last one counts.
    fn sequence(&mut self) -> Result<Said> {
        let mut out = self.expression()?;
        while self.take(",") {
            let next = self.expression()?;
            out = Said::new(format!("{}, {}", out.text, next.text), next.of, false);
        }
        Ok(out)
    }

    fn expression(&mut self) -> Result<Said> {
        let to = self.choice()?;
        let Some(Word::Mark(mark)) = self.words.get(self.at).cloned() else { return Ok(to) };
        if mark == "=" {
            self.at += 1;
            let value = self.expression()?.to(&to.of);
            return Ok(Said::new(format!("{} = {}", to.text, value.text), to.of, false));
        }
        let Some(done) = mark.strip_suffix('=').filter(|m| ["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>"].contains(m)) else {
            return Ok(to);
        };
        self.at += 1;
        let value = self.expression()?;
        // As it is, when nothing has to be converted for it.
        let same = match (&to.of, &value.of) {
            (Type::Of(k, n), Type::Of(l, m)) => k == l && (n == m || *m == 1) && !(done == "%" && *k == Kind::Float),
            _ => true,
        };
        if same {
            return Ok(Said::new(format!("{} {mark} {}", to.text, value.text), to.of, false));
        }
        let new = both(done, to.clone(), value).to(&to.of);
        Ok(Said::new(format!("{} = {}", to.text, new.text), to.of, false))
    }

    fn choice(&mut self) -> Result<Said> {
        let when = self.pair(0)?;
        if !self.take("?") {
            return Ok(when);
        }
        let a = self.expression()?;
        self.need(":")?;
        let b = self.expression()?;
        let fixed = when.fixed && a.fixed && b.fixed;
        let (a, b) = match common([&a.of, &b.of]) {
            Some((kind, size)) if a.of != b.of => (a.to(&Type::Of(kind, size)), b.to(&Type::Of(kind, size))),
            _ => (a, b),
        };
        if let (Type::Of(_, n @ 2..), Some((kind, _))) = (&when.of, common([&a.of])) {
            // One choice for each part.
            let of = Type::Of(kind, *n);
            let mask = Type::Of(Kind::Float, *n);
            let chosen = when.clone().to(&Type::Of(Kind::Bool, *n)).to(&mask).text;
            let (a, b) = (a.to(&of).to(&mask).text, b.to(&of).to(&mask).text);
            return Ok(Said::new(format!("mix({b}, {a}, {chosen})"), mask, fixed).to(&of));
        }
        let of = a.of.clone();
        Ok(Said::new(format!("({} ? {} : {})", when.holds().text, a.text, b.text), of, fixed))
    }

    fn pair(&mut self, level: usize) -> Result<Said> {
        const LEVELS: [&[&str]; 11] = [
            &["||"],
            &["^^"],
            &["&&"],
            &["|"],
            &["^"],
            &["&"],
            &["==", "!="],
            &["<", ">", "<=", ">="],
            &["<<", ">>"],
            &["+", "-"],
            &["*", "/", "%"],
        ];
        let Some(marks) = LEVELS.get(level) else { return self.single() };
        let mut a = self.pair(level + 1)?;
        while let Some(Word::Mark(mark)) = self.words.get(self.at).filter(|w| matches!(w, Word::Mark(m) if marks.contains(m))).cloned() {
            self.at += 1;
            let b = self.pair(level + 1)?;
            a = both(mark, a, b);
        }
        Ok(a)
    }

    fn single(&mut self) -> Result<Said> {
        for mark in ["++", "--"] {
            if self.take(mark) {
                let a = self.single()?;
                return Ok(Said::new(format!("{mark}{}", a.text), a.of, false));
            }
        }
        if self.take("!") {
            let a = self.single()?;
            return Ok(match a.of {
                Type::Of(_, n @ 2..) => Said::new(format!("not({})", a.to(&Type::Of(Kind::Bool, n)).text), Type::Of(Kind::Bool, n), false),
                _ => {
                    let fixed = a.fixed;
                    Said::new(format!("(!{})", a.holds().text), BOOL, fixed)
                }
            });
        }
        for mark in ["-", "+", "~"] {
            if self.take(mark) {
                let a = self.single()?;
                let a = if a.of.kind() == Some(Kind::Bool) { a.into_kind(Kind::Int) } else { a };
                return Ok(Said::new(format!("({mark}{})", a.text), a.of, a.fixed));
            }
        }
        // `(float)a` is for HLSL alone.
        if self.is("(") && self.type_at(1).is_some() && self.words.get(self.at + 2) == Some(&Word::Mark(")")) {
            let of = self.type_at(1).context("no type")?;
            self.at += 3;
            return Ok(self.single()?.to(&of));
        }
        let first = self.first()?;
        self.parts(first)
    }

    /// What may follow a value: `.xy`, `[1]`, `++`.
    fn parts(&mut self, mut a: Said) -> Result<Said> {
        loop {
            if self.take("[") {
                let at = self.sequence()?;
                let at = if at.of.kind() == Some(Kind::Uint) { at } else { at.to(&INT) };
                self.need("]")?;
                // HLSL keeps four numbers of such a list together, and shaders reach for them: `a[i / 4][i % 4]`.
                if matches!(&a.of, Type::Array(of) if matches!(**of, Type::Of(_, 1))) && self.take("[") {
                    let place = self.sequence()?.to(&INT);
                    self.need("]")?;
                    a = Said::new(format!("{}[{} * 4 + {}]", a.text, at.to(&INT).text, place.text), Type::Of(Kind::Float, 1), false);
                    continue;
                }
                let of = match &a.of {
                    Type::Array(of) => (**of).clone(),
                    Type::Matrix(_, rows) => Type::Of(Kind::Float, *rows),
                    Type::Of(k, 2..) => Type::Of(*k, 1),
                    _ => Type::Unknown,
                };
                a = Said::new(format!("{}[{}]", a.text, at.text), of, a.fixed && at.fixed);
            } else if self.take(".") {
                let part = self.word(0).cloned().context("no name after a dot")?;
                self.at += 1;
                if &*part == "length" && self.take("(") {
                    self.need(")")?;
                    a = Said::new(format!("{}.length()", a.text), INT, a.fixed);
                    continue;
                }
                a = match &a.of {
                    Type::Of(k, n) => {
                        ensure!((1..=4).contains(&part.len()), "a part {part}");
                        let place = |c: char| ["xyzw", "rgba", "stpq"].iter().find_map(|s| s.find(c));
                        let places = part.chars().map(place).collect::<Option<Vec<_>>>().with_context(|| format!("a part {part}"))?;
                        let of = Type::Of(*k, places.len());
                        if *n == 1 {
                            // A number has only one part, in every place.
                            Said::new(a.text, Type::Of(*k, 1), a.fixed).to(&of)
                        } else {
                            ensure!(places.iter().all(|p| p < n), "no part {part} of {}", a.of.text());
                            Said::new(format!("{}.{part}", a.text), of, a.fixed)
                        }
                    }
                    Type::Named(name) => {
                        let part = spelled(part);
                        let of = self.structures.get(name).and_then(|s| s.get(&part)).cloned().unwrap_or(Type::Unknown);
                        Said::new(format!("{}.{part}", a.text), of, a.fixed)
                    }
                    _ => Said::new(format!("{}.{part}", a.text), Type::Unknown, a.fixed),
                };
            } else if self.is("++") || self.is("--") {
                let mark = if self.take("++") {
                    "++"
                } else {
                    self.at += 1;
                    "--"
                };
                a = Said::new(format!("{}{mark}", a.text), a.of, false);
            } else {
                return Ok(a);
            }
        }
    }

    fn first(&mut self) -> Result<Said> {
        if self.take("(") {
            let a = self.sequence()?;
            self.need(")")?;
            return Ok(Said { text: format!("({})", a.text), ..a });
        }
        let word = self.words.get(self.at).cloned().context("an expression without an end")?;
        match word {
            Word::Number(n) => {
                self.at += 1;
                let hex = n.starts_with("0x") || n.starts_with("0X");
                let of = if !hex && n.contains(['.', 'e', 'E', 'f', 'F']) {
                    FLOAT
                } else if n.ends_with(['u', 'U']) {
                    Type::Of(Kind::Uint, 1)
                } else {
                    INT
                };
                // `1f` is no number in GLSL.
                let text = match n.strip_suffix(['f', 'F']).filter(|_| of == FLOAT) {
                    Some(n) if !n.contains(['.', 'e', 'E']) => format!("{n}.0"),
                    Some(n) => n.to_owned(),
                    None => n.to_string(),
                };
                Ok(Said::new(text, of, true))
            }
            Word::Name(name) => {
                if let Some(of) = self.type_at(0) {
                    self.at += 1;
                    return self.made(of);
                }
                let name = {
                    self.at += 1;
                    spelled(name)
                };
                if self.take("(") {
                    let mut given = Vec::new();
                    while !self.take(")") {
                        given.push(self.expression()?);
                        if !self.take(",") {
                            self.need(")")?;
                            break;
                        }
                    }
                    return Ok(self.called(&name, given));
                }
                if matches!(&*name, "true" | "false") {
                    return Ok(Said::new(&*name, BOOL, true));
                }
                let known = self.variable(&name);
                let (of, fixed) = known.map_or((Type::Unknown, false), |v| (v.of.clone(), v.fixed));
                Ok(Said::new(&*name, of, fixed))
            }
            Word::Mark(m) => bail!("unexpected {m}"),
        }
    }

    /// `vec3(a, b)` or `float[2](a, b)`.
    fn made(&mut self, of: Type) -> Result<Said> {
        let (of, sides) = self.sides(of)?;
        self.need("(")?;
        let mut given: Vec<Said> = Vec::new();
        while !self.take(")") {
            given.push(self.expression()?);
            if !self.take(",") {
                self.need(")")?;
                break;
            }
        }
        if let Type::Array(one) = &of {
            given = given.into_iter().map(|g| g.to(one)).collect();
        } else if let (Type::Of(kind, size), true) = (&of, given.len() > 1) {
            // No more than fits, and the last one cut to size.
            let mut left = *size;
            let mut fits = Vec::new();
            for g in given {
                if left == 0 {
                    break;
                }
                let n = g.of.size().unwrap_or(1).min(left);
                left -= n;
                fits.push(if g.of.size().is_some_and(|s| s > n) { g.to(&Type::Of(*kind, n)) } else { g });
            }
            given = fits;
        } else if let (Type::Of(..), 1) = (&of, given.len()) {
            if let Some(g) = given.pop() {
                let fixed = g.fixed;
                // The same type twice says nothing.
                let text = if g.of == of { format!("({})", g.text) } else { format!("{}({})", of.text(), g.text) };
                return Ok(match g.of.size().zip(of.size()) {
                    Some((a, b)) if a > 1 && a < b => g.to(&of),
                    _ => Said::new(text, of, fixed),
                });
            }
        }
        let fixed = given.iter().all(|g| g.fixed);
        let text = given.iter().map(|g| g.text.as_str()).collect::<Vec<_>>().join(", ");
        Ok(Said::new(format!("{}{sides}({text})", of.text()), of, fixed))
    }

    fn called(&self, name: &str, given: Vec<Said>) -> Said {
        let own = self.functions.get(name).into_iter().flatten().filter(|f| f.takes.len() == given.len());
        // The one that needs the least to be changed.
        let far = |f: &&Function| -> usize {
            let one = |(want, have): (&Type, &Type)| match (have, want) {
                (a, b) if a == b => 0,
                (Type::Of(a, n), Type::Of(b, m)) => {
                    (n != m) as usize * if n < m && *n > 1 { 200 } else { 20 } + if a < b { 1 } else { 3 * (a != b) as usize }
                }
                (Type::Unknown, _) => 1,
                _ => 1000,
            };
            f.takes.iter().map(|t| &t.0).zip(given.iter().map(|g| &g.of)).map(one).sum()
        };
        if let Some(f) = own.min_by_key(far) {
            let given: Vec<String> =
                given.into_iter().zip(&f.takes).map(|(g, (of, back))| if *back { g.text } else { g.to(of).text }).collect();
            return Said::new(format!("{name}({})", given.join(", ")), f.gives.clone(), false);
        }
        builtin(name, given)
    }
}

impl std::fmt::Display for Word {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Word::Name(t) | Word::Number(t) => f.write_str(t),
            Word::Mark(m) => f.write_str(m),
        }
    }
}

/// A name GLSL has nothing against.
fn spelled(name: Rc<str>) -> Rc<str> {
    if RESERVED.contains(&&*name) {
        format!("we_{name}").into()
    } else {
        name
    }
}

/// `a * b`, or another sign, with both made fit for each other.
fn both(mark: &str, a: Said, b: Said) -> Said {
    use Kind::*;
    let fixed = a.fixed && b.fixed;
    if matches!(mark, "&&" | "||" | "^^") {
        return Said::new(format!("({} {mark} {})", a.holds().text, b.holds().text), BOOL, fixed);
    }
    let plain = |a: Said, b: Said, of: Type| Said::new(format!("({} {mark} {})", a.text, b.text), of, fixed);
    let Some((kind, size)) = common([&a.of, &b.of]) else {
        // Matrices.
        let float = |n: usize| Type::Of(Float, n);
        return match (a.of.clone(), b.of.clone()) {
            (Type::Matrix(c, r), Type::Of(_, 2..)) if mark == "*" => plain(a, b.to(&float(c)), float(r)),
            (Type::Of(_, 2..), Type::Matrix(c, r)) if mark == "*" => plain(a.to(&float(r)), b, float(c)),
            (Type::Matrix(c, r), Type::Of(_, 1)) => plain(a, b.to(&FLOAT), Type::Matrix(c, r)),
            (Type::Of(_, 1), Type::Matrix(c, r)) => plain(a.to(&FLOAT), b, Type::Matrix(c, r)),
            (Type::Matrix(_, r), Type::Matrix(c, _)) if mark == "*" => plain(a, b, Type::Matrix(c, r)),
            (Type::Matrix(c, r), Type::Matrix(..)) if mark != "==" && mark != "!=" => plain(a, b, Type::Matrix(c, r)),
            _ => plain(a, b, if matches!(mark, "==" | "!=" | "<" | ">" | "<=" | ">=") { BOOL } else { Type::Unknown }),
        };
    };
    let whole = matches!(mark, "&" | "|" | "^" | "<<" | ">>");
    let compares = matches!(mark, "==" | "!=" | "<" | ">" | "<=" | ">=");
    let kind = match kind {
        Bool if !matches!(mark, "==" | "!=") => Int,
        Float if whole => Int,
        k => k,
    };
    let of = Type::Of(kind, size);
    // A number with a vector is fine as it is, but not when they are compared or a function takes them.
    let fit = |s: Said, all: bool| if s.of.size() == Some(1) && !all { s.into_kind(kind) } else { s.to(&of) };
    if compares {
        let (a, b) = (fit(a, true), fit(b, true));
        let name = match mark {
            "<" => "lessThan",
            ">" => "greaterThan",
            "<=" => "lessThanEqual",
            ">=" => "greaterThanEqual",
            _ => return plain(a, b, BOOL),
        };
        return if size == 1 {
            plain(a, b, BOOL)
        } else {
            Said::new(format!("{name}({}, {})", a.text, b.text), Type::Of(Bool, size), fixed)
        };
    }
    if mark == "%" && kind == Float {
        return Said::new(format!("we_rest({}, {})", fit(a, true).text, fit(b, true).text), of, false);
    }
    plain(fit(a, false), fit(b, false), of)
}

/// A function GLSL itself has.
fn builtin(name: &str, given: Vec<Said>) -> Said {
    use Kind::*;
    let fixed = given.iter().all(|g| g.fixed);
    let say = |given: Vec<Said>, of: Type| {
        Said::new(format!("{name}({})", given.iter().map(|g| g.text.as_str()).collect::<Vec<_>>().join(", ")), of, fixed)
    };
    let shared = common(given.iter().map(|g| &g.of));
    let size = shared.map_or(1, |s| s.1);
    let all = |given: Vec<Said>, of: Type| -> Vec<Said> { given.into_iter().map(|g| g.to(&of)).collect() };
    let float = |n: usize| Type::Of(Float, n);
    match name {
        // Whole numbers stay whole.
        "abs" | "sign" | "min" | "max" | "clamp" if shared.is_some() => {
            let kind = match shared {
                Some((Float, _)) | None => Float,
                Some((Uint, _)) if matches!(name, "min" | "max" | "clamp") => Uint,
                _ => Int,
            };
            let of = Type::Of(kind, size);
            say(all(given, of.clone()), of)
        }
        "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh" | "radians" | "degrees" | "exp" | "log" | "exp2"
        | "log2" | "sqrt" | "inversesqrt" | "floor" | "ceil" | "fract" | "trunc" | "round" | "roundEven" | "mod" | "mix" | "step"
        | "smoothstep" | "pow" | "fwidth" | "dFdx" | "dFdy" | "normalize" | "reflect" | "faceforward"
            if shared.is_some() =>
        {
            say(all(given, float(size)), float(size))
        }
        "refract" if given.len() == 3 => {
            let size = common(given[..2].iter().map(|g| &g.of)).map_or(3, |s| s.1);
            let given = given.into_iter().enumerate().map(|(i, g)| g.to(&float(if i < 2 { size } else { 1 }))).collect();
            say(given, float(size))
        }
        "length" | "distance" | "dot" if shared.is_some() => say(all(given, float(size)), FLOAT),
        "cross" => say(all(given, float(3)), float(3)),
        "log10" if shared.is_some() => {
            let text = all(given, float(size)).pop().map_or(String::new(), |g| g.text);
            Said::new(format!("(log2({text}) * 0.30102999566)"), float(size), fixed)
        }
        "any" | "all" | "not" if shared.is_some() && size > 1 => {
            let of = Type::Of(Bool, size);
            say(all(given, of.clone()), if name == "not" { of } else { BOOL })
        }
        // One number is all there is.
        "any" | "all" if given.len() == 1 && shared.is_some() => Said::new(format!("bool({})", given[0].text), BOOL, fixed),
        "isnan" | "isinf" if shared.is_some() => say(all(given, float(size)), Type::Of(Bool, size)),
        "lessThan" | "greaterThan" | "lessThanEqual" | "greaterThanEqual" | "equal" | "notEqual" => match shared {
            Some((kind, size)) => say(all(given, Type::Of(kind, size)), Type::Of(Bool, size)),
            None => say(given, Type::Unknown),
        },
        "texture2D" | "texture2DLod" | "texture" | "textureLod" | "texture2DProj" | "textureGrad" | "texture2DGrad" | "textureOffset" => {
            let flat = given.first().is_some_and(|s| matches!(&s.of, Type::Named(n) if &**n == "sampler2D")) && name != "texture2DProj";
            let last = if matches!(name, "textureGrad" | "texture2DGrad") { float(2) } else { FLOAT };
            let fit = |(i, g): (usize, Said)| match i {
                1 if flat => g.to(&float(2)),
                2.. if flat && name != "textureOffset" => g.to(&last),
                _ => g,
            };
            let given: Vec<Said> = given.into_iter().enumerate().map(fit).collect();
            let text = say(given, float(4)).text;
            Said::new(text, float(4), false)
        }
        "texelFetch" => {
            let fit = |(i, g): (usize, Said)| match i {
                1 => g.to(&Type::Of(Int, 2)),
                2 => g.to(&INT),
                _ => g,
            };
            Said { fixed: false, ..say(given.into_iter().enumerate().map(fit).collect(), float(4)) }
        }
        "textureSize" => {
            let fit = |(i, g): (usize, Said)| if i == 1 { g.to(&INT) } else { g };
            Said { fixed: false, ..say(given.into_iter().enumerate().map(fit).collect(), Type::Of(Int, 2)) }
        }
        "transpose" => {
            let of = if let Some(Type::Matrix(c, r)) = given.first().map(|g| &g.of) { Type::Matrix(*r, *c) } else { Type::Unknown };
            say(given, of)
        }
        "inverse" => {
            let of = given.first().map_or(Type::Unknown, |g| g.of.clone());
            let text = say(given, Type::Unknown).text;
            // GLSL 1.30 has none of its own.
            Said::new(if of == Type::Matrix(3, 3) { format!("we_{text}") } else { text }, of, false)
        }
        "determinant" => say(given, FLOAT),
        _ => Said { fixed: false, ..say(given, Type::Unknown) },
    }
}

#[cfg(test)]
mod tests {
    use super::strict;

    /// What a body becomes, on one line, without the helpers.
    fn body(before: &str, code: &str) -> String {
        let out = strict(&format!("{before}\nvoid main() {{\n{code}\n}}\n")).unwrap();
        let from = out.find("main").unwrap();
        out[from..].split_once('{').unwrap().1.trim().trim_end_matches('}').split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn larger_vectors_and_fractions_go_where_they_fit() {
        let given = "varying vec4 v; uniform float f;";
        assert_eq!(body(given, "vec2 a = v;"), "vec2 a = vec2(v);");
        assert_eq!(body(given, "vec2 a = v * v.xy;"), "vec2 a = (vec2(v) * v.xy);");
        assert_eq!(body(given, "int i = f * 2;"), "int i = int((f * float(2)));");
        assert_eq!(body(given, "vec3 c; c = f;"), "vec3 c; c = vec3(f);");
        assert_eq!(body(given, "vec3 c = f.xxx;"), "vec3 c = vec3(f);");
        assert_eq!(body(given, "if (f) discard;"), "if (bool(f)) discard;");
        assert_eq!(body(given, "int i = 1; i *= f;"), "int i = 1; i = int((float(i) * f));");
    }

    #[test]
    fn numbers_stand_for_vectors_in_functions() {
        let given = "varying vec4 v; uniform float f; uniform sampler2D s;";
        assert_eq!(body(given, "vec3 c = max(0, v.rgb);"), "vec3 c = max(vec3(0), v.rgb);");
        assert_eq!(body(given, "vec3 c = mix(0.0, v.rgb, f);"), "vec3 c = mix(vec3(0.0), v.rgb, vec3(f));");
        assert_eq!(body(given, "float c = step(f, 1);"), "float c = step(f, float(1));");
        assert_eq!(body(given, "int c = max(1, 2);"), "int c = max(1, 2);");
        assert_eq!(body(given, "vec4 c = texture2D(s, v);"), "vec4 c = texture2D(s, vec2(v));");
        assert_eq!(body(given, "float c = f % 2;"), "float c = we_rest(f, float(2));");
    }

    #[test]
    fn own_functions_get_what_they_ask_for() {
        let given = "varying vec4 v; float g(vec2 p, int n) { return p; } float h(float a) { return a; } vec3 h(vec3 a) { return a; }";
        assert!(strict(given).unwrap().contains("return float(p);"));
        assert_eq!(body(given, "float a = g(v, 1.5);"), "float a = g(vec2(v), int(1.5));");
        assert_eq!(body(given, "vec3 a = h(v.rgb) + h(1);"), "vec3 a = (h(v.rgb) + h(float(1)));");
        // Without one of its own of that kind it is the usual one.
        assert_eq!(body("float mix(float a) { return a; }", "float a = mix(0.0, 1.0, 0.5);"), "float a = mix(0.0, 1.0, 0.5);");
    }

    #[test]
    fn macros_and_conditions_are_worked_out() {
        let given = "#define lerp mix\n#define sq(x) ((x) * (x))\n#define N 3\n#define N 4\n#if MODE == 1.5 || N > 3 && defined(N)\n#define V 1.0\n#else\n#define V 2.0\n#endif\n#endif";
        assert_eq!(body(given, "float a[N]; a[0] = lerp(V, sq(2.0), 0.5);"), "float a[4]; a[0] = mix(1.0, (((2.0) * (2.0))), 0.5);");
        assert_eq!(body("#define two(a, \\\n b) a ## b", "float xy = 1.; float z = two(x, y);"), "float xy = 1.; float z = xy;");
    }

    #[test]
    fn words_of_glsl_may_be_names() {
        assert_eq!(body("", "float sample = 1.0, half = sample;"), "float we_sample = 1.0; float we_half = we_sample;");
    }

    #[test]
    fn constants_may_be_worked_out_as_it_runs() {
        let given = "uniform float f;";
        assert_eq!(
            body(given, "const float a = f * 2.0; const int n = 4; float b[n];"),
            "float a = (f * 2.0); const int n = 4; float b[n];"
        );
        assert_eq!(body(given, "float a[2] = {1, f};"), "float a[2] = float[2](float(1), f);");
    }

    #[test]
    fn four_numbers_of_a_list_are_kept_together() {
        let given = "uniform float a[64]; uniform vec4 b[4]; int i;";
        assert_eq!(body(given, "float c = a[i / 4][i % 4];"), "float c = a[(i / 4) * 4 + (i % 4)];");
        assert_eq!(body(given, "float c = b[i][1] + a[i];"), "float c = (b[i][1] + a[i]);");
    }

    #[test]
    fn matrices_take_vectors_of_their_size() {
        let given = "uniform mat3 m; varying vec4 v;";
        assert_eq!(body(given, "vec3 a = m * v;"), "vec3 a = (m * vec3(v));");
        assert_eq!(body(given, "vec2 a = m[1];"), "vec2 a = vec2(m[1]);");
    }

    #[test]
    fn what_is_no_shader_is_an_error() {
        for bad in ["void main() {", "void main() { float a = ; }", "what is this", "#define a(x) a(x) a(x)\nvoid main() { a(1"] {
            assert!(strict(bad).is_err(), "{bad}");
        }
    }
}
