// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The texts of a wallpaper's settings: the little HTML and Markdown that
//! Wallpaper Engine shows there. Lines, links, the classes `ugcDanger`,
//! `ugcWarning`, `ugcSuccess` and `ugcSub`, bold and the like are kept; every
//! other tag is dropped, and nothing is ever run or fetched.

use eframe::egui::{self, Color32, RichText};

/// A piece of one line with one look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    /// Where a click leads; only addresses that [`address`] lets through.
    pub link: Option<String>,
    pub colour: Option<[u8; 3]>,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub small: bool,
    /// A heading of HTML (`<h1>`…) or `<big>`.
    pub big: bool,
}

pub type Line = Vec<Span>;

// The colours of Wallpaper Engine's own style sheet.
const DANGER: [u8; 3] = [0xd9, 0x53, 0x4f];
const WARNING: [u8; 3] = [0xd2, 0x7e, 0x06];
const SUCCESS: [u8; 3] = [0x5c, 0xb8, 0x5c];
const SUB: [u8; 3] = [0x80, 0x80, 0x80];

/// The lines of a text. Empty lines are left out.
pub fn parse(raw: &str) -> Vec<Line> {
    let mut out = Builder { lines: vec![Vec::new()], open: Vec::new() };
    let mut rest = raw;
    while let Some(at) = rest.find('<') {
        // "3 < 5" is not a tag.
        let tag = rest[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        let Some(end) = tag.then(|| tag_end(&rest[at..])).flatten() else {
            if tag {
                // A tag that never ends hides what follows, as in a browser.
                out.text(&rest[..at]);
                rest = "";
                break;
            }
            out.text(&rest[..=at]);
            rest = &rest[at + 1..];
            continue;
        };
        out.text(&rest[..at]);
        out.tag(&rest[at + 1..at + end]);
        rest = &rest[at + end + 1..];
    }
    out.text(rest);
    out.lines.into_iter().map(tidy).filter(|l| !l.is_empty()).collect()
}

/// Where the `>` of the tag at the start of `s` is; one inside quotes does not count.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    let mut before = ' ';
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if (c == '"' || c == '\'') && before == '=' => quote = Some(c),
            None if c == '>' => return Some(i),
            None => {}
        }
        if !c.is_whitespace() {
            before = c;
        }
    }
    // An unmatched quote: the first `>` ends the tag after all.
    s.find('>')
}

struct Builder {
    lines: Vec<Line>,
    /// The tags that are open, with the look inside them.
    open: Vec<(String, Span)>,
}

impl Builder {
    fn look(&self) -> Span {
        self.open.last().map(|(_, s)| s.clone()).unwrap_or_default()
    }

    fn new_line(&mut self) {
        if self.lines.last().is_some_and(|l| !l.is_empty()) {
            self.lines.push(Vec::new());
        }
    }

    fn tag(&mut self, inside: &str) {
        let closing = inside.starts_with('/');
        let body = inside.trim_start_matches('/').trim_end_matches('/');
        let name: String = body.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let heading = name.len() == 2 && name.starts_with('h') && name.ends_with(|c: char| c.is_ascii_digit());
        if heading || matches!(name.as_str(), "br" | "p" | "div" | "center" | "hr" | "li" | "ul" | "ol" | "table" | "tr") {
            self.new_line();
        }
        if matches!(name.as_str(), "br" | "hr" | "img" | "input") || name.is_empty() {
            return;
        }
        if closing {
            if let Some(at) = self.open.iter().rposition(|(n, _)| *n == name) {
                self.open.truncate(at);
            }
            return;
        }
        let mut look = self.look();
        match name.as_str() {
            "b" | "strong" => look.bold = true,
            "i" | "em" => look.italic = true,
            "s" | "strike" | "del" => look.strike = true,
            "u" => look.underline = true,
            "small" => look.small = true,
            "big" => look.big = true,
            "a" => look.link = attribute(body, "href").and_then(|a| address(&a)),
            _ => {}
        }
        if heading {
            look.big = name.as_bytes()[1] <= b'4';
            look.bold = true;
        }
        if let Some(colour) = attribute(body, "color").as_deref().and_then(hex) {
            look.colour = Some(colour);
        }
        for class in attribute(body, "class").unwrap_or_default().split_whitespace() {
            match class {
                "ugcDanger" => look.colour = Some(DANGER),
                "ugcWarning" => look.colour = Some(WARNING),
                "ugcSuccess" => look.colour = Some(SUCCESS),
                "ugcSub" => (look.colour, look.small) = (Some(SUB), true),
                _ => {}
            }
        }
        // Labels are small; so deep a nest is no label any more.
        if self.open.len() < 64 {
            self.open.push((name, look));
        }
    }

    /// The text between two tags, which may hold Markdown.
    fn text(&mut self, raw: &str) {
        let look = self.look();
        for (i, line) in raw.split(['\n', '\r']).enumerate() {
            if i > 0 {
                self.new_line();
            }
            if !line.is_empty() {
                let mut spans = Vec::new();
                markdown(line, &look, 0, &mut spans);
                if let Some(last) = self.lines.last_mut() {
                    last.extend(spans);
                }
            }
        }
    }
}

/// `[text](address)`, `**bold**`, `*italic*`, `~~struck~~` and `\` before a
/// sign that is meant as it is: what Wallpaper Engine reads in these texts.
fn markdown(text: &str, look: &Span, depth: u8, out: &mut Line) {
    let mut plain = String::new();
    let mut rest = text;
    let flush = |plain: &mut String, out: &mut Line| {
        if !plain.is_empty() {
            out.push(Span { text: entities(plain), ..look.clone() });
            plain.clear();
        }
    };
    while let Some(c) = rest.chars().next() {
        if c == '\\' {
            if let Some(next) = rest[1..].chars().next().filter(|n| "\\*~[]()".contains(*n)) {
                plain.push(next);
                rest = &rest[1 + next.len_utf8()..];
                continue;
            }
        }
        if depth < 4 {
            if let Some((inside, to, after)) = link_here(rest) {
                if let Some(to) = address(&entities(to)) {
                    flush(&mut plain, out);
                    markdown(inside, &Span { link: Some(to), ..look.clone() }, depth + 1, out);
                    rest = after;
                    continue;
                }
            }
            let marked = [("**", 0), ("~~", 1), ("*", 2)].into_iter().find_map(|(mark, what)| {
                let inside = rest.strip_prefix(mark)?;
                let end = inside.find(mark).filter(|end| *end > 0)?;
                Some((&inside[..end], &inside[end + mark.len()..], what))
            });
            if let Some((inside, after, what)) = marked {
                // "2 * 3 * 4" is arithmetic: the words touch their marks.
                if !inside.starts_with(char::is_whitespace) && !inside.ends_with(char::is_whitespace) {
                    flush(&mut plain, out);
                    let mut inner = look.clone();
                    match what {
                        0 => inner.bold = true,
                        1 => inner.strike = true,
                        _ => inner.italic = true,
                    }
                    markdown(inside, &inner, depth + 1, out);
                    rest = after;
                    continue;
                }
            }
        }
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    flush(&mut plain, out);
}

/// `[text](address)` at the start: the text, the address, what follows.
fn link_here(s: &str) -> Option<(&str, &str, &str)> {
    let s = s.strip_prefix('[')?;
    let (inside, s) = s.split_once(']')?;
    let (to, after) = s.strip_prefix('(')?.split_once(')')?;
    (!inside.is_empty() && !to.is_empty()).then_some((inside, to, after))
}

/// The value of `name="…"` in a tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower.get(from..).and_then(|l| l.find(name)).map(|i| from + i) {
        from = at + name.len();
        if !lower[..at].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'') {
            continue;
        }
        let Some(value) = tag[from..].trim_start().strip_prefix('=') else { continue };
        let value = value.trim_start();
        let found = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next(),
            _ => value.split_whitespace().next(),
        };
        return found.map(entities);
    }
    None
}

fn hex(colour: &str) -> Option<[u8; 3]> {
    let h = colour.trim().strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let part = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// The address a click may open, by the rules of Wallpaper Engine: web pages,
/// mail to one address and pages of the Steam Workshop; no other programs.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let text = if text.starts_with("www.") { format!("https://{text}") } else { text.to_owned() };
    // Steam's own addresses name a page of the Workshop: its web page.
    if let Some(id) = text.strip_prefix("steam://url/CommunityFilePage/").map(|id| id.trim_end_matches('/')) {
        return (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            .then(|| format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}"));
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || ":/?#[]@!$&'()*+,;=-._~%".contains(c);
    if text.len() > 2048 || !text.chars().all(allowed) {
        return None;
    }
    if let Some(to) = text.strip_prefix("mailto:") {
        let (user, host) = to.split_once('@')?;
        let word = |c: char| c.is_ascii_alphanumeric() || "!$&'*+_=~-.".contains(c);
        let good = !user.is_empty() && host.contains('.') && user.chars().all(word) && host.chars().all(word);
        return good.then_some(text);
    }
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // No name and password in it, which can make one site look like another.
    (!host.is_empty() && !host.contains('@')).then_some(text)
}

fn entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let named = rest[1..].split_once(';').filter(|(n, _)| n.len() <= 8).and_then(|(n, after)| {
            let c = match n {
                "nbsp" => ' ',
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let n = n.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code).filter(|c| !c.is_control())?
                }
            };
            Some((c, after))
        });
        match named {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// One space where there were several, none at the ends.
fn tidy(line: Line) -> Line {
    let mut out: Line = Vec::new();
    let mut space = true;
    for mut span in line {
        let mut text = String::new();
        for c in span.text.chars() {
            if c.is_whitespace() {
                if !space {
                    text.push(' ');
                }
                space = true;
            } else {
                text.push(c);
                space = false;
            }
        }
        if !text.is_empty() {
            span.text = text;
            out.push(span);
        }
    }
    if let Some(last) = out.last_mut() {
        last.text.truncate(last.text.trim_end().len());
    }
    out.retain(|s| !s.text.is_empty());
    out
}

/// The words of the lines, without their looks.
pub fn words(lines: &[Line]) -> String {
    let lines = lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>());
    lines.collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the lines are words and nothing else.
pub fn is_plain(lines: &[Line]) -> bool {
    match lines {
        [] => true,
        [line] => matches!(line.as_slice(), [s] if *s == Span { text: s.text.clone(), ..Span::default() }),
        _ => false,
    }
}

/// The lines without their Chinese, by the rules of `words::without_chinese`:
/// what also says it in another language drops the Chinese, else the other
/// words of each piece stay. Empty when nothing readable is left.
pub fn without_chinese(lines: Vec<Line>) -> Vec<Line> {
    use super::words::{goes_with_chinese, has_chinese, without_chinese};
    if !lines.iter().flatten().any(|s| has_chinese(&s.text)) {
        return lines;
    }
    let others =
        lines.iter().flatten().filter(|s| !has_chinese(&s.text)).any(|s| without_chinese(std::iter::once(s.text.as_str())).is_some());
    let keep = |mut span: Span| {
        if has_chinese(&span.text) {
            span.text = if others { return None } else { without_chinese(std::iter::once(span.text.as_str()))? };
        }
        Some(span)
    };
    // A line of Chinese full stops and brackets alone says nothing.
    let stray = |l: &Line| l.iter().flat_map(|s| s.text.chars()).all(|c| goes_with_chinese(c) || c.is_ascii_punctuation() || c == ' ');
    lines.into_iter().map(|l| tidy(l.into_iter().filter_map(keep).collect())).filter(|l| !l.is_empty() && !stray(l)).collect()
}

fn styled(span: &Span, weak: bool) -> RichText {
    let mut text = RichText::new(&span.text);
    if let Some([r, g, b]) = span.colour {
        text = text.color(Color32::from_rgb(r, g, b));
    } else if weak && !span.bold && span.link.is_none() {
        text = text.weak();
    }
    // There is no bold font: a stronger colour stands in.
    if span.bold && span.colour.is_none() {
        text = text.strong();
    }
    if span.italic {
        text = text.italics();
    }
    if span.strike {
        text = text.strikethrough();
    }
    if span.underline {
        text = text.underline();
    }
    if span.small {
        text = text.small();
    }
    if span.big {
        text = text.size(16.0);
    }
    text
}

/// Draw the lines. Returns the address of a link that was clicked.
pub fn show(ui: &mut egui::Ui, lines: &[Line], weak: bool) -> Option<String> {
    let mut clicked = None;
    for line in lines {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for span in line {
                match &span.link {
                    Some(to) => {
                        // The theme's text and links are alike: a link is coloured and underlined.
                        let mut words = styled(span, weak).underline();
                        if span.colour.is_none() {
                            words = words.color(super::theme::EMBER);
                        }
                        if ui.link(words).on_hover_text(to).clicked() {
                            clicked = Some(to.clone());
                        }
                    }
                    None => {
                        ui.label(styled(span, weak));
                    }
                }
            }
        });
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str) -> Span {
        Span { text: text.into(), ..Span::default() }
    }

    #[test]
    fn links_and_colours_of_html_are_kept() {
        let lines = parse("<center><big><b>up<br/><a href='https://space.bilibili.com/1?a=1&amp;b=2'>here</a></big>");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1][0].link.as_deref(), Some("https://space.bilibili.com/1?a=1&b=2"));
        assert!(lines[1][0].big && lines[1][0].bold);
        let lines = parse("<span class=\"ugcDanger\">Stop</span> <span class='ugcSub'>small</span> <font color=#4183F5>blue</font>");
        let colours: Vec<_> = lines[0].iter().map(|s| (s.text.as_str(), s.colour, s.small)).collect();
        assert_eq!(colours[0], ("Stop", Some(DANGER), false));
        assert_eq!(colours[2], ("small", Some(SUB), true));
        assert_eq!(colours[4], ("blue", Some([0x41, 0x83, 0xf5]), false));
    }

    #[test]
    fn markdown_as_wallpaper_engine_reads_it() {
        let lines = parse("**bold** *it* ~~old~~ [site](www.example.com)\n2 * 3 * 4 \\*as is\\*");
        assert!(lines[0][0].bold && lines[0][2].italic && lines[0][4].strike);
        assert_eq!(lines[0][6].link.as_deref(), Some("https://www.example.com"));
        assert_eq!(lines[1], [span("2 * 3 * 4 *as is*")]);
    }

    #[test]
    fn only_safe_addresses_open() {
        for good in ["http://a.b/c?d=%20#e", "https://example.com", "mailto:me@example.com"] {
            assert_eq!(address(good).as_deref(), Some(good));
        }
        assert_eq!(
            address("steam://url/CommunityFilePage/123").as_deref(),
            Some("https://steamcommunity.com/sharedfiles/filedetails/?id=123")
        );
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "steam://run/1",
            "https://me:pw@a.b",
            "https://a b",
            "https://",
            "mailto:a@b.c?subject=x",
            "cmd.exe",
            "--help",
            "https://a.b/\"x",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
        // A link that may not open stays as the words it is.
        assert_eq!(parse("[x](file:///y)"), [vec![span("[x](file:///y)")]]);
        assert_eq!(parse("<a href='file:///y'>x</a>"), [vec![span("x")]]);
    }

    #[test]
    fn broken_html_does_no_harm() {
        assert_eq!(words(&parse("<img src=\"x.gif\" />")), "");
        assert_eq!(words(&parse("3 < 5 &amp; 6 &#x41; &bogus; &")), "3 < 5 & 6 A &bogus; &");
        assert_eq!(words(&parse("a <b unfinished")), "a");
        assert_eq!(words(&parse("<a href='x>y'>z</a>")), "z");
        assert_eq!(words(&parse("</b></a>é<р>")), "é<р>");
    }

    #[test]
    fn chinese_goes_and_the_link_stays() {
        let lines = without_chinese(parse("<a href='https://pixiv.net/u'><big><b>点此跳转至Pixiv（Redirect to Pixiv）"));
        assert_eq!(words(&lines), "Pixiv Redirect to Pixiv");
        assert_eq!(lines[0][0].link.as_deref(), Some("https://pixiv.net/u"));
        assert_eq!(words(&without_chinese(parse("中文说明<br>。<br>Boom（）"))), "Boom（）");
    }
}
