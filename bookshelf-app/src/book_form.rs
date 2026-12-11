use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use bookshelf_core::edits::{self, BookEdit, BookField, CoverEdit};
use bookshelf_core::models::Book;
use bookshelf_core::{covers, db};
use gtk::{gio, glib};

use crate::{cover_picture, friendly, load_cover, on_thread, Ctx};

const COVER: (i32, i32) = (112, 168);
const IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/gif", "image/webp"];

#[derive(Clone)]
enum Cover {
    Keep,
    Remove,
    File(PathBuf),
}

struct Fields {
    title: adw::EntryRow,
    subtitle: adw::EntryRow,
    author: adw::EntryRow,
    publisher: adw::EntryRow,
    year: adw::EntryRow,
    pages: adw::EntryRow,
    isbn: adw::EntryRow,
    about: gtk::TextView,
}

pub(crate) fn open(
    ctx: &Rc<Ctx>,
    near: &impl IsA<gtk::Widget>,
    editor: &str,
    book: Option<&Book>,
    on_saved: impl Fn(Book) + 'static,
) {
    let editing = book.is_some();
    let heading = if editing {
        "Edit details"
    } else {
        "Add the book by hand"
    };
    let edited = |field: BookField| book.is_some_and(|b| b.edited.contains(field));
    let row = |title: &str, field: BookField, value: Option<String>| {
        let title = if edited(field) {
            format!("{title} · edited")
        } else {
            title.to_owned()
        };
        adw::EntryRow::builder()
            .title(title)
            .text(value.unwrap_or_default())
            .build()
    };
    let fields = Fields {
        title: row("Title", BookField::Title, book.map(|b| b.title.clone())),
        subtitle: row(
            "Subtitle",
            BookField::Subtitle,
            book.and_then(|b| b.subtitle.clone()),
        ),
        author: row(
            "Author",
            BookField::Author,
            book.and_then(|b| b.author.clone()),
        ),
        publisher: row(
            "Publisher",
            BookField::Publisher,
            book.and_then(|b| b.publisher.clone()),
        ),
        year: row(
            "Year",
            BookField::PublishedDate,
            book.and_then(|b| b.published_date.clone()),
        ),
        pages: row(
            "Pages",
            BookField::PageCount,
            book.and_then(|b| b.page_count).map(|n| n.to_string()),
        ),
        isbn: row("ISBN", BookField::Isbn, book.and_then(|b| b.isbn.clone())),
        about: gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .top_margin(10)
            .bottom_margin(10)
            .left_margin(12)
            .right_margin(12)
            .height_request(120)
            .build(),
    };
    fields.pages.set_input_purpose(gtk::InputPurpose::Digits);
    fields.year.set_input_purpose(gtk::InputPurpose::Digits);
    if let Some(text) = book.and_then(|b| b.description.as_deref()) {
        fields.about.buffer().set_text(text);
    }
    let about_title = if edited(BookField::Description) {
        "About this book · edited"
    } else {
        "About this book"
    };
    fields
        .about
        .update_property(&[gtk::accessible::Property::Label(about_title)]);

    let details = adw::PreferencesGroup::builder().hexpand(true).build();
    for entry in [
        &fields.title,
        &fields.subtitle,
        &fields.author,
        &fields.publisher,
        &fields.year,
        &fields.pages,
        &fields.isbn,
    ] {
        details.add(entry);
    }

    let cover_choice = Rc::new(RefCell::new(Cover::Keep));
    let picture = match book {
        Some(b) => cover_picture(ctx, b, COVER.0, COVER.1),
        None => cover_picture_blank(),
    };
    picture.set_halign(gtk::Align::Center);
    picture.update_property(&[gtk::accessible::Property::Label("Cover")]);
    let has_cover = book.is_some_and(|b| b.cover_path.is_some());
    let cover_title = if edited(BookField::Cover) {
        "Cover · edited"
    } else {
        "Cover"
    };
    let choose = gtk::Button::builder()
        .label("Choose image…")
        .tooltip_text("A JPEG, PNG, GIF or WebP file")
        .build();
    let no_cover = gtk::Button::builder()
        .label("No cover")
        .sensitive(has_cover)
        .css_classes(["flat"])
        .build();
    let cover_col = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .valign(gtk::Align::Start)
        .build();
    cover_col.append(
        &gtk::Label::builder()
            .label(cover_title)
            .css_classes(["dim-label", "caption-heading"])
            .build(),
    );
    cover_col.append(&picture);
    cover_col.append(&choose);
    cover_col.append(&no_cover);

    let top = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(24)
        .build();
    top.append(&cover_col);
    top.append(&details);

    let about_frame = gtk::ScrolledWindow::builder()
        .child(&fields.about)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(120)
        .max_content_height(240)
        .propagate_natural_height(true)
        .css_classes(["form-text"])
        .build();
    let about_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    about_box.append(
        &gtk::Label::builder()
            .label(about_title)
            .xalign(0.0)
            .css_classes(["dim-label", "caption-heading"])
            .build(),
    );
    about_box.append(&about_frame);

    let error = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .visible(false)
        .css_classes(["error"])
        .build();
    let cancel = gtk::Button::builder().label("Cancel").build();
    let save = gtk::Button::builder()
        .label(if editing { "Save" } else { "Add" })
        .build();
    save.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&save);

    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(16)
        .margin_top(6)
        .margin_bottom(20)
        .margin_start(20)
        .margin_end(20)
        .build();
    if editing {
        column.append(&muted(
            "Changes this book for everyone who uses Bookshelf on this computer.",
        ));
    } else {
        column.append(&muted(
            "Only the title is needed. You can fill in the rest now or later.",
        ));
    }
    column.append(&top);
    column.append(&about_box);
    if editing {
        column.append(&muted(
            "Saving marks the book “Edited by you” and each changed detail “✎ Your edit”. \
             Nothing replaces them on its own: “Update from a source…” never ticks them, \
             and warns you before you replace one.",
        ));
    }
    column.append(&error);
    column.append(&buttons);

    let scroll = gtk::ScrolledWindow::builder()
        .child(&column)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scroll));
    let dialog = adw::Dialog::builder()
        .title(heading)
        .content_width(640)
        .child(&toolbar)
        .build();

    {
        let dialog = dialog.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(d) = dialog.upgrade() {
                d.close();
            }
        });
    }
    {
        let choice = cover_choice.clone();
        let picture = picture.clone();
        let no_cover_btn = no_cover.clone();
        no_cover.connect_clicked(move |_| {
            *choice.borrow_mut() = Cover::Remove;
            picture.set_paintable(None::<&gtk::gdk::Paintable>);
            no_cover_btn.set_sensitive(false);
        });
    }
    {
        let choice = cover_choice.clone();
        let picture = picture.clone();
        let no_cover = no_cover.clone();
        let error = error.clone();
        choose.connect_clicked(move |btn| {
            pick_image(btn, &choice, &picture, &no_cover, &error);
        });
    }

    let fields = Rc::new(fields);
    let on_saved = Rc::new(on_saved);
    let book_id = book.map(|b| b.id.clone());
    let editor = editor.to_owned();
    {
        let ctx = ctx.clone();
        let dialog = dialog.downgrade();
        let error = error.clone();
        save.connect_clicked(move |btn| {
            let edit = match form_edit(&fields) {
                Ok(edit) => edit,
                Err(message) => return show_error(&error, &message),
            };
            let cover = cover_choice.borrow().clone();
            let paths = ctx.paths.clone();
            let editor = editor.clone();
            let book_id = book_id.clone();
            let error = error.clone();
            let dialog = dialog.clone();
            let on_saved = on_saved.clone();
            let btn = btn.clone();
            btn.set_sensitive(false);
            glib::spawn_future_local(async move {
                let saved =
                    on_thread(move || save_book(&paths, &editor, book_id.as_deref(), edit, cover))
                        .await
                        .unwrap_or_else(|| Err("Couldn't save the book.".into()));
                btn.set_sensitive(true);
                match saved {
                    Ok(book) => {
                        if let Some(d) = dialog.upgrade() {
                            d.close();
                        }
                        on_saved(book);
                    }
                    Err(message) => show_error(&error, &message),
                }
            });
        });
    }

    dialog.present(Some(near));
}

fn cover_picture_blank() -> gtk::Picture {
    let picture = gtk::Picture::builder()
        .width_request(COVER.0)
        .height_request(COVER.1)
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Cover)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["cover"])
        .build();
    picture.set_size_request(COVER.0, COVER.1);
    picture
}

fn muted(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label", "form-note"])
        .build()
}

fn show_error(error: &gtk::Label, message: &str) {
    error.set_label(message);
    error.set_visible(true);
}

fn pick_image(
    near: &gtk::Button,
    choice: &Rc<RefCell<Cover>>,
    picture: &gtk::Picture,
    no_cover: &gtk::Button,
    error: &gtk::Label,
) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Images"));
    for mime in IMAGE_TYPES {
        filter.add_mime_type(mime);
    }
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title("Choose a cover image")
        .accept_label("Use This Image")
        .filters(&filters)
        .default_filter(&filter)
        .build();
    let window = near.root().and_downcast::<gtk::Window>();
    let choice = choice.clone();
    let picture = picture.clone();
    let no_cover = no_cover.clone();
    let error = error.clone();
    dialog.open(window.as_ref(), gio::Cancellable::NONE, move |picked| {
        let Some(path) = picked.ok().and_then(|f| f.path()) else {
            return;
        };
        let wanted = path.clone();
        glib::spawn_future_local(async move {
            let preview =
                gio::spawn_blocking(move || load_cover(&wanted, COVER.0 * 2, COVER.1 * 2)).await;
            match preview {
                Ok(Some(texture)) => {
                    error.set_visible(false);
                    picture.set_paintable(Some(&texture));
                    no_cover.set_sensitive(true);
                    *choice.borrow_mut() = Cover::File(path);
                }
                _ => show_error(
                    &error,
                    "Bookshelf can't open that image. Choose a JPEG, PNG, GIF or WebP file.",
                ),
            }
        });
    });
}

fn text_of(row: &adw::EntryRow) -> Option<String> {
    Some(row.text().to_string())
}

fn form_edit(fields: &Fields) -> Result<BookEdit, String> {
    let buffer = fields.about.buffer();
    let about = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string();
    Ok(BookEdit {
        title: fields.title.text().to_string(),
        subtitle: text_of(&fields.subtitle),
        author: text_of(&fields.author),
        publisher: text_of(&fields.publisher),
        published_date: text_of(&fields.year),
        page_count: pages_from(&fields.pages.text())?,
        isbn: text_of(&fields.isbn),
        description: Some(about),
        cover: CoverEdit::Keep,
    })
}

fn pages_from(text: &str) -> Result<Option<i64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<i64>()
        .map(Some)
        .map_err(|_| "Pages must be a whole number, like 272.".to_owned())
}

fn save_book(
    paths: &bookshelf_core::paths::AppPaths,
    editor: &str,
    book_id: Option<&str>,
    mut edit: BookEdit,
    cover: Cover,
) -> Result<Book, String> {
    edit.cover = match cover {
        Cover::Keep => CoverEdit::Keep,
        Cover::Remove => CoverEdit::Remove,
        Cover::File(path) => {
            CoverEdit::Image(covers::read_image_file(&path).map_err(|e| friendly(&e))?)
        }
    };
    let conn = db::open(&paths.db_path).map_err(|e| friendly(&e))?;
    match book_id {
        Some(id) => edits::edit_book(&conn, paths, editor, id, &edit),
        None => edits::add_book(&conn, paths, editor, &edit),
    }
    .map_err(|e| friendly(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_a_whole_number_or_blank() {
        assert_eq!(pages_from(""), Ok(None));
        assert_eq!(pages_from("  "), Ok(None));
        assert_eq!(pages_from(" 272 "), Ok(Some(272)));
        assert!(pages_from("272 pages").is_err());
        assert!(pages_from("2.5").is_err());
        assert_eq!(
            pages_from("0"),
            Ok(Some(0)),
            "the core refuses it, with its own words"
        );
    }
}
