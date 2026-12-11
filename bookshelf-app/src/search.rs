use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use bookshelf_core::models::*;
use bookshelf_core::sources::{Answer, Query, Search, SearchBy, SourceState, Sources};
use bookshelf_core::{db, service, Error};
use gtk::{gdk, gio, glib};

use crate::{book_form, editor, friendly, on_thread, pills, plain_toast, sources_for, wrap, Ctx};

const THUMBNAIL: (i32, i32) = (40, 60);
const THUMBNAIL_LOADS: usize = 3;
const BACKUPS_TEXT: &str = "Try the backup sources. They're slower and most have no covers, \
                            but they know books the usual two don't.";
const NO_BACKUPS_LEFT: &str = "Check the spelling, or try fewer words.";
const SEARCH_BY: [(SearchBy, &str); 4] = [
    (SearchBy::Anything, "Anything"),
    (SearchBy::Title, "Title"),
    (SearchBy::Author, "Author"),
    (SearchBy::Isbn, "ISBN"),
];

type Ask = dyn Fn(Provider, &Query) -> Answer + Send + Sync;
type Thumbnail = dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync;

#[derive(Clone)]
pub(crate) struct Source {
    pub(crate) ask: Arc<Ask>,
    pub(crate) thumbnail: Arc<Thumbnail>,
}

impl Source {
    fn live(sources: &Sources) -> Self {
        let (asker, thumbnailer) = (sources.clone(), sources.clone());
        Self {
            ask: Arc::new(move |provider, query| asker.ask(provider, query)),
            thumbnail: Arc::new(move |url| thumbnailer.thumbnail(url).ok().flatten()),
        }
    }
}

pub(crate) struct Built {
    pub(crate) page: adw::NavigationPage,
    pub(crate) entry: gtk::SearchEntry,
    pub(crate) advanced: gtk::ToggleButton,
}

#[derive(Default)]
struct Thumbnails {
    waiting: RefCell<VecDeque<(String, glib::WeakRef<gtk::Picture>)>>,
    loading: Cell<usize>,
    textures: RefCell<HashMap<String, gdk::Texture>>,
}

struct Running {
    query: Query,
    search: Search,
}

#[derive(Default)]
struct State {
    generation: Cell<u64>,
    running: RefCell<Option<Running>>,
    by: Cell<SearchBy>,
    picks: RefCell<Vec<Provider>>,
    saved: RefCell<Vec<Provider>>,
    syncing: Cell<bool>,
}

#[derive(Clone)]
struct Advanced {
    toggle: gtk::ToggleButton,
    revealer: gtk::Revealer,
    count: gtk::Label,
    checks: Vec<(Provider, gtk::CheckButton)>,
    keep: gtk::CheckButton,
}

#[derive(Clone)]
struct Nothing {
    panel: gtk::Box,
    heading: gtk::Label,
    body: gtk::Label,
    choices: gtk::Box,
}

#[derive(Clone)]
struct Note {
    panel: gtk::Box,
    text: gtk::Label,
    backups: gtk::Button,
}

#[derive(Clone)]
struct Ui {
    ctx: Rc<Ctx>,
    user: User,
    sources: Sources,
    source: Source,
    state: Rc<State>,
    thumbnails: Rc<Thumbnails>,
    entry: gtk::SearchEntry,
    idle: adw::StatusPage,
    status: gtk::Box,
    list: gtk::ListBox,
    more: gtk::Box,
    more_backups: gtk::Button,
    nothing: Nothing,
    note: Note,
    advanced: Advanced,
    spinner: gtk::Spinner,
    overlay: adw::ToastOverlay,
}

pub fn search_page(ctx: &Rc<Ctx>, user: &User) -> adw::NavigationPage {
    let sources = sources_for(ctx, &user.id);
    let source = Source::live(&sources);
    search_page_from(ctx, user, sources, source).page
}

pub(crate) fn search_page_from(
    ctx: &Rc<Ctx>,
    user: &User,
    sources: Sources,
    source: Source,
) -> Built {
    let entry = gtk::SearchEntry::builder()
        .placeholder_text("Search by title, author or ISBN")
        .hexpand(true)
        .search_delay(400)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label("Search for a book")]);
    let spinner = gtk::Spinner::new();
    let toggle = gtk::ToggleButton::builder()
        .label("Advanced")
        .tooltip_text("Advanced search: what to search by, and which sources")
        .build();
    toggle.update_state(&[gtk::accessible::State::Expanded(Some(false))]);

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&entry));
    header.pack_end(&toggle);
    header.pack_end(&spinner);

    let state = Rc::new(State::default());
    let saved = search_sources(&ctx.conn, &user.id).unwrap_or_else(|_| Provider::usual());
    *state.picks.borrow_mut() = saved.clone();
    *state.saved.borrow_mut() = saved.clone();

    let advanced = advanced_panel(toggle, &saved);

    let status = wrap::wrap_box();
    status.set_visible(false);

    let idle = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .title("Find a book")
        .build();

    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .valign(gtk::Align::Start)
        .visible(false)
        .build();

    let more_backups = link_button("Search the backups");
    let more_by_hand = link_button("Add the book by hand");
    let more = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .visible(false)
        .build();
    more.append(&muted_label("Not the one?"));
    more.append(&more_backups);
    more.append(&more_by_hand);

    let (nothing, nothing_by_hand) = nothing_panel();
    let note = note_panel();

    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .build();
    column.append(&advanced.revealer);
    column.append(&status);
    column.append(&idle);
    column.append(&list);
    column.append(&more);
    column.append(&nothing.panel);
    column.append(&note.panel);

    let clamp = adw::Clamp::builder()
        .maximum_size(720)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .child(&column)
        .build();
    let scroll = gtk::ScrolledWindow::builder().child(&clamp).build();
    let overlay = adw::ToastOverlay::new();
    overlay.set_child(Some(&scroll));

    let toolbar = adw::ToolbarView::new();
    toolbar.set_top_bar_style(adw::ToolbarStyle::Flat);
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&overlay));

    let page = adw::NavigationPage::builder()
        .title("Add a book")
        .child(&toolbar)
        .build();

    let ui = Ui {
        ctx: ctx.clone(),
        user: user.clone(),
        sources,
        source,
        state,
        thumbnails: Rc::default(),
        entry: entry.clone(),
        idle,
        status,
        list,
        more,
        more_backups: more_backups.clone(),
        nothing,
        note,
        advanced: advanced.clone(),
        spinner,
        overlay,
    };
    connect_advanced(&ui);
    redraw(&ui);

    {
        let ui = ui.clone();
        page.connect_hidden(move |_| {
            ui.state.generation.set(ui.state.generation.get() + 1);
            ui.thumbnails.textures.borrow_mut().clear();
            ui.thumbnails.waiting.borrow_mut().clear();
        });
    }
    {
        let ui = ui.clone();
        entry.connect_search_changed(move |_| run(&ui));
    }
    for button in [&more_backups, &ui.note.backups] {
        let ui = ui.clone();
        button.connect_clicked(move |_| search_backups(&ui, None));
    }
    for button in [&more_by_hand, &nothing_by_hand] {
        let ui = ui.clone();
        button.connect_clicked(move |b| add_by_hand(&ui, b));
    }

    Built {
        page,
        entry,
        advanced: advanced.toggle,
    }
}

fn link_button(label: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(label)
        .valign(gtk::Align::Center)
        .build();
    button.add_css_class("flat");
    button.add_css_class("text-link");
    button
}

fn muted_label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build()
}

fn advanced_panel(toggle: gtk::ToggleButton, picked: &[Provider]) -> Advanced {
    let by_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .accessible_role(gtk::AccessibleRole::Group)
        .build();
    by_row.update_property(&[gtk::accessible::Property::Label("Search by")]);
    by_row.append(
        &gtk::Label::builder()
            .label("Search by")
            .xalign(0.0)
            .width_chars(10)
            .css_classes(["panel-label"])
            .build(),
    );
    let mut first: Option<gtk::ToggleButton> = None;
    for (by, label) in SEARCH_BY {
        let chip = gtk::ToggleButton::builder()
            .label(label)
            .active(by == SearchBy::Anything)
            .build();
        chip.add_css_class("chip");
        chip.set_widget_name(label);
        if let Some(first) = &first {
            chip.set_group(Some(first));
        } else {
            first = Some(chip.clone());
        }
        by_row.append(&chip);
    }

    let count = gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["dim-label"])
        .build();
    let usual = link_button("Use the usual two");
    usual.set_widget_name("usual");
    let sources_head = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .build();
    sources_head.append(
        &gtk::Label::builder()
            .label("Sources")
            .xalign(0.0)
            .css_classes(["panel-label"])
            .build(),
    );
    sources_head.append(&count);
    sources_head.append(&usual);

    let grid = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(8)
        .column_homogeneous(true)
        .build();
    let mut checks = vec![];
    for (i, provider) in Provider::ALL.into_iter().enumerate() {
        let check = source_card(provider, picked.contains(&provider));
        grid.attach(&check, (i % 2) as i32, (i / 2) as i32, 1, 1);
        checks.push((provider, check));
    }

    let keep = gtk::CheckButton::builder()
        .label("Search these every time")
        .active(picked != Provider::usual().as_slice())
        .build();

    let panel = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .css_classes(["search-panel"])
        .accessible_role(gtk::AccessibleRole::Group)
        .build();
    panel.update_property(&[gtk::accessible::Property::Label("Advanced search")]);
    panel.append(&by_row);
    panel.append(&sources_head);
    panel.append(&grid);
    panel.append(&keep);

    let revealer = gtk::Revealer::builder()
        .child(&panel)
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .build();
    let advanced = Advanced {
        toggle,
        revealer,
        count,
        checks,
        keep,
    };
    show_count(&advanced, picked.len());
    advanced
}

fn source_card(provider: Provider, active: bool) -> gtk::CheckButton {
    let name = gtk::Label::builder()
        .label(provider.name())
        .xalign(0.0)
        .css_classes(["card-name"])
        .build();
    let head = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .build();
    head.append(&name);
    if provider.is_usual() {
        head.append(
            &gtk::Label::builder()
                .label("· usual")
                .css_classes(["dim-label", "card-note"])
                .build(),
        );
    }
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_start(4)
        .hexpand(true)
        .build();
    text.append(&head);
    text.append(
        &gtk::Label::builder()
            .label(provider.note())
            .xalign(0.0)
            .wrap(true)
            .natural_wrap_mode(gtk::NaturalWrapMode::None)
            .css_classes(["dim-label", "card-note"])
            .build(),
    );
    let check = gtk::CheckButton::builder()
        .child(&text)
        .active(active)
        .css_classes(["source-card"])
        .build();
    check.set_widget_name(provider.key());
    let label = if provider.is_usual() {
        format!("{}, one of the usual two", provider.name())
    } else {
        provider.name().to_owned()
    };
    check.update_property(&[
        gtk::accessible::Property::Label(&label),
        gtk::accessible::Property::Description(provider.note()),
    ]);
    check
}

fn show_count(advanced: &Advanced, picked: usize) {
    let text = if picked == 0 {
        "· pick at least one".to_owned()
    } else {
        format!("· {picked} of {} picked", Provider::ALL.len())
    };
    advanced.count.set_label(&text);
}

fn nothing_panel() -> (Nothing, gtk::Button) {
    let heading = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["panel-heading"])
        .build();
    let body = muted_label("");
    let choices = wrap::wrap_box();
    let by_hand = link_button("Add the book by hand");
    let still = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .build();
    still.append(&muted_label("Still nothing?"));
    still.append(&by_hand);

    let panel = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .visible(false)
        .css_classes(["search-panel"])
        .build();
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    text.append(&heading);
    text.append(&body);
    panel.append(&text);
    panel.append(&choices);
    panel.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    panel.append(&still);
    (
        Nothing {
            panel,
            heading,
            body,
            choices,
        },
        by_hand,
    )
}

fn note_panel() -> Note {
    let text = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .hexpand(true)
        .build();
    let backups = link_button("Search the backups too");
    backups.set_halign(gtk::Align::Start);
    let words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .build();
    words.append(&text);
    words.append(&backups);
    let panel = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .visible(false)
        .css_classes(["search-note"])
        .build();
    panel.append(
        &gtk::Image::builder()
            .icon_name("dialog-information-symbolic")
            .valign(gtk::Align::Start)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .css_classes(["dim-label"])
            .build(),
    );
    panel.append(&words);
    Note {
        panel,
        text,
        backups,
    }
}

fn connect_advanced(ui: &Ui) {
    {
        let ui = ui.clone();
        ui.advanced.toggle.clone().connect_toggled(move |t| {
            ui.advanced.revealer.set_reveal_child(t.is_active());
            t.update_state(&[gtk::accessible::State::Expanded(Some(t.is_active()))]);
            run(&ui);
        });
    }
    if let Some(panel) = ui.advanced.revealer.child() {
        let mut chips = vec![];
        collect::<gtk::ToggleButton>(&panel, &mut chips);
        for chip in chips.into_iter().filter(|c| c.has_css_class("chip")) {
            let Some((by, _)) = SEARCH_BY
                .into_iter()
                .find(|(_, label)| chip.widget_name() == *label)
            else {
                continue;
            };
            let ui = ui.clone();
            chip.connect_toggled(move |c| {
                if c.is_active() {
                    ui.state.by.set(by);
                    run(&ui);
                }
            });
        }
        let mut buttons = vec![];
        collect::<gtk::Button>(&panel, &mut buttons);
        if let Some(usual) = buttons.into_iter().find(|b| b.widget_name() == "usual") {
            let ui = ui.clone();
            usual.connect_clicked(move |_| {
                ui.state.syncing.set(true);
                for (p, check) in &ui.advanced.checks {
                    check.set_active(p.is_usual());
                }
                ui.state.syncing.set(false);
                picks_changed(&ui);
            });
        }
    }
    for (_, check) in &ui.advanced.checks {
        let ui = ui.clone();
        check.connect_toggled(move |_| {
            if !ui.state.syncing.get() {
                picks_changed(&ui);
            }
        });
    }
    {
        let ui = ui.clone();
        ui.advanced.keep.clone().connect_toggled(move |keep| {
            let set = if keep.is_active() {
                ui.state.picks.borrow().clone()
            } else {
                Provider::usual()
            };
            save_sources(&ui, &set);
        });
    }
}

fn collect<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>, out: &mut Vec<T>) {
    let mut child = root.as_ref().first_child();
    while let Some(widget) = child {
        if let Ok(found) = widget.clone().downcast::<T>() {
            out.push(found);
        }
        collect(&widget, out);
        child = widget.next_sibling();
    }
}

fn picks_changed(ui: &Ui) {
    let picks: Vec<Provider> = ui
        .advanced
        .checks
        .iter()
        .filter(|(_, c)| c.is_active())
        .map(|(p, _)| *p)
        .collect();
    show_count(&ui.advanced, picks.len());
    *ui.state.picks.borrow_mut() = picks.clone();
    if ui.advanced.keep.is_active() && !picks.is_empty() {
        save_sources(ui, &picks);
    }
    run(ui);
}

fn save_sources(ui: &Ui, set: &[Provider]) {
    let saved = set_search_sources(&ui.ctx.conn, &ui.user.id, set)
        .and_then(|()| search_sources(&ui.ctx.conn, &ui.user.id));
    match saved {
        Ok(saved) => *ui.state.saved.borrow_mut() = saved,
        Err(e) => ui.overlay.add_toast(plain_toast(&friendly(&e))),
    }
}

fn chosen(ui: &Ui) -> (SearchBy, Vec<Provider>) {
    if ui.advanced.toggle.is_active() {
        (ui.state.by.get(), ui.state.picks.borrow().clone())
    } else {
        (SearchBy::Anything, ui.state.saved.borrow().clone())
    }
}

fn run(ui: &Ui) {
    let text = ui.entry.text().trim().to_owned();
    let (by, providers) = chosen(ui);
    if text.is_empty() || providers.is_empty() {
        ui.state.generation.set(ui.state.generation.get() + 1);
        *ui.state.running.borrow_mut() = None;
        redraw(ui);
        return;
    }
    start(ui, Query::new(by, &text), &providers);
}

fn search_backups(ui: &Ui, only: Option<Provider>) {
    let running = ui.state.running.borrow();
    let Some(run) = running.as_ref() else { return };
    let query = run.query.clone();
    let providers = match only {
        Some(p) => vec![p],
        None => backups_to_offer(run.search.asked(), &query),
    };
    drop(running);
    if !providers.is_empty() {
        start(ui, query, &providers);
    }
}

fn start(ui: &Ui, query: Query, providers: &[Provider]) {
    let gen = ui.state.generation.get() + 1;
    ui.state.generation.set(gen);
    let search = Search::new(providers);
    let asked = search.asked().to_vec();
    *ui.state.running.borrow_mut() = Some(Running {
        query: query.clone(),
        search,
    });
    redraw(ui);

    for provider in asked {
        let ask = ui.source.ask.clone();
        let query = query.clone();
        let ui = ui.clone();
        glib::spawn_future_local(async move {
            let answer = on_thread(move || ask(provider, &query))
                .await
                .unwrap_or_else(|| {
                    Answer::Failed(Error::Invalid(format!(
                        "the {} search stopped",
                        provider.name()
                    )))
                });
            if ui.state.generation.get() != gen {
                return;
            }
            if let Some(run) = ui.state.running.borrow_mut().as_mut() {
                run.search.record(provider, answer);
            }
            redraw(&ui);
        });
    }
}

fn clear_widgets(ui: &Ui) {
    ui.thumbnails.waiting.borrow_mut().clear();
    ui.list.remove_all();
    wrap::clear(&ui.status);
    wrap::clear(&ui.nothing.choices);
}

fn redraw(ui: &Ui) {
    clear_widgets(ui);
    let running = ui.state.running.borrow();
    let Some(run) = running.as_ref() else {
        let (_, providers) = chosen(ui);
        let idle = if providers.is_empty() {
            "Pick a source to search.".to_owned()
        } else {
            format!("Searches {}.", names(&providers, "and"))
        };
        ui.idle.set_description(Some(&idle));
        ui.idle.set_visible(true);
        for hidden in [
            ui.status.upcast_ref::<gtk::Widget>(),
            ui.list.upcast_ref(),
            ui.more.upcast_ref(),
            ui.nothing.panel.upcast_ref(),
            ui.note.panel.upcast_ref(),
        ] {
            hidden.set_visible(false);
        }
        return;
    };
    ui.idle.set_visible(false);

    let states = run.search.states();
    for (provider, state) in &states {
        ui.status.append(&pills::status_pill(*provider, state));
    }
    ui.status.set_visible(!states.is_empty());

    let results = run.search.results();
    for book in &results {
        ui.list.append(&result_row(ui, book.clone()));
    }
    ui.list.set_visible(!results.is_empty());

    let finished = run.search.is_finished();
    let asked = run.search.asked();
    let offer = backups_to_offer(asked, &run.query);
    let failed: Vec<Provider> = run.search.failures().iter().map(|(p, _)| *p).collect();
    let answered: Vec<Provider> = states
        .iter()
        .filter(|(_, s)| matches!(s, SourceState::Found(_) | SourceState::NothingFound))
        .map(|(p, _)| *p)
        .collect();
    let all_failed = failed.len() == asked.len();

    ui.more
        .set_visible(finished && !results.is_empty() && !all_failed);
    ui.more_backups.set_visible(!offer.is_empty());

    let nothing = finished && results.is_empty();
    ui.nothing.panel.set_visible(nothing);
    if nothing {
        let (heading, body) = match run.search.failures().first() {
            Some((_, e)) if all_failed => {
                ("Couldn't search for books".to_owned(), e.user_message())
            }
            _ => (
                nothing_found(asked),
                if offer.is_empty() {
                    NO_BACKUPS_LEFT
                } else {
                    BACKUPS_TEXT
                }
                .to_owned(),
            ),
        };
        ui.nothing.heading.set_label(&heading);
        ui.nothing.body.set_label(&body);
        if !offer.is_empty() {
            let all = gtk::Button::builder().label("Search all backups").build();
            all.add_css_class("suggested-action");
            {
                let ui = ui.clone();
                all.connect_clicked(move |_| search_backups(&ui, None));
            }
            ui.nothing.choices.append(&all);
            for provider in &offer {
                let chip = gtk::Button::builder().label(provider.name()).build();
                chip.update_property(&[gtk::accessible::Property::Label(&format!(
                    "Search {}",
                    provider.name()
                ))]);
                ui.nothing.choices.append(&chip);
                let ui = ui.clone();
                let provider = *provider;
                chip.connect_clicked(move |_| search_backups(&ui, Some(provider)));
            }
        }
        ui.nothing.choices.set_visible(!offer.is_empty());
    }

    let note = if finished {
        didnt_answer(&failed, &answered, !results.is_empty())
    } else {
        None
    };
    ui.note.panel.set_visible(note.is_some());
    if let Some(note) = note {
        ui.note.text.set_label(&note);
        ui.note.backups.set_visible(!offer.is_empty());
    }
}

fn result_row(ui: &Ui, book: NewBook) -> adw::ActionRow {
    let mut subtitle: Vec<String> = [book.author.clone(), book.published_date.clone()]
        .into_iter()
        .flatten()
        .collect();
    if let Some(isbn) = &book.isbn {
        subtitle.push(format!("ISBN {isbn}"));
    }
    let title = match &book.subtitle {
        Some(sub) => format!("{}: {sub}", book.title),
        None => book.title.clone(),
    };
    let row = adw::ActionRow::builder()
        .title(&title)
        .subtitle(subtitle.join(" · "))
        .use_markup(false)
        .activatable(true)
        .build();
    row.update_property(&[gtk::accessible::Property::Description(
        &book.provider.pill(),
    )]);
    let cover = gtk::Picture::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .width_request(THUMBNAIL.0)
        .height_request(THUMBNAIL.1)
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Cover)
        .overflow(gtk::Overflow::Hidden)
        .valign(gtk::Align::Center)
        .margin_top(6)
        .margin_bottom(6)
        .css_classes(["cover"])
        .build();
    row.add_prefix(&cover);
    row.add_suffix(&pills::source_pill(book.provider, book.provider.name()));
    if let Some(url) = &book.thumbnail_url {
        let known = ui.thumbnails.textures.borrow().get(url).cloned();
        match known {
            Some(texture) => cover.set_paintable(Some(&texture)),
            None => load_thumbnail(ui, url, &cover),
        }
    }

    let ui = ui.clone();
    row.connect_activated(move |_| pick(&ui, book.clone()));
    row
}

fn load_thumbnail(ui: &Ui, url: &str, picture: &gtk::Picture) {
    let thumbs = ui.thumbnails.clone();
    thumbs
        .waiting
        .borrow_mut()
        .push_back((url.to_owned(), picture.downgrade()));
    if thumbs.loading.get() >= THUMBNAIL_LOADS {
        return;
    }
    thumbs.loading.set(thumbs.loading.get() + 1);
    let fetch = ui.source.thumbnail.clone();
    glib::spawn_future_local(async move {
        loop {
            let next = thumbs.waiting.borrow_mut().pop_front();
            let Some((url, target)) = next else { break };
            if target.upgrade().is_none() {
                continue;
            }
            let known = thumbs.textures.borrow().get(&url).cloned();
            let texture = match known {
                Some(texture) => Some(texture),
                None => {
                    let fetch = fetch.clone();
                    let wanted = url.clone();
                    let loaded = gio::spawn_blocking(move || {
                        decode_thumbnail(fetch(&wanted)?, THUMBNAIL.0 * 2, THUMBNAIL.1 * 2)
                    })
                    .await;
                    let texture = loaded.ok().flatten();
                    if let Some(t) = &texture {
                        thumbs.textures.borrow_mut().insert(url, t.clone());
                    }
                    texture
                }
            };
            if let (Some(texture), Some(picture)) = (texture, target.upgrade()) {
                picture.set_paintable(Some(&texture));
            }
        }
        thumbs.loading.set(thumbs.loading.get() - 1);
    });
}

pub(crate) fn decode_thumbnail(bytes: Vec<u8>, width: i32, height: i32) -> Option<gdk::Texture> {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        width,
        height,
        true,
        gio::Cancellable::NONE,
    )
    .ok()?;
    Some(gdk::Texture::for_pixbuf(&pixbuf))
}

fn pick(ui: &Ui, picked: NewBook) {
    ui.list.set_sensitive(false);
    ui.spinner.set_spinning(true);

    let paths = ui.ctx.paths.clone();
    let sources = ui.sources.clone();
    let ui = ui.clone();
    glib::spawn_future_local(async move {
        let saved = on_thread(move || -> Result<Book, String> {
            let conn = db::open(&paths.db_path).map_err(|e| friendly(&e))?;
            service::save_book_from_search(&conn, &sources, &paths, picked)
                .map_err(|e| friendly(&e))
        })
        .await;

        ui.list.set_sensitive(true);
        ui.spinner.set_spinning(false);

        let book = match saved {
            Some(Ok(book)) => book,
            Some(Err(msg)) => {
                ui.overlay
                    .add_toast(plain_toast(&format!("Could not save: {msg}")));
                return;
            }
            None => return,
        };

        match find_user_summary_for_book(&ui.ctx.conn, &ui.user.id, &book.id) {
            Ok(Some(existing)) => ask_open_or_reread(&ui, &book, existing.id),
            Ok(None) => ask_shelf(&ui, &book),
            Err(e) => ui
                .overlay
                .add_toast(plain_toast(&format!("Could not save: {}", friendly(&e)))),
        }
    });
}

fn add_by_hand(ui: &Ui, near: &gtk::Button) {
    let this = ui.clone();
    book_form::open(&ui.ctx, near, &ui.user.id, None, move |book| {
        ask_shelf(&this, &book)
    });
}

fn open_entry(ui: &Ui, summary_id: &str) {
    ui.ctx.nav.pop_to_tag("home");
    ui.ctx.nav.push(&editor::summary_page(&ui.ctx, summary_id));
}

fn ask_open_or_reread(ui: &Ui, book: &Book, existing_id: String) {
    let dialog = adw::AlertDialog::builder()
        .heading("You've logged this book before")
        .body(format!(
            "Open your entry for “{}”, or start a new one for this reading?",
            book.title
        ))
        .build();
    dialog.add_responses(&[("open", "Open my entry"), ("again", "Read it again")]);
    dialog.set_response_appearance("again", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("open"));
    dialog.set_close_response("cancel");

    let this = ui.clone();
    let book = book.clone();
    dialog.connect_response(None, move |_, response| match response {
        "open" => open_entry(&this, &existing_id),
        "again" => ask_shelf(&this, &book),
        _ => {}
    });
    dialog.present(Some(&ui.list));
}

fn ask_shelf(ui: &Ui, book: &Book) {
    let dialog = adw::AlertDialog::builder()
        .heading(format!("Add “{}”", book.title))
        .body("Which shelf does it go on? You can change the dates afterwards.")
        .build();
    dialog.add_responses(&[
        ("eventually", "Someday"),
        ("reading", "Reading now"),
        ("finished", "Finished"),
    ]);
    dialog.set_response_appearance("reading", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("reading"));
    dialog.set_close_response("cancel");

    let this = ui.clone();
    let book_id = book.id.clone();
    dialog.connect_response(None, move |_, response| {
        let today = chrono::Local::now().date_naive();
        let input = match response {
            "eventually" => SummaryInput::default(),
            "reading" => SummaryInput {
                started_on: Some(today),
                ..Default::default()
            },
            "finished" => SummaryInput {
                finished_on: Some(today),
                ..Default::default()
            },
            _ => return,
        };
        match create_summary(&this.ctx.conn, &this.user.id, &book_id, &input) {
            Ok(s) => open_entry(&this, &s.id),
            Err(e) => this
                .overlay
                .add_toast(plain_toast(&format!("Could not save: {}", friendly(&e)))),
        }
    });
    dialog.present(Some(&ui.list));
}

fn names(providers: &[Provider], joiner: &str) -> String {
    let names: Vec<&str> = providers.iter().map(|p| p.name()).collect();
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} {joiner} {last}", rest.join(", ")),
    }
}

fn nothing_found(asked: &[Provider]) -> String {
    format!("Nothing found in {}", names(asked, "or"))
}

fn didnt_answer(failed: &[Provider], answered: &[Provider], any_results: bool) -> Option<String> {
    if failed.is_empty() || answered.is_empty() {
        return None;
    }
    let failed = names(failed, "and");
    Some(if any_results {
        format!(
            "{failed} didn't answer, so these are from {} only.",
            names(answered, "and")
        )
    } else {
        format!("{failed} didn't answer.")
    })
}

fn can_try(provider: Provider, query: &Query) -> bool {
    let isbn = query.isbn().is_some();
    match provider {
        Provider::HathiTrust => isbn,
        Provider::LibraryOfCongress => !isbn && query.by != SearchBy::Isbn,
        _ => true,
    }
}

fn backups_to_offer(asked: &[Provider], query: &Query) -> Vec<Provider> {
    Provider::backups()
        .into_iter()
        .filter(|p| !asked.contains(p) && can_try(*p, query))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Provider::*;

    const WEBP: [u8; 38] = [
        82, 73, 70, 70, 30, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 76, 17, 0, 0, 0, 47, 1, 128, 0, 0,
        7, 80, 193, 174, 117, 174, 255, 129, 136, 232, 127, 0, 0,
    ];

    #[test]
    fn inventaire_covers_decode_from_webp() {
        if std::env::var_os("BOOKSHELF_GTK_TESTS").is_none() {
            eprintln!("skipped: set BOOKSHELF_GTK_TESTS=1 (needs the WebP pixbuf loader)");
            return;
        }
        let texture = decode_thumbnail(WEBP.to_vec(), 20, 30)
            .expect("a WebP image: is the gdk-pixbuf WebP loader installed?");
        assert!(texture.width() > 0 && texture.height() > 0);
    }

    #[test]
    fn names_read_as_a_sentence() {
        assert_eq!(names(&[], "or"), "");
        assert_eq!(names(&[Inventaire], "or"), "Inventaire");
        assert_eq!(
            nothing_found(&[OpenLibrary, Inventaire]),
            "Nothing found in Open Library or Inventaire"
        );
        assert_eq!(
            names(&[OpenLibrary, Inventaire, Crossref], "and"),
            "Open Library, Inventaire and Crossref"
        );
    }

    #[test]
    fn a_silent_source_is_named() {
        assert_eq!(
            didnt_answer(&[Inventaire], &[OpenLibrary], true).as_deref(),
            Some("Inventaire didn't answer, so these are from Open Library only.")
        );
        assert_eq!(
            didnt_answer(&[Inventaire], &[OpenLibrary], false).as_deref(),
            Some("Inventaire didn't answer.")
        );
        assert_eq!(didnt_answer(&[], &[OpenLibrary], true), None);
        assert_eq!(
            didnt_answer(&[OpenLibrary, Inventaire], &[], false),
            None,
            "all failed: the panel says so instead"
        );
    }

    #[test]
    fn backups_on_offer_are_those_that_can_search() {
        let words = Query::anything("der hund der unterwegs zu einem stern war");
        assert_eq!(
            backups_to_offer(&Provider::usual(), &words),
            [
                LibraryOfCongress,
                GermanNationalLibrary,
                FrenchNationalLibrary,
                Crossref
            ]
        );
        let isbn = Query::anything("978-0-441-01359-3");
        assert_eq!(
            backups_to_offer(&Provider::usual(), &isbn),
            [
                GermanNationalLibrary,
                FrenchNationalLibrary,
                Crossref,
                HathiTrust
            ]
        );
        assert_eq!(
            backups_to_offer(&[OpenLibrary, Crossref, GermanNationalLibrary], &words),
            [LibraryOfCongress, FrenchNationalLibrary]
        );
        assert!(backups_to_offer(&Provider::ALL, &isbn).is_empty());
        assert!(!can_try(
            LibraryOfCongress,
            &Query::new(SearchBy::Isbn, "dune")
        ));
    }
}
