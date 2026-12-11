use adw::prelude::*;
use bookshelf_core::models::{Marker, Provider};
use bookshelf_core::sources::SourceState;

pub(crate) fn marker(provider: Provider) -> Option<gtk::Box> {
    let shape = match provider.marker() {
        Marker::Dot => "marker-dot",
        Marker::Square => "marker-square",
        Marker::Outline => "marker-ring",
        Marker::Hidden => return None,
    };
    Some(
        gtk::Box::builder()
            .css_classes(["marker", shape])
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build(),
    )
}

fn pill_box() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Start)
        .css_classes(["source-pill"])
        .build()
}

fn pill_label(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).use_markup(false).build()
}

pub(crate) fn source_pill(provider: Provider, text: &str) -> gtk::Box {
    let pill = pill_box();
    if let Some(m) = marker(provider) {
        pill.append(&m);
    }
    pill.append(&pill_label(text));
    pill
}

pub(crate) fn edited_pill(words: &str) -> gtk::Box {
    let pill = pill_box();
    pill.add_css_class("filled");
    pill.append(
        &gtk::Image::builder()
            .icon_name("document-edit-symbolic")
            .pixel_size(12)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build(),
    );
    pill.append(&pill_label(words));
    pill
}

pub(crate) fn edited_pill_button(words: &str) -> gtk::Button {
    let name = history_button_name(words);
    let button = gtk::Button::builder()
        .child(&edited_pill(words))
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Start)
        .tooltip_text(&name)
        .css_classes(["flat", "pill-button"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&name)]);
    button
}

fn history_button_name(words: &str) -> String {
    format!("{words}. Show the edit history")
}

pub(crate) fn edited_badge(words: &str) -> gtk::Box {
    let badge = gtk::Box::builder()
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(6)
        .margin_end(6)
        .tooltip_text(words)
        .css_classes(["edited-badge"])
        .build();
    badge.append(
        &gtk::Image::builder()
            .icon_name("document-edit-symbolic")
            .pixel_size(12)
            .hexpand(true)
            .halign(gtk::Align::Center)
            .build(),
    );
    badge.update_property(&[gtk::accessible::Property::Label(words)]);
    badge
}

pub(crate) fn state_words(state: &SourceState) -> String {
    match state {
        SourceState::Searching => "Searching…".into(),
        SourceState::Found(n) => format!("Found {n}"),
        SourceState::NothingFound => "Nothing found".into(),
        SourceState::Skipped(why) => why.sentence().into(),
        SourceState::Unavailable(_) => "Unavailable".into(),
    }
}

pub(crate) fn status_pill(provider: Provider, state: &SourceState) -> gtk::Box {
    let pill = pill_box();
    if *state == SourceState::Searching {
        let spinner = gtk::Spinner::builder()
            .spinning(true)
            .width_request(10)
            .height_request(10)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        pill.append(&spinner);
    } else if let Some(m) = marker(provider) {
        pill.append(&m);
    }
    let name = pill_label(provider.name());
    name.add_css_class("pill-name");
    pill.append(&name);
    let words = pill_label(&state_words(state));
    words.add_css_class("pill-state");
    pill.append(&words);
    if let SourceState::Unavailable(e) = state {
        let why = e.user_message();
        pill.set_tooltip_text(Some(&why));
        words.update_property(&[gtk::accessible::Property::Description(&why)]);
    }
    pill
}

#[cfg(test)]
mod tests {
    use super::*;
    use bookshelf_core::sources::CantSearch;
    use bookshelf_core::Error;

    #[test]
    fn each_state_has_its_words() {
        let offline = Error::Invalid("offline".into());
        assert_eq!(state_words(&SourceState::Searching), "Searching…");
        assert_eq!(state_words(&SourceState::Found(6)), "Found 6");
        assert_eq!(state_words(&SourceState::NothingFound), "Nothing found");
        assert_eq!(
            state_words(&SourceState::Skipped(CantSearch::NeedsIsbn)),
            "Needs an ISBN"
        );
        assert_eq!(
            state_words(&SourceState::Unavailable(&offline)),
            "Unavailable"
        );
    }

    #[test]
    fn the_history_pill_says_what_it_opens() {
        assert_eq!(
            history_button_name("Multiple editors"),
            "Multiple editors. Show the edit history"
        );
    }
}
