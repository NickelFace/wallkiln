// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! words.rs — names and labels without Chinese.
//!
//! Many Workshop wallpapers name their settings in Chinese and, in the same
//! text, in English. Only the other language is shown; nothing is translated,
//! and the wallpaper's files stay as they are.

fn is_chinese(c: char) -> bool {
    matches!(c,
        '\u{2e80}'..='\u{2fdf}' // radicals
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}')
}

/// Its punctuation and full-width letters, which mean nothing without it.
pub(super) fn goes_with_chinese(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ffef}')
}

pub fn has_chinese(text: &str) -> bool {
    text.chars().any(is_chinese)
}

/// Whether anything is left to read: a word, not only "v1" or "(%)".
fn says_something(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphabetic()).count() >= 3
}

/// The parts of a text (its lines) without those in Chinese. A part in both
/// languages keeps the other one. `None` when nothing readable is left.
pub fn without_chinese<'a>(parts: impl Iterator<Item = &'a str> + Clone) -> Option<String> {
    let join = |words: Vec<String>| words.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    let whole = join(parts.clone().filter(|p| !has_chinese(p)).map(str::to_owned).collect());
    if says_something(&whole) {
        return Some(whole);
    }
    let strip = |p: &str| p.chars().map(|c| if is_chinese(c) || goes_with_chinese(c) { ' ' } else { c }).collect::<String>();
    let rest = join(parts.map(strip).collect());
    let rest = rest.trim_matches(|c: char| !c.is_alphanumeric() && !"()%?!".contains(c)).to_owned();
    says_something(&rest).then_some(rest)
}

/// The name a wallpaper is listed under.
pub fn title(own: &str, folder: &str) -> String {
    if !has_chinese(own) {
        return own.to_owned();
    }
    without_chinese(std::iter::once(own)).unwrap_or_else(|| {
        if has_chinese(folder) {
            "Wallpaper".into()
        } else {
            format!("Wallpaper {folder}")
        }
    })
}

/// The name of a setting as words: `backgroundColor`, `background_color` and
/// `backgroundcolor` give "Background color".
pub fn readable(name: &str) -> String {
    const ENDS: [&str; 12] =
        ["color", "colour", "size", "speed", "position", "opacity", "volume", "image", "video", "width", "height", "sensitivity"];
    let mut spaced = String::new();
    let mut before = ' ';
    for c in name.chars() {
        if c.is_uppercase() && before.is_lowercase() {
            spaced.push(' ');
        }
        spaced.push(if c == '_' || c == '-' { ' ' } else { c });
        before = c;
    }
    let mut words = Vec::new();
    for word in spaced.to_lowercase().split_whitespace() {
        match ENDS.iter().find_map(|end| word.strip_suffix(end).filter(|start| start.len() > 2).map(|start| (start, *end))) {
            Some((start, end)) => words.extend([start.to_owned(), end.to_owned()]),
            None => words.push(word.to_owned()),
        }
    }
    let text = words.join(" ");
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_language_of_a_label_is_kept() {
        let of = |parts: &[&str]| without_chinese(parts.iter().copied());
        assert_eq!(of(&["半径(%)", "radius(%)"]).as_deref(), Some("radius(%)"));
        assert_eq!(of(&["24小时制", "24-hour?"]).as_deref(), Some("24-hour?"));
        assert_eq!(of(&["弹跳次数 Number of bounces", ""]).as_deref(), Some("Number of bounces"));
        assert_eq!(of(&["背景颜色"]), None);
        assert_eq!(of(&["时间-X(%)"]), None);
    }

    #[test]
    fn titles_lose_chinese_only() {
        assert_eq!(title("麻匪 Dock2 多组件交互壁纸 Component module", "3599498791"), "Dock2 Component module");
        assert_eq!(title("天空系列v1", "876580364"), "Wallpaper 876580364");
        assert_eq!(title("天空系列v1", "天空系列v1"), "Wallpaper");
        for other in ["락킷걸 ROCKIT GIRL", "Снежная ночь", "• Rainy Day", "v1"] {
            assert_eq!(title(other, "1"), other);
        }
    }

    #[test]
    fn names_become_words() {
        assert_eq!(readable("backgroundcolor"), "Background color");
        assert_eq!(readable("clockFontSize"), "Clock font size");
        assert_eq!(readable("show_time"), "Show time");
        assert_eq!(readable("size"), "Size");
        assert_eq!(readable(""), "");
    }
}
