#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Mac,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutGroup {
    pub title: String,
    pub items: Vec<Shortcut>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub title: String,
    pub accel: Accel,
    pub also: Vec<Accel>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accel {
    Gtk(String),
    Keys(KeyCombo),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombo {
    pub key: Key,
    pub command: bool,
    pub control: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Return,
    Escape,
    F(u8),
}

pub fn shortcuts(platform: Platform) -> Vec<ShortcutGroup> {
    TABLE
        .iter()
        .map(|(title, rows)| ShortcutGroup {
            title: title.to_string(),
            items: rows
                .iter()
                .filter_map(|row| {
                    let (accel, also) = match platform {
                        Platform::Linux => (Accel::Gtk(row.linux?.to_string()), None),
                        Platform::Mac => (Accel::Keys(row.mac?), None),
                        Platform::Windows => (Accel::Keys(row.windows?), row.windows_also),
                    };
                    Some(Shortcut {
                        title: row.title.to_string(),
                        accel,
                        also: also.into_iter().map(Accel::Keys).collect(),
                    })
                })
                .collect(),
        })
        .filter(|group| !group.items.is_empty())
        .collect()
}

pub fn key_label(platform: Platform, accel: &Accel) -> String {
    match accel {
        Accel::Gtk(gtk) => gtk_label(gtk),
        Accel::Keys(k) if platform == Platform::Mac => {
            let mut s = String::new();
            for (on, mark) in [(k.control, '⌃'), (k.shift, '⇧'), (k.command, '⌘')] {
                if on {
                    s.push(mark);
                }
            }
            s + &key_name(k.key, "↩")
        }
        Accel::Keys(k) => {
            let mut s = String::new();
            for (on, name) in [(k.control, "Ctrl+"), (k.shift, "Shift+")] {
                if on {
                    s.push_str(name);
                }
            }
            s + &key_name(k.key, "Enter")
        }
    }
}

pub fn keys_label(platform: Platform, shortcut: &Shortcut) -> String {
    std::iter::once(&shortcut.accel)
        .chain(&shortcut.also)
        .map(|accel| key_label(platform, accel))
        .collect::<Vec<_>>()
        .join(" or ")
}

fn key_name(key: Key, enter: &str) -> String {
    match key {
        Key::Char(c) => c.to_uppercase().collect(),
        Key::Return => enter.to_string(),
        Key::Escape => "Esc".to_string(),
        Key::F(n) => format!("F{n}"),
    }
}

fn gtk_label(accel: &str) -> String {
    let mut rest = accel;
    let mut s = String::new();
    while let Some((modifier, after)) = rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
        s.push_str(match modifier {
            "Control" | "Primary" => "Ctrl+",
            "Shift" => "Shift+",
            "Alt" => "Alt+",
            other => other,
        });
        rest = after;
    }
    let key = match rest {
        "comma" => ",".to_string(),
        "question" => "?".to_string(),
        "slash" => "/".to_string(),
        "Escape" => "Esc".to_string(),
        "Return" => "Enter".to_string(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_string(),
    };
    s + &key
}

struct Row {
    title: &'static str,
    linux: Option<&'static str>,
    mac: Option<KeyCombo>,
    windows: Option<KeyCombo>,
    windows_also: Option<KeyCombo>,
}

impl Row {
    const fn or_on_windows(self, combo: KeyCombo) -> Row {
        Row {
            windows_also: Some(combo),
            ..self
        }
    }
}

const fn row(
    title: &'static str,
    linux: Option<&'static str>,
    mac: Option<KeyCombo>,
    windows: Option<KeyCombo>,
) -> Row {
    Row {
        title,
        linux,
        mac,
        windows,
        windows_also: None,
    }
}

const fn combo(key: Key, command: bool, control: bool, shift: bool) -> KeyCombo {
    KeyCombo {
        key,
        command,
        control,
        shift,
    }
}

const fn cmd(key: Key) -> Option<KeyCombo> {
    Some(combo(key, true, false, false))
}

const fn ctrl(key: Key) -> Option<KeyCombo> {
    Some(combo(key, false, true, false))
}

const fn bare(key: Key) -> Option<KeyCombo> {
    Some(combo(key, false, false, false))
}

const fn ch(c: char) -> Key {
    Key::Char(c)
}

const TABLE: &[(&str, &[Row])] = &[
    (
        "Your shelves",
        &[
            row("Reading", Some("1"), cmd(ch('1')), ctrl(ch('1'))),
            row("Finished", Some("2"), cmd(ch('2')), ctrl(ch('2'))),
            row("Eventually", Some("3"), cmd(ch('3')), ctrl(ch('3'))),
            row(
                "Add a book",
                Some("<Control>n"),
                cmd(ch('n')),
                ctrl(ch('n')),
            ),
            row(
                "Search your shelves",
                Some("<Control>f"),
                cmd(ch('f')),
                ctrl(ch('f')),
            ),
            row(
                "Settings",
                Some("<Control>comma"),
                cmd(ch(',')),
                ctrl(ch(',')),
            ),
        ],
    ),
    (
        "A book's page",
        &[
            row(
                "Write or edit your summary",
                Some("e"),
                cmd(Key::Return),
                ctrl(ch('e')),
            ),
            row("Read your summary", Some("r"), cmd(ch('r')), ctrl(ch('r'))),
        ],
    ),
    (
        "Writing",
        &[
            row(
                "Save now (it also saves as you type)",
                Some("<Control>s"),
                cmd(ch('s')),
                ctrl(ch('s')),
            ),
            row("Bold", Some("<Control>b"), cmd(ch('b')), ctrl(ch('b'))),
            row("Italic", Some("<Control>i"), cmd(ch('i')), ctrl(ch('i'))),
            row("Link", None, cmd(ch('k')), ctrl(ch('k'))),
            row(
                "Focus mode",
                Some("<Control>f"),
                Some(combo(ch('f'), true, false, true)),
                Some(combo(ch('f'), false, true, true)),
            ),
        ],
    ),
    (
        "Writing and reading",
        &[
            row(
                "Full screen",
                Some("F11"),
                Some(combo(ch('f'), true, true, false)),
                bare(Key::F(11)),
            )
            .or_on_windows(combo(Key::Return, false, true, true)),
            row(
                "Leave full screen",
                Some("Escape"),
                bare(Key::Escape),
                bare(Key::Escape),
            ),
        ],
    ),
    (
        "Help",
        &[
            row("User manual", Some("F1"), cmd(ch('?')), bare(Key::F(1))),
            row(
                "Keyboard shortcuts",
                Some("<Control>question"),
                None,
                ctrl(ch('?')),
            ),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn find(platform: Platform, title: &str) -> Option<Accel> {
        shortcuts(platform)
            .into_iter()
            .flat_map(|g| g.items)
            .find(|s| s.title == title)
            .map(|s| s.accel)
    }

    fn keys(platform: Platform, title: &str) -> KeyCombo {
        match find(platform, title) {
            Some(Accel::Keys(k)) => k,
            other => panic!("{title}: {other:?}"),
        }
    }

    #[test]
    fn linux_uses_gtk_accelerators() {
        let groups = shortcuts(Platform::Linux);
        let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Your shelves",
                "A book's page",
                "Writing",
                "Writing and reading",
                "Help"
            ]
        );
        assert_eq!(
            find(Platform::Linux, "Settings"),
            Some(Accel::Gtk("<Control>comma".into()))
        );
        assert_eq!(find(Platform::Linux, "Link"), None);
        for item in groups.iter().flat_map(|g| &g.items) {
            assert!(matches!(item.accel, Accel::Gtk(_)), "{}", item.title);
        }
    }

    #[test]
    fn mac_uses_command() {
        assert_eq!(
            keys(Platform::Mac, "Write or edit your summary"),
            combo(Key::Return, true, false, false)
        );
        assert_eq!(
            keys(Platform::Mac, "Focus mode"),
            combo(ch('f'), true, false, true)
        );
        assert_eq!(
            keys(Platform::Mac, "Full screen"),
            combo(ch('f'), true, true, false)
        );
        assert_eq!(
            keys(Platform::Mac, "User manual"),
            combo(ch('?'), true, false, false)
        );
        assert_eq!(find(Platform::Mac, "Keyboard shortcuts"), None);
        assert_eq!(
            keys(Platform::Mac, "Link"),
            combo(ch('k'), true, false, false)
        );
    }

    #[test]
    fn windows_uses_ctrl_and_function_keys() {
        assert_eq!(
            keys(Platform::Windows, "Write or edit your summary"),
            combo(ch('e'), false, true, false)
        );
        assert_eq!(
            keys(Platform::Windows, "Full screen"),
            combo(Key::F(11), false, false, false)
        );
        assert_eq!(
            keys(Platform::Windows, "User manual"),
            combo(Key::F(1), false, false, false)
        );
        assert_eq!(
            keys(Platform::Windows, "Keyboard shortcuts"),
            combo(ch('?'), false, true, false)
        );
        for item in shortcuts(Platform::Windows).iter().flat_map(|g| &g.items) {
            assert!(
                matches!(item.accel, Accel::Keys(k) if !k.command),
                "{}",
                item.title
            );
        }
    }

    #[test]
    fn labels_read_as_each_platform_writes_keys() {
        let label = |p, title| key_label(p, &find(p, title).unwrap());
        assert_eq!(label(Platform::Mac, "Reading"), "⌘1");
        assert_eq!(label(Platform::Mac, "Write or edit your summary"), "⌘↩");
        assert_eq!(label(Platform::Mac, "Settings"), "⌘,");
        assert_eq!(label(Platform::Mac, "Focus mode"), "⇧⌘F");
        assert_eq!(label(Platform::Mac, "Full screen"), "⌃⌘F");
        assert_eq!(label(Platform::Mac, "Leave full screen"), "Esc");
        assert_eq!(label(Platform::Mac, "User manual"), "⌘?");
        assert_eq!(label(Platform::Windows, "Reading"), "Ctrl+1");
        assert_eq!(
            label(Platform::Windows, "Write or edit your summary"),
            "Ctrl+E"
        );
        assert_eq!(label(Platform::Windows, "Focus mode"), "Ctrl+Shift+F");
        assert_eq!(label(Platform::Windows, "Full screen"), "F11");
        assert_eq!(label(Platform::Windows, "Leave full screen"), "Esc");
        assert_eq!(label(Platform::Windows, "Keyboard shortcuts"), "Ctrl+?");
        assert_eq!(label(Platform::Linux, "Reading"), "1");
        assert_eq!(label(Platform::Linux, "Write or edit your summary"), "E");
        assert_eq!(label(Platform::Linux, "Add a book"), "Ctrl+N");
        assert_eq!(label(Platform::Linux, "Settings"), "Ctrl+,");
        assert_eq!(label(Platform::Linux, "Keyboard shortcuts"), "Ctrl+?");
        assert_eq!(label(Platform::Linux, "Leave full screen"), "Esc");
        assert_eq!(label(Platform::Linux, "Full screen"), "F11");
        assert_eq!(
            key_label(
                Platform::Linux,
                &Accel::Gtk("<Control><Shift>Return".into())
            ),
            "Ctrl+Shift+Enter"
        );
        assert_eq!(
            key_label(
                Platform::Windows,
                &Accel::Keys(combo(Key::Return, false, true, true))
            ),
            "Ctrl+Shift+Enter"
        );
    }

    #[test]
    fn windows_has_a_second_full_screen_key() {
        let all = |p| -> Vec<Shortcut> { shortcuts(p).into_iter().flat_map(|g| g.items).collect() };
        let windows = all(Platform::Windows);
        let full = windows.iter().find(|s| s.title == "Full screen").unwrap();
        let enter = Accel::Keys(combo(Key::Return, false, true, true));
        assert_eq!(full.also, std::slice::from_ref(&enter));
        assert_eq!(
            keys_label(Platform::Windows, full),
            "F11 or Ctrl+Shift+Enter"
        );
        for other in windows.iter().filter(|s| s.title != "Full screen") {
            assert!(other.also.is_empty(), "{}", other.title);
            assert_ne!(other.accel, enter, "{}", other.title);
            assert_ne!(other.accel, full.accel, "{}", other.title);
        }
        for p in [Platform::Linux, Platform::Mac] {
            for s in all(p) {
                assert!(s.also.is_empty(), "{}", s.title);
                assert_eq!(keys_label(p, &s), key_label(p, &s.accel));
            }
        }
    }

    #[test]
    fn every_platform_lists_the_same_actions_in_the_same_order() {
        let titles = |p| -> Vec<String> {
            shortcuts(p)
                .into_iter()
                .flat_map(|g| g.items)
                .map(|s| s.title)
                .filter(|t| t != "Link" && t != "Keyboard shortcuts")
                .collect()
        };
        assert_eq!(titles(Platform::Linux), titles(Platform::Mac));
        assert_eq!(titles(Platform::Linux), titles(Platform::Windows));
    }
}
