use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use bookshelf_core::edits::{BookField, FieldComparison};
use bookshelf_core::models::{Book, NewBook, Provider};
use bookshelf_core::{db, service};
use gtk::glib;

use crate::search::decode_thumbnail;
use crate::{cover_file_picture, friendly, on_thread, pills, sources_for, wrap, Ctx};

pub(crate) type Finder = Arc<
    dyn Fn(Provider) -> bookshelf_core::Result<Option<(NewBook, Vec<FieldComparison>)>>
        + Send
        + Sync,
>;

const THUMB: (i32, i32) = (34, 51);
const KEEP_WORDS: &str = "What you wrote there will be gone, though you can always edit it again.";

#[derive(Clone)]
struct Ui {
    ctx: Rc<Ctx>,
    user_id: String,
    book_id: String,
    finder: Finder,
    generation: Rc<Cell<u64>>,
    candidate: Rc<RefCell<Option<NewBook>>>,
    ticks: Rc<RefCell<Vec<(BookField, bool, gtk::CheckButton)>>>,
    stack: gtk::Stack,
    busy_text: gtk::Label,
    message: adw::StatusPage,
    found: gtk::Label,
    table: gtk::Grid,
    warning: gtk::Box,
    warning_text: gtk::Label,
    error: gtk::Label,
    go: gtk::Button,
    dialog: glib::WeakRef<adw::Dialog>,
}

pub(crate) fn open(
    ctx: &Rc<Ctx>,
    near: &impl IsA<gtk::Widget>,
    book: &Book,
    user_id: &str,
    on_updated: impl Fn(Book, Provider) + 'static,
) {
    let sources = sources_for(ctx, user_id);
    let paths = ctx.paths.clone();
    let book_id = book.id.clone();
    let finder: Finder = Arc::new(move |provider| {
        let conn = db::open(&paths.db_path)?;
        service::find_update(&conn, &sources, &book_id, provider)
    });
    open_with(ctx, near, book, user_id, finder, on_updated);
}

pub(crate) fn open_with(
    ctx: &Rc<Ctx>,
    near: &impl IsA<gtk::Widget>,
    book: &Book,
    user_id: &str,
    finder: Finder,
    on_updated: impl Fn(Book, Provider) + 'static,
) {
    let chips = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .accessible_role(gtk::AccessibleRole::Group)
        .build();
    chips.update_property(&[gtk::accessible::Property::Label("Compare with")]);
    let more_chips = wrap::wrap_box();
    let first_pick = if book.source().is_searchable() {
        book.source()
    } else {
        Provider::OpenLibrary
    };
    let mut buttons: Vec<(Provider, gtk::ToggleButton)> = vec![];
    for provider in Provider::ALL {
        let chip = gtk::ToggleButton::builder()
            .active(provider == first_pick)
            .build();
        chip.add_css_class("chip");
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .build();
        if let Some(m) = pills::marker(provider) {
            content.append(&m);
        }
        content.append(&gtk::Label::new(Some(provider.name())));
        chip.set_child(Some(&content));
        chip.update_property(&[gtk::accessible::Property::Label(provider.name())]);
        if let Some((_, first)) = buttons.first() {
            chip.set_group(Some(first));
        }
        if provider.is_usual() {
            chips.append(&chip);
        } else {
            more_chips.append(&chip);
        }
        buttons.push((provider, chip));
    }
    let more = gtk::ToggleButton::builder()
        .label("More sources")
        .active(!first_pick.is_usual())
        .build();
    more.add_css_class("flat");
    more.add_css_class("text-link");
    more_chips.set_visible(more.is_active());
    {
        let more_chips = more_chips.clone();
        more.connect_toggled(move |m| more_chips.set_visible(m.is_active()));
    }
    let compare_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    compare_row.append(
        &gtk::Label::builder()
            .label("Compare with")
            .css_classes(["dim-label"])
            .build(),
    );
    compare_row.append(&chips);
    compare_row.append(&more);

    let busy_text = gtk::Label::builder().wrap(true).build();
    let busy = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .halign(gtk::Align::Center)
        .margin_top(24)
        .margin_bottom(24)
        .build();
    busy.append(&gtk::Spinner::builder().spinning(true).build());
    busy.append(&busy_text);

    let message = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .css_classes(["compact"])
        .build();

    let found = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["found-title"])
        .build();
    let explain = gtk::Label::builder()
        .label(
            "Tick what you want to take. To start, only details you don't have yet are \
             ticked; your own edits (✎ Your edit) are never ticked for you.",
        )
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label", "form-note"])
        .build();
    let table = gtk::Grid::builder()
        .column_spacing(12)
        .css_classes(["compare-table"])
        .build();
    let warning_text = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .hexpand(true)
        .build();
    let warning = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .visible(false)
        .css_classes(["replace-warning"])
        .accessible_role(gtk::AccessibleRole::Alert)
        .build();
    warning.append(
        &gtk::Image::builder()
            .icon_name("dialog-warning-symbolic")
            .valign(gtk::Align::Start)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build(),
    );
    warning.append(&warning_text);
    let compare = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .build();
    compare.append(&found);
    compare.append(&explain);
    compare.append(&table);
    compare.append(&warning);

    let stack = gtk::Stack::builder().vhomogeneous(false).build();
    stack.add_named(&busy, Some("busy"));
    stack.add_named(&message, Some("message"));
    stack.add_named(&compare, Some("compare"));

    let error = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .visible(false)
        .css_classes(["error"])
        .build();
    let cancel = gtk::Button::builder().label("Cancel").build();
    let go = gtk::Button::builder()
        .label(apply_label(0, 0))
        .sensitive(false)
        .build();
    go.add_css_class("suggested-action");
    let actions = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .halign(gtk::Align::End)
        .build();
    actions.append(&cancel);
    actions.append(&go);

    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_top(6)
        .margin_bottom(20)
        .margin_start(20)
        .margin_end(20)
        .build();
    column.append(&compare_row);
    column.append(&more_chips);
    column.append(&stack);
    column.append(&error);
    column.append(&actions);

    let scroll = gtk::ScrolledWindow::builder()
        .child(&column)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scroll));
    let dialog = adw::Dialog::builder()
        .title("Update details from a source")
        .content_width(720)
        .content_height(640)
        .child(&toolbar)
        .build();

    let ui = Ui {
        ctx: ctx.clone(),
        user_id: user_id.to_owned(),
        book_id: book.id.clone(),
        finder,
        generation: Rc::default(),
        candidate: Rc::default(),
        ticks: Rc::default(),
        stack,
        busy_text,
        message,
        found,
        table,
        warning,
        warning_text,
        error,
        go: go.clone(),
        dialog: dialog.downgrade(),
    };

    for (provider, chip) in &buttons {
        let ui = ui.clone();
        let provider = *provider;
        chip.connect_toggled(move |c| {
            if c.is_active() {
                look_up(&ui, provider);
            }
        });
    }
    {
        let dialog = dialog.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(d) = dialog.upgrade() {
                d.close();
            }
        });
    }
    {
        let ui = ui.clone();
        let on_updated = Rc::new(on_updated);
        go.connect_clicked(move |_| apply(&ui, on_updated.clone()));
    }
    {
        let generation = ui.generation.clone();
        dialog.connect_closed(move |_| generation.set(generation.get() + 1));
    }

    dialog.present(Some(near));
    look_up(&ui, first_pick);
}

fn look_up(ui: &Ui, provider: Provider) {
    let gen = ui.generation.get() + 1;
    ui.generation.set(gen);
    *ui.candidate.borrow_mut() = None;
    ui.ticks.borrow_mut().clear();
    ui.error.set_visible(false);
    refresh_button(ui);
    let mut busy = format!("Looking in {}…", provider.name());
    if provider == Provider::LibraryOfCongress {
        busy.push_str(" It can take half a minute.");
    }
    ui.busy_text.set_label(&busy);
    ui.stack.set_visible_child_name("busy");

    let finder = ui.finder.clone();
    let ui = ui.clone();
    glib::spawn_future_local(async move {
        let found = on_thread(move || finder(provider)).await;
        if ui.generation.get() != gen {
            return;
        }
        match found {
            Some(Ok(Some((candidate, rows)))) => show_comparison(&ui, provider, candidate, &rows),
            Some(Ok(None)) => show_message(
                &ui,
                &format!("{} has no match for this book.", provider.name()),
                None,
            ),
            Some(Err(e)) => show_message(&ui, "Couldn't look it up", Some(&friendly(&e))),
            None => show_message(&ui, "Couldn't look it up", None),
        }
    });
}

fn show_message(ui: &Ui, title: &str, body: Option<&str>) {
    ui.message.set_title(&glib::markup_escape_text(title));
    ui.message
        .set_description(body.map(glib::markup_escape_text).as_deref());
    ui.stack.set_visible_child_name("message");
}

fn show_comparison(ui: &Ui, provider: Provider, candidate: NewBook, rows: &[FieldComparison]) {
    if !rows.iter().any(|r| r.offered) {
        show_message(
            ui,
            "Already up to date",
            Some(&format!(
                "{} has nothing to add to this book.",
                provider.name()
            )),
        );
        return;
    }
    ui.found.set_label(&format!("Found “{}”", candidate.title));
    while let Some(child) = ui.table.first_child() {
        ui.table.remove(&child);
    }
    let heads = [
        "Use",
        "Detail",
        "Yours now",
        &format!("From {}", provider.name()),
    ];
    for (col, head) in heads.iter().enumerate() {
        ui.table.attach(
            &gtk::Label::builder()
                .label(*head)
                .xalign(0.0)
                .css_classes(["compare-head"])
                .build(),
            col as i32,
            0,
            1,
            1,
        );
    }
    let mut ticks = vec![];
    let mut line = 1;
    for row in table_order(rows) {
        if !row.offered && !(row.same && row.current.is_some()) {
            continue;
        }
        ui.table.attach(
            &gtk::Separator::new(gtk::Orientation::Horizontal),
            0,
            line,
            4,
            1,
        );
        line += 1;
        let name = detail_name(row.field);
        if row.offered {
            let check = gtk::CheckButton::builder()
                .active(row.ticked)
                .valign(gtk::Align::Center)
                .build();
            check.update_property(&[gtk::accessible::Property::Label(&format!(
                "Use {}’s {}",
                provider.name(),
                row.field.label()
            ))]);
            let ui_for_check = ui.clone();
            check.connect_toggled(move |_| refresh_button(&ui_for_check));
            ui.table.attach(&check, 0, line, 1, 1);
            ticks.push((row.field, row.edited, check));
        }
        ui.table.attach(
            &gtk::Label::builder()
                .label(&name)
                .xalign(0.0)
                .css_classes(["compare-detail"])
                .build(),
            1,
            line,
            1,
            1,
        );
        ui.table.attach(&current_cell(ui, row), 2, line, 1, 1);
        ui.table
            .attach(&incoming_cell(ui, row, &candidate), 3, line, 1, 1);
        line += 1;
    }
    *ui.ticks.borrow_mut() = ticks;
    *ui.candidate.borrow_mut() = Some(candidate);
    refresh_button(ui);
    ui.stack.set_visible_child_name("compare");
}

fn value_label(text: &str, muted: bool) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .lines(3)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .width_chars(14)
        .max_width_chars(30)
        .hexpand(true)
        .build();
    if muted {
        label.add_css_class("dim-label");
    }
    label
}

fn cell() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_top(8)
        .margin_bottom(8)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build()
}

fn thumb() -> gtk::Picture {
    let picture = gtk::Picture::builder()
        .width_request(THUMB.0)
        .height_request(THUMB.1)
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Cover)
        .overflow(gtk::Overflow::Hidden)
        .halign(gtk::Align::Start)
        .css_classes(["cover"])
        .build();
    picture.set_size_request(THUMB.0, THUMB.1);
    picture
}

fn current_cell(ui: &Ui, row: &FieldComparison) -> gtk::Box {
    let cell = cell();
    let line = gtk::Box::builder()
        .orientation(if row.field == BookField::Cover {
            gtk::Orientation::Horizontal
        } else {
            gtk::Orientation::Vertical
        })
        .spacing(if row.field == BookField::Cover { 10 } else { 2 })
        .build();
    match (row.field, row.current.as_deref()) {
        (BookField::Cover, Some(file)) => {
            let picture = cover_file_picture(&ui.ctx, Some(file), THUMB.0, THUMB.1);
            picture.update_property(&[gtk::accessible::Property::Label("Your cover")]);
            line.append(&picture);
        }
        (_, Some(text)) => line.append(&value_label(text, false)),
        (_, None) => line.append(&value_label("Not set", true)),
    }
    if row.edited {
        line.append(
            &gtk::Label::builder()
                .label("✎ Your edit")
                .xalign(0.0)
                .valign(gtk::Align::Center)
                .css_classes(["your-edit"])
                .build(),
        );
    }
    cell.append(&line);
    cell
}

fn incoming_cell(ui: &Ui, row: &FieldComparison, candidate: &NewBook) -> gtk::Box {
    let cell = cell();
    if !row.offered {
        cell.append(&value_label("Same", true));
        return cell;
    }
    match (row.field, row.incoming.as_deref()) {
        (BookField::Cover, _) => {
            let picture = thumb();
            picture.update_property(&[gtk::accessible::Property::Label("Their cover")]);
            cell.append(&picture);
            if let Some(url) = candidate.thumbnail_url.clone() {
                let sources = sources_for(&ui.ctx, &ui.user_id);
                let target = picture.downgrade();
                glib::spawn_future_local(async move {
                    let loaded = on_thread(move || {
                        let bytes = sources.thumbnail(&url).ok().flatten()?;
                        Some(bytes)
                    })
                    .await
                    .flatten();
                    let texture =
                        loaded.and_then(|b| decode_thumbnail(b, THUMB.0 * 2, THUMB.1 * 2));
                    if let (Some(texture), Some(picture)) = (texture, target.upgrade()) {
                        picture.set_paintable(Some(&texture));
                    }
                });
            }
        }
        (_, Some(text)) => cell.append(&value_label(text, false)),
        (_, None) => cell.append(&value_label("Not set", true)),
    }
    cell
}

fn refresh_button(ui: &Ui) {
    let ticks = ui.ticks.borrow();
    let ticked: Vec<&(BookField, bool, gtk::CheckButton)> =
        ticks.iter().filter(|(_, _, c)| c.is_active()).collect();
    let replaced: Vec<String> = ticked
        .iter()
        .filter(|(_, edited, _)| *edited)
        .map(|(f, _, _)| detail_name(*f))
        .collect();
    ui.go.set_label(&apply_label(ticked.len(), replaced.len()));
    ui.go.set_sensitive(!ticked.is_empty());
    if replaced.is_empty() {
        ui.go.remove_css_class("warn-action");
        ui.go.add_css_class("suggested-action");
    } else {
        ui.go.remove_css_class("suggested-action");
        ui.go.add_css_class("warn-action");
    }
    match warning(&replaced) {
        Some(head) => {
            ui.warning_text.set_markup(&format!(
                "<b>{}</b> {}",
                glib::markup_escape_text(&head),
                glib::markup_escape_text(KEEP_WORDS)
            ));
            ui.warning.set_visible(true);
        }
        None => ui.warning.set_visible(false),
    }
}

fn apply(ui: &Ui, on_updated: Rc<dyn Fn(Book, Provider)>) {
    let Some(candidate) = ui.candidate.borrow().clone() else {
        return;
    };
    let fields: Vec<BookField> = ui
        .ticks
        .borrow()
        .iter()
        .filter(|(_, _, c)| c.is_active())
        .map(|(f, _, _)| *f)
        .collect();
    if fields.is_empty() {
        return;
    }
    ui.go.set_sensitive(false);
    let provider = candidate.provider;
    let sources = sources_for(&ui.ctx, &ui.user_id);
    let paths = ui.ctx.paths.clone();
    let book_id = ui.book_id.clone();
    let ui = ui.clone();
    glib::spawn_future_local(async move {
        let applied = on_thread(move || {
            let conn = db::open(&paths.db_path)?;
            service::apply_update(&conn, &sources, &paths, &book_id, &candidate, &fields)
        })
        .await;
        match applied {
            Some(Ok(book)) => {
                if let Some(d) = ui.dialog.upgrade() {
                    d.close();
                }
                on_updated(book, provider);
            }
            Some(Err(e)) => {
                refresh_button(&ui);
                ui.error.set_label(&friendly(&e));
                ui.error.set_visible(true);
            }
            None => refresh_button(&ui),
        }
    });
}

fn table_order(rows: &[FieldComparison]) -> Vec<&FieldComparison> {
    let (cover, rest): (Vec<_>, Vec<_>) = rows.iter().partition(|r| r.field == BookField::Cover);
    cover.into_iter().chain(rest).collect()
}

pub(crate) fn detail_name(field: BookField) -> String {
    let label = field.label();
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn apply_label(ticked: usize, replaced: usize) -> String {
    match (ticked, replaced) {
        (0, _) => "Nothing ticked".into(),
        (n, 0) => format!("Use {n} ticked"),
        (n, 1) => format!("Replace my edit and use {n}"),
        (n, _) => format!("Replace my edits and use {n}"),
    }
}

fn warning(replaced: &[String]) -> Option<String> {
    match replaced {
        [] => None,
        [one] => Some(format!("This replaces your edit: {one}.")),
        many => Some(format!(
            "This replaces {} of your edits: {}.",
            many.len(),
            many.join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(field: BookField) -> FieldComparison {
        FieldComparison {
            field,
            current: None,
            incoming: None,
            same: false,
            offered: true,
            edited: false,
            ticked: false,
        }
    }

    #[test]
    fn the_button_says_what_it_will_do() {
        assert_eq!(apply_label(0, 0), "Nothing ticked");
        assert_eq!(apply_label(1, 0), "Use 1 ticked");
        assert_eq!(apply_label(3, 0), "Use 3 ticked");
        assert_eq!(apply_label(2, 1), "Replace my edit and use 2");
        assert_eq!(apply_label(3, 2), "Replace my edits and use 3");
    }

    #[test]
    fn ticking_an_edit_warns_by_name() {
        assert_eq!(warning(&[]), None);
        assert_eq!(
            warning(&["Cover".into()]).as_deref(),
            Some("This replaces your edit: Cover.")
        );
        assert_eq!(
            warning(&["Cover".into(), "Title".into()]).as_deref(),
            Some("This replaces 2 of your edits: Cover, Title.")
        );
    }

    #[test]
    fn details_are_named_and_the_cover_comes_first() {
        assert_eq!(detail_name(BookField::PublishedDate), "Year");
        assert_eq!(detail_name(BookField::Isbn), "ISBN");
        assert_eq!(detail_name(BookField::Description), "Description");
        let rows: Vec<FieldComparison> = BookField::ALL.into_iter().map(row).collect();
        let order: Vec<BookField> = table_order(&rows).iter().map(|r| r.field).collect();
        assert_eq!(order[0], BookField::Cover);
        assert_eq!(order[1], BookField::Title);
        assert_eq!(order.len(), BookField::ALL.len());
    }
}
