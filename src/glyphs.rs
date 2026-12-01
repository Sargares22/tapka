//! Built-in icons, compiled into the binary. An item's `icon` may name one of them without an
//! extension: `"icon": "snip"`. All of them are drawn for the project, in `currentColor`. There
//! are no marks of other products here: a program's picture comes from the program itself.

const GLYPHS: [(&str, &str); 33] = [
    ("snip", include_str!("../glyphs/snip.svg")),
    ("paste", include_str!("../glyphs/paste.svg")),
    ("copy", include_str!("../glyphs/copy.svg")),
    ("undo", include_str!("../glyphs/undo.svg")),
    ("redo", include_str!("../glyphs/redo.svg")),
    ("select-all", include_str!("../glyphs/select-all.svg")),
    ("mic", include_str!("../glyphs/mic.svg")),
    ("tasks", include_str!("../glyphs/tasks.svg")),
    ("desktop", include_str!("../glyphs/desktop.svg")),
    ("folder", include_str!("../glyphs/folder.svg")),
    ("gear", include_str!("../glyphs/gear.svg")),
    ("keyboard", include_str!("../glyphs/keyboard.svg")),
    ("terminal", include_str!("../glyphs/terminal.svg")),
    ("chat", include_str!("../glyphs/chat.svg")),
    ("browser", include_str!("../glyphs/browser.svg")),
    ("clipboard", include_str!("../glyphs/clipboard.svg")),
    ("emoji", include_str!("../glyphs/emoji.svg")),
    ("volumeup", include_str!("../glyphs/volumeup.svg")),
    ("volumedown", include_str!("../glyphs/volumedown.svg")),
    ("mute", include_str!("../glyphs/mute.svg")),
    ("playpause", include_str!("../glyphs/playpause.svg")),
    ("nexttrack", include_str!("../glyphs/nexttrack.svg")),
    ("shift", include_str!("../glyphs/shift.svg")),
    ("ctrl", include_str!("../glyphs/ctrl.svg")),
    ("alt", include_str!("../glyphs/alt.svg")),
    ("space", include_str!("../glyphs/space.svg")),
    ("esc", include_str!("../glyphs/esc.svg")),
    ("left", include_str!("../glyphs/left.svg")),
    ("right", include_str!("../glyphs/right.svg")),
    ("up", include_str!("../glyphs/up.svg")),
    ("down", include_str!("../glyphs/down.svg")),
    ("spacebar", include_str!("../glyphs/spacebar.svg")),
    ("fullscreen", include_str!("../glyphs/fullscreen.svg")),
];

/// The SVG text of a built-in icon, or `None` if there is no such name. It is drawn in
/// `currentColor`, so it takes the ink of the theme in the capsule and in the settings window.
pub fn builtin(name: &str) -> Option<&'static str> {
    GLYPHS.iter().find(|(n, _)| *n == name).map(|(_, svg)| *svg)
}

/// The names of all built-in icons, in the order the settings window offers them.
pub fn names() -> impl Iterator<Item = &'static str> {
    GLYPHS.iter().map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_is_an_svg_in_the_ink_of_the_page() {
        for (name, _) in GLYPHS {
            let svg = builtin(name).unwrap();
            assert!(svg.trim_start().starts_with("<svg"), "{name}");
            assert!(svg.contains("currentColor"), "{name}");
            assert!(!svg.contains("<script"), "{name}");
        }
        assert!(builtin("snip.svg").is_none());
        assert!(builtin("nope").is_none());
    }
}