use bookshelf_core::{manual as core_manual, shortcuts as core_shortcuts};

const MANUAL_MD: &str = include_str!("../../MANUAL.md");

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Manual {
    pub intro: String,
    pub contents: Vec<ManualEntry>,
    pub sections: Vec<ManualSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ManualEntry {
    pub title: String,
    pub anchor: String,
    pub nested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ManualSection {
    pub anchor: String,
    pub markdown: String,
}

#[uniffi::export]
pub fn manual() -> Manual {
    let platform = if cfg!(target_os = "macos") {
        Platform::Mac
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    };
    manual_for(platform)
}

#[uniffi::export]
pub fn manual_for(platform: Platform) -> Manual {
    let m = core_manual::manual_for(MANUAL_MD, platform.into());
    Manual {
        intro: m.intro,
        contents: m
            .contents
            .into_iter()
            .map(|e| ManualEntry {
                title: e.title,
                anchor: e.anchor,
                nested: e.nested,
            })
            .collect(),
        sections: m
            .sections
            .into_iter()
            .map(|s| ManualSection {
                anchor: s.anchor,
                markdown: s.markdown,
            })
            .collect(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Platform {
    Linux,
    Mac,
    Windows,
}

impl From<Platform> for core_shortcuts::Platform {
    fn from(p: Platform) -> Self {
        match p {
            Platform::Linux => Self::Linux,
            Platform::Mac => Self::Mac,
            Platform::Windows => Self::Windows,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ShortcutGroup {
    pub title: String,
    pub items: Vec<Shortcut>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Shortcut {
    pub title: String,
    pub accel: Accel,
    pub also: Vec<Accel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Accel {
    Gtk { accelerator: String },
    Keys { combo: KeyCombo },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct KeyCombo {
    pub key: ShortcutKey,
    pub command: bool,
    pub control: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ShortcutKey {
    Character { text: String },
    Return,
    Escape,
    Function { number: u8 },
}

impl From<core_shortcuts::Accel> for Accel {
    fn from(a: core_shortcuts::Accel) -> Self {
        use core_shortcuts::Key as K;
        match a {
            core_shortcuts::Accel::Gtk(accelerator) => Accel::Gtk { accelerator },
            core_shortcuts::Accel::Keys(k) => Accel::Keys {
                combo: KeyCombo {
                    key: match k.key {
                        K::Char(c) => ShortcutKey::Character {
                            text: c.to_string(),
                        },
                        K::Return => ShortcutKey::Return,
                        K::Escape => ShortcutKey::Escape,
                        K::F(number) => ShortcutKey::Function { number },
                    },
                    command: k.command,
                    control: k.control,
                    shift: k.shift,
                },
            },
        }
    }
}

#[uniffi::export]
pub fn shortcuts(platform: Platform) -> Vec<ShortcutGroup> {
    core_shortcuts::shortcuts(platform.into())
        .into_iter()
        .map(|g| ShortcutGroup {
            title: g.title,
            items: g
                .items
                .into_iter()
                .map(|s| Shortcut {
                    title: s.title,
                    accel: s.accel.into(),
                    also: s.also.into_iter().map(Accel::from).collect(),
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_is_built_in() {
        let m = manual();
        assert!(m.intro.starts_with("# Bookshelf"));
        assert!(m.contents.len() > 10);
        for entry in &m.contents {
            assert!(
                m.sections.iter().any(|s| s.anchor == entry.anchor),
                "{}",
                entry.anchor
            );
        }
        assert!(m.contents.iter().any(|e| e.nested));
    }

    #[test]
    fn each_platform_has_its_own_manual() {
        let text = |m: &Manual| {
            let mut all = m.intro.clone();
            for s in &m.sections {
                all.push_str(&s.markdown);
            }
            all
        };
        let mac = manual_for(Platform::Mac);
        let windows = manual_for(Platform::Windows);
        let linux = manual_for(Platform::Linux);
        for m in [&mac, &windows, &linux] {
            assert!(m.intro.starts_with("# Bookshelf"));
            assert!(!text(m).contains("<!--"));
            assert_eq!(m.contents, linux.contents);
        }
        assert!(text(&mac).contains("**⌘N**"));
        assert!(!text(&mac).contains("Ctrl+"));
        assert!(text(&windows).contains("**Ctrl+E**"));
        assert!(text(&windows).contains("%LOCALAPPDATA%"));
        assert!(text(&linux).contains("~/.local/share/bookshelf"));
        let built_for = if cfg!(target_os = "macos") {
            mac
        } else if cfg!(windows) {
            windows
        } else {
            linux
        };
        assert_eq!(manual(), built_for);
    }

    fn find(platform: Platform, title: &str) -> Accel {
        shortcuts(platform)
            .into_iter()
            .flat_map(|g| g.items)
            .find(|s| s.title == title)
            .map(|s| s.accel)
            .unwrap_or_else(|| panic!("no {title}"))
    }

    fn combo(key: ShortcutKey, command: bool, control: bool, shift: bool) -> Accel {
        Accel::Keys {
            combo: KeyCombo {
                key,
                command,
                control,
                shift,
            },
        }
    }

    fn ch(c: &str) -> ShortcutKey {
        ShortcutKey::Character { text: c.into() }
    }

    #[test]
    fn shortcuts_per_platform() {
        assert_eq!(
            find(Platform::Linux, "Bold"),
            Accel::Gtk {
                accelerator: "<Control>b".into()
            }
        );
        assert_eq!(
            find(Platform::Mac, "Bold"),
            combo(ch("b"), true, false, false)
        );
        assert_eq!(
            find(Platform::Windows, "Bold"),
            combo(ch("b"), false, true, false)
        );
        assert_eq!(
            find(Platform::Mac, "Focus mode"),
            combo(ch("f"), true, false, true)
        );
        assert_eq!(
            find(Platform::Mac, "Write or edit your summary"),
            combo(ShortcutKey::Return, true, false, false)
        );
        assert_eq!(
            find(Platform::Windows, "Full screen"),
            combo(ShortcutKey::Function { number: 11 }, false, false, false)
        );
        let full_screen = shortcuts(Platform::Windows)
            .into_iter()
            .flat_map(|g| g.items)
            .find(|s| s.title == "Full screen")
            .unwrap();
        assert_eq!(
            full_screen.also,
            [combo(ShortcutKey::Return, false, true, true)]
        );
        assert!(shortcuts(Platform::Mac)
            .iter()
            .chain(&shortcuts(Platform::Linux))
            .flat_map(|g| &g.items)
            .all(|s| s.also.is_empty()));
        assert_eq!(
            find(Platform::Windows, "Leave full screen"),
            combo(ShortcutKey::Escape, false, false, false)
        );
        assert_eq!(
            find(Platform::Mac, "User manual"),
            combo(ch("?"), true, false, false)
        );
        let mac = shortcuts(Platform::Mac);
        assert!(mac
            .iter()
            .flat_map(|g| &g.items)
            .all(|s| s.title != "Keyboard shortcuts"));
        assert_eq!(mac[0].title, "Your shelves");
    }
}
