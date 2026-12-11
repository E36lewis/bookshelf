use adw::prelude::*;
use bookshelf_core::history::{book_history, HistoryEntry};
use bookshelf_core::present;
use chrono::TimeZone;

use crate::{friendly, Ctx};

pub(crate) const TITLE: &str = "Edit history";

pub(crate) fn open(
    ctx: &Ctx,
    near: &impl IsA<gtk::Widget>,
    book_id: &str,
    viewer: &str,
    date_format: &str,
) {
    let body = match book_history(&ctx.conn, book_id, viewer) {
        Ok(entries) if entries.is_empty() => note("No changes are recorded for this book."),
        Ok(entries) => changes_list(&lines(&entries, date_format, &chrono::Local)).upcast(),
        Err(e) => note(&format!("Couldn't load the edit history. {}", friendly(&e))),
    };

    let close = gtk::Button::builder()
        .label("Close")
        .halign(gtk::Align::End)
        .build();
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_top(6)
        .margin_bottom(20)
        .margin_start(20)
        .margin_end(20)
        .build();
    column.append(&body);
    column.append(&close);

    let scroll = gtk::ScrolledWindow::builder()
        .child(&column)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scroll));
    let dialog = adw::Dialog::builder()
        .title(TITLE)
        .content_width(520)
        .child(&toolbar)
        .default_widget(&close)
        .focus_widget(&close)
        .build();
    {
        let dialog = dialog.downgrade();
        close.connect_clicked(move |_| {
            if let Some(d) = dialog.upgrade() {
                d.close();
            }
        });
    }
    dialog.present(Some(near));
}

fn lines<Tz: TimeZone>(
    entries: &[HistoryEntry],
    date_format: &str,
    tz: &Tz,
) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|entry| {
            let change = &entry.change;
            (
                present::change_line(&entry.who, change.kind, &change.fields.fields()),
                present::change_day(change.at, date_format, tz),
            )
        })
        .collect()
}

fn changes_list(lines: &[(String, String)]) -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    list.update_property(&[gtk::accessible::Property::Label("Changes, newest first")]);
    for (line, day) in lines {
        list.append(
            &adw::ActionRow::builder()
                .title(line)
                .subtitle(day)
                .use_markup(false)
                .build(),
        );
    }
    list
}

fn note(text: &str) -> gtk::Widget {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build()
        .upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bookshelf_core::edits::{BookField, EditedFields};
    use bookshelf_core::history::{BookChange, ChangeKind};
    use bookshelf_core::models::{Editor, Provider};
    use chrono::{FixedOffset, Utc};

    fn entry(who: Editor, kind: ChangeKind, fields: &str, at: &str) -> HistoryEntry {
        HistoryEntry {
            who,
            change: BookChange {
                user_id: None,
                kind,
                fields: EditedFields::from_stored(fields),
                at: at.parse::<chrono::DateTime<Utc>>().unwrap(),
            },
        }
    }

    #[test]
    fn each_change_is_a_line_and_a_local_day_in_order() {
        let entries = [
            entry(
                Editor::Named("Sam".into()),
                ChangeKind::Edited,
                "author,publisher",
                "2026-12-10T23:30:00Z",
            ),
            entry(
                Editor::You,
                ChangeKind::Updated(Provider::Inventaire),
                "cover",
                "2026-12-09T08:00:00Z",
            ),
            entry(
                Editor::You,
                ChangeKind::AddedByHand,
                "title",
                "2026-03-01T12:00:00Z",
            ),
        ];
        assert_eq!(
            entries[0].change.fields.fields(),
            [BookField::Author, BookField::Publisher]
        );
        let east = FixedOffset::east_opt(2 * 3600).unwrap();
        let shown = lines(&entries, "yyyy_mm_dd", &east);
        assert_eq!(
            shown,
            [
                (
                    "Sam changed author, publisher".to_owned(),
                    "2026-12-11".to_owned()
                ),
                (
                    "You took cover from Inventaire".to_owned(),
                    "2026-12-09".to_owned()
                ),
                (
                    "You added this book by hand".to_owned(),
                    "2026-03-01".to_owned()
                ),
            ]
        );
    }
}
