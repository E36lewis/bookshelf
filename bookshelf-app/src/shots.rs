use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use bookshelf_core::edits::{self, BookEdit, CoverEdit};
use bookshelf_core::models::*;
use bookshelf_core::sources::{Answer, CantSearch};
use chrono::{Datelike, Duration as Days, Local, NaiveDate};
use gtk::glib;

use crate::Ctx;

const STEPS: [&str; 19] = [
    "profiles", "shelf", "tabs", "search", "book", "settings", "dialog", "add", "results",
    "writer", "reader", "advanced", "backups", "edited", "badge", "edit", "update", "editors",
    "history",
];

pub(crate) fn run(ctx: &Rc<Ctx>, window: &adw::ApplicationWindow) {
    let Some(out) = std::env::var_os("BOOKSHELF_SCREENSHOTS").map(PathBuf::from) else {
        return;
    };
    let scratch = std::env::var_os("BOOKSHELF_DIR").is_some();
    if !scratch || !list_users(&ctx.conn).is_ok_and(|u| u.is_empty()) {
        eprintln!("[shots] needs BOOKSHELF_DIR set to an empty folder; not taking screenshots");
        return;
    }
    let (user, piranesi, dune) = seed(&ctx.conn, &ctx.paths).expect("seeding the demo journal");
    std::fs::create_dir_all(&out).expect("making the screenshots folder");
    window.set_default_size(1000, 700);
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_enable_animations(false);
        settings.set_gtk_xft_dpi(96 * 1024);
    }

    let ctx = ctx.clone();
    let window = window.clone();
    glib::spawn_future_local(async move {
        let pause = || glib::timeout_future(Duration::from_millis(1500));
        pause().await;
        for step in STEPS {
            match step {
                "profiles" => ctx.nav.replace(&[crate::profiles_page(&ctx)]),
                "shelf" => ctx.nav.push(&crate::home_page(&ctx, &user)),
                "search" => {
                    if let Some(bar) = showing(&ctx).and_then(|p| find::<gtk::SearchBar>(&p)) {
                        bar.set_search_mode(true);
                    }
                    if let Some(entry) = showing(&ctx).and_then(|p| find::<gtk::SearchEntry>(&p)) {
                        entry.set_text("le guin");
                        entry.grab_focus();
                    }
                }
                "tabs" => {
                    window.set_focus_visible(true);
                    let header = showing(&ctx).and_then(|p| find::<adw::HeaderBar>(&p));
                    let tabs = header.and_then(|h| h.title_widget());
                    if let Some(tab) = tabs.and_then(|t| find::<gtk::ToggleButton>(&t)) {
                        tab.grab_focus();
                    }
                }
                "book" => ctx.nav.push(&crate::editor::summary_page(&ctx, &piranesi)),
                "settings" => ctx.nav.push(&crate::settings::settings_page(&ctx, &user)),
                "dialog" => {
                    ctx.nav.push(&crate::settings::settings_page(&ctx, &user));
                    pause().await;
                    let page = showing(&ctx);
                    let delete =
                        page.and_then(|p| find_class::<gtk::Button>(&p, "destructive-action"));
                    if let Some(delete) = delete {
                        delete.emit_clicked();
                    }
                }
                "add" => ctx.nav.push(&crate::search::search_page(&ctx, &user)),
                "writer" => ctx.nav.push(&crate::writer::writer_page(&ctx, &piranesi)),
                "reader" => ctx.nav.push(&crate::reader::reader_page(&ctx, &piranesi)),
                "advanced" => {
                    let built = demo_page(&ctx, &user);
                    built.advanced.set_active(true);
                    for key in [
                        "german_national_library",
                        "french_national_library",
                        "hathitrust",
                    ] {
                        if let Some(check) = find_named::<gtk::CheckButton>(&built.page, key) {
                            check.set_active(true);
                        }
                    }
                    built.entry.set_text("piranesi");
                }
                "backups" => {
                    demo_page(&ctx, &user)
                        .entry
                        .set_text("der hund der unterwegs zu einem stern war");
                }
                "edited" => {
                    edit_piranesi(&ctx, &piranesi);
                    ctx.nav.push(&crate::editor::summary_page(&ctx, &piranesi));
                }
                "badge" => {}
                "editors" => {
                    share_dune(&ctx, &dune);
                    ctx.nav.push(&crate::editor::summary_page(&ctx, &dune));
                }
                "history" => {
                    let page = crate::editor::summary_page(&ctx, &dune);
                    ctx.nav.push(&page);
                    pause().await;
                    if let Some(pill) = find_class::<gtk::Button>(&page, "pill-button") {
                        pill.emit_clicked();
                    }
                }
                "edit" | "update" => {
                    let page = crate::editor::summary_page(&ctx, &piranesi);
                    ctx.nav.push(&page);
                    pause().await;
                    let book = book_of(&ctx, &piranesi);
                    if step == "edit" {
                        crate::book_form::open(&ctx, &page, &user.id, Some(&book), |_| {});
                    } else {
                        crate::update::open_with(
                            &ctx,
                            &page,
                            &book,
                            &user.id,
                            demo_finder(book.clone(), ctx.paths.db_path.clone(), user.id.clone()),
                            |_, _| {},
                        );
                        pause().await;
                        let mut checks = vec![];
                        collect::<gtk::CheckButton>(&window, &mut checks);
                        for check in checks {
                            check.set_active(true);
                        }
                    }
                }
                _ => {
                    demo_page(&ctx, &user).entry.set_text("le guin");
                }
            }
            pause().await;
            let page = ctx.nav.visible_page();
            let scroller = page.as_ref().and_then(find::<gtk::ScrolledWindow>);
            let screens = match (step, &scroller) {
                ("settings", Some(s)) => {
                    let adj = s.vadjustment();
                    ((adj.upper() / adj.page_size().max(1.0)).ceil() as usize).clamp(1, 6)
                }
                ("add", _) => 2,
                ("tabs", _) => 2,
                _ => 1,
            };
            for screen in 0..screens {
                let mut name = step.to_string();
                if screens > 1 {
                    name = format!("{step}-{}", screen + 1);
                }
                if step == "settings" {
                    if let Some(s) = &scroller {
                        let adj = s.vadjustment();
                        adj.set_value(adj.page_size() * screen as f64);
                    }
                } else if step == "tabs" && screen == 1 {
                    joined_tabs(true);
                } else if step == "add" && screen == 1 {
                    if let Some(page) = &page {
                        stand_in_results(page);
                    }
                }
                for theme in ["light", "dark"] {
                    let mut s = get_settings(&ctx.conn, &user.id).expect("settings");
                    s.theme = theme.into();
                    update_settings(&ctx.conn, &s).expect("settings");
                    crate::theme::apply(&s);
                    pause().await;
                    if step == "tabs" {
                        window.set_focus_visible(true);
                        glib::timeout_future(Duration::from_millis(300)).await;
                    }
                    let file = out.join(format!("linux-{name}-{theme}.png"));
                    match snap(&window, &file) {
                        Ok(()) => eprintln!("[shots] {}", file.display()),
                        Err(e) => eprintln!("[shots] {}: {e}", file.display()),
                    }
                }
            }
            match step {
                "profiles" | "shelf" | "badge" => {}
                "search" => {
                    if let Some(bar) = showing(&ctx).and_then(|p| find::<gtk::SearchBar>(&p)) {
                        bar.set_search_mode(false);
                    }
                }
                "tabs" => {
                    joined_tabs(false);
                    window.set_focus_visible(false);
                }
                "dialog" | "edit" | "update" | "history" => {
                    if let Some(dialog) = find::<adw::Dialog>(&window) {
                        dialog.close();
                    }
                    pause().await;
                    ctx.nav.pop();
                }
                _ => {
                    ctx.nav.pop();
                }
            }
        }
        window.close();
    });
}

fn showing(ctx: &Ctx) -> Option<gtk::Widget> {
    ctx.nav.visible_page().map(|p| p.upcast())
}

fn find_class<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>, class: &str) -> Option<T> {
    let mut child = root.as_ref().first_child();
    while let Some(widget) = child {
        if widget.has_css_class(class) {
            if let Ok(found) = widget.clone().downcast::<T>() {
                return Some(found);
            }
        }
        if let Some(found) = find_class::<T>(&widget, class) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

thread_local! {
    static JOINED: gtk::CssProvider = gtk::CssProvider::new();
}

fn joined_tabs(on: bool) {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    JOINED.with(|provider| {
        if on {
            provider.load_from_string(
                ".shelf-tabs { border-spacing: 0; }\n\
                 .shelf-tabs > button { border-radius: 0; margin-left: -1px; }\n\
                 .shelf-tabs > button:first-child { border-radius: 6px 0 0 6px; margin-left: 0; }\n\
                 .shelf-tabs > button:last-child { border-radius: 0 6px 6px 0; }\n",
            );
            gtk::style_context_add_provider_for_display(
                &display,
                provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
            );
        } else {
            gtk::style_context_remove_provider_for_display(&display, provider);
        }
    });
}

fn find_named<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>, name: &str) -> Option<T> {
    let mut found = vec![];
    collect::<T>(root, &mut found);
    found.into_iter().find(|w| w.widget_name() == name)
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

fn find<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>) -> Option<T> {
    let mut child = root.as_ref().first_child();
    while let Some(widget) = child {
        if let Ok(found) = widget.clone().downcast::<T>() {
            return Some(found);
        }
        if let Some(found) = find::<T>(&widget) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

fn stand_in_results(page: &adw::NavigationPage) {
    let Some(list) = find::<gtk::ListBox>(page) else {
        return;
    };
    if let Some(idle) = find::<adw::StatusPage>(page) {
        idle.set_visible(false);
    }
    list.set_visible(true);
    for (title, subtitle) in [
        ("The Dispossessed", "Ursula K. Le Guin · 1974"),
        ("The Lathe of Heaven", "Ursula K. Le Guin · 1971"),
        ("The Word for World Is Forest", "Ursula K. Le Guin · 1972"),
    ] {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            .activatable(true)
            .build();
        row.add_suffix(&gtk::Image::from_icon_name("list-add-symbolic"));
        list.append(&row);
    }
}

fn snap(window: &adw::ApplicationWindow, file: &std::path::Path) -> Result<(), String> {
    let content = window.content().ok_or("no content")?;
    let area = content.compute_bounds(window).ok_or("no bounds")?;
    let (w, h) = (f64::from(window.width()), f64::from(window.height()));
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(window)).snapshot(&snapshot, w, h);
    let node = snapshot.to_node().ok_or("nothing drawn")?;
    let renderer = window.renderer().ok_or("no renderer")?;
    renderer
        .render_texture(&node, Some(&area))
        .save_to_png(file)
        .map_err(|e| e.to_string())
}

fn demo_page(ctx: &Rc<Ctx>, user: &User) -> crate::search::Built {
    let built = crate::search::search_page_from(ctx, user, ctx.sources.clone(), demo_search());
    ctx.nav.push(&built.page);
    built
}

fn demo_book(provider: Provider, n: usize, title: &str, author: &str, year: &str) -> NewBook {
    NewBook {
        provider,
        external_id: format!("demo-{}-{n}", provider.key()),
        title: title.into(),
        author: Some(author.into()),
        published_date: Some(year.into()),
        thumbnail_url: (n < 4).then(|| format!("demo:{n}")),
        ..Default::default()
    }
}

fn demo_answer(provider: Provider, text: &str) -> Answer {
    use Provider::*;
    let found = match (text, provider) {
        ("le guin", OpenLibrary) => vec![
            demo_book(
                OpenLibrary,
                1,
                "A Wizard of Earthsea",
                "Ursula K. Le Guin",
                "1968",
            ),
            demo_book(
                OpenLibrary,
                2,
                "The Left Hand of Darkness",
                "Ursula K. Le Guin",
                "1969",
            ),
            NewBook {
                subtitle: Some("An Ambiguous Utopia".into()),
                ..demo_book(
                    OpenLibrary,
                    3,
                    "The Dispossessed",
                    "Ursula K. Le Guin",
                    "1974",
                )
            },
        ],
        ("le guin", Inventaire) => vec![
            NewBook {
                isbn: Some("9780547773742".into()),
                ..demo_book(
                    Inventaire,
                    1,
                    "The Lathe of Heaven",
                    "Ursula K. Le Guin",
                    "1971",
                )
            },
            demo_book(
                Inventaire,
                4,
                "Always Coming Home",
                "Ursula K. Le Guin",
                "1985",
            ),
        ],
        ("piranesi", OpenLibrary) => {
            vec![demo_book(
                OpenLibrary,
                3,
                "Piranesi",
                "Susanna Clarke",
                "2020",
            )]
        }
        ("piranesi", Inventaire) => vec![NewBook {
            isbn: Some("9781635575637".into()),
            page_count: Some(272),
            ..demo_book(Inventaire, 2, "Piranesi", "Susanna Clarke", "2020")
        }],
        ("piranesi", FrenchNationalLibrary) => vec![demo_book(
            FrenchNationalLibrary,
            5,
            "Piranesi : roman",
            "Susanna Clarke",
            "2021",
        )],
        (_, HathiTrust) => return Answer::Skipped(CantSearch::NeedsIsbn),
        (_, Inventaire) if text.starts_with("der hund") => {
            return Answer::Failed(bookshelf_core::Error::Invalid(
                "Inventaire took too long to answer".into(),
            ))
        }
        _ => vec![],
    };
    Answer::Found(found)
}

fn demo_search() -> crate::search::Source {
    crate::search::Source {
        ask: std::sync::Arc::new(|provider, query| demo_answer(provider, &query.text)),
        thumbnail: std::sync::Arc::new(|url| {
            let n: usize = url.strip_prefix("demo:")?.parse().ok()?;
            let colour = [0x6b8273ff, 0x9e6b59ff, 0x5c6e8fff, 0xa08a52ff][n % 4];
            let pixbuf =
                gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 180, 270)?;
            pixbuf.fill(colour);
            pixbuf.save_to_bufferv("png", &[]).ok()
        }),
    }
}

fn book_of(ctx: &Ctx, summary_id: &str) -> Book {
    get_summary(&ctx.conn, summary_id)
        .and_then(|s| get_book(&ctx.conn, &s.book_id))
        .expect("the demo book")
}

fn edit_piranesi(ctx: &Ctx, summary_id: &str) {
    let book = book_of(ctx, summary_id);
    let edit = BookEdit {
        publisher: Some("Bloomsbury Publishing".into()),
        page_count: None,
        isbn: Some("9781635575637".into()),
        ..edit_of(&book)
    };
    let editor = get_summary(&ctx.conn, summary_id)
        .expect("the demo entry")
        .user_id;
    edits::edit_book(&ctx.conn, &ctx.paths, &editor, &book.id, &edit)
        .expect("editing the demo book");
}

fn share_dune(ctx: &Ctx, summary_id: &str) {
    let book = book_of(ctx, summary_id);
    let avery = get_summary(&ctx.conn, summary_id)
        .expect("the demo entry")
        .user_id;
    let sam = list_users(&ctx.conn)
        .expect("the demo profiles")
        .into_iter()
        .find(|u| u.name == "Sam")
        .expect("Sam's profile")
        .id;
    let from_inventaire = NewBook {
        provider: Provider::Inventaire,
        external_id: "wd:Q190192".into(),
        title: book.title.clone(),
        isbn: Some("9780441013593".into()),
        ..Default::default()
    };
    edits::apply_match(
        &ctx.conn,
        &ctx.paths,
        &sam,
        &book.id,
        &from_inventaire,
        &[edits::BookField::Isbn],
        None,
    )
    .expect("updating the demo book");
    let mut edit = edit_of(&book_of(ctx, summary_id));
    edit.publisher = Some("Chilton Book Company".into());
    edits::edit_book(&ctx.conn, &ctx.paths, &sam, &book.id, &edit).expect("Sam's edit");
    let mut edit = edit_of(&book_of(ctx, summary_id));
    edit.page_count = Some(896);
    edits::edit_book(&ctx.conn, &ctx.paths, &avery, &book.id, &edit).expect("Avery's edit");
}

fn edit_of(book: &Book) -> BookEdit {
    BookEdit {
        title: book.title.clone(),
        subtitle: book.subtitle.clone(),
        author: book.author.clone(),
        publisher: book.publisher.clone(),
        published_date: book.published_date.clone(),
        page_count: book.page_count,
        isbn: book.isbn.clone(),
        description: book.description.clone(),
        cover: CoverEdit::Keep,
    }
}

fn demo_finder(book: Book, db_path: PathBuf, viewer: String) -> crate::update::Finder {
    std::sync::Arc::new(move |provider| {
        let candidate = NewBook {
            provider,
            external_id: "wd:Q97353086".into(),
            title: "Piranesi: A Novel".into(),
            author: book.author.clone(),
            publisher: Some("Bloomsbury Publishing USA".into()),
            published_date: book.published_date.clone(),
            page_count: Some(272),
            isbn: Some("9781635575644".into()),
            description: book.description.clone(),
            ..Default::default()
        };
        let conn = bookshelf_core::db::open(&db_path)?;
        let rows = edits::compare_for(&conn, &book, &candidate, &viewer)?;
        Ok(Some((candidate, rows)))
    })
}

fn seed(
    conn: &bookshelf_core::rusqlite::Connection,
    paths: &bookshelf_core::paths::AppPaths,
) -> bookshelf_core::Result<(User, String, String)> {
    let avery = create_user(conn, "Avery", None)?;
    create_user(conn, "Sam", None)?;
    let mut s = get_settings(conn, &avery.id)?;
    s.start_tab = "finished".into();
    update_settings(conn, &s)?;

    let today = Local::now().date_naive();
    let ago = |n: i64| Some(today - Days::days(n));
    let last_year = |m, d| NaiveDate::from_ymd_opt(today.year() - 1, m, d);
    #[rustfmt::skip]
    let books = [
        ("The Left Hand of Darkness", "Ursula K. Le Guin", "Ace Books", "1969", 304,
         "An envoy arrives alone on a frozen world whose people have no fixed sex, and has to learn who to trust before the winter closes in.",
         ago(12), None,
         "## Where I am\n\nJust crossed the **Gobrin Ice**. The pace has slowed right down and I don't mind at all.\n\n- Estraven is the real centre of the book\n- The weather is a character of its own\n\n> Light is the left hand of darkness.\n\nNext time: the *Handdara* chapters, and words like `shifgrethor`. ~~Skim~~ Read the ice slowly."),
        ("Middlemarch", "George Eliot", "William Blackwood and Sons", "1871", 880,
         "A whole town seen from the inside: marriages, ambitions and a new hospital, and the quiet ways people's choices bend one another's lives.",
         ago(3), None, ""),
        ("Piranesi", "Susanna Clarke", "Bloomsbury", "2020", 272,
         "A man lives in a house of endless halls and tides, keeping careful journals, until the notes he finds start to contradict what he remembers.",
         ago(34), ago(20),
         "# What stayed with me\n\nThe House is *beautiful and kind*, and I believed it completely. Reading the journals alongside the narrator felt like solving the mystery **with** him rather than ahead of him.\n\n## Moments\n\n1. The first time the tides flood the lower halls\n2. Finding the numbered pages\n3. The last chapter, all of it\n\n---\n\nI'd read it again in winter."),
        ("The Remains of the Day", "Kazuo Ishiguro", "Faber & Faber", "1989", 245,
         "An English butler drives across the country in 1956 and looks back on decades of service, and on what loyalty cost him.",
         ago(60), ago(48),
         "A careful, *restrained* voice that slowly lets you see everything he can't say. The pier scene near the end undid me."),
        ("A Wizard of Earthsea", "Ursula K. Le Guin", "Parnassus Press", "1968", 183,
         "A gifted, proud boy at a school for wizards unleashes a shadow on the world, and has to follow it to the edge of the sea.",
         ago(9), ago(2), "Short and *wise*. Names have power; so does knowing your own."),
        ("Dune", "Frank Herbert", "Chilton Books", "1965", 412,
         "On the desert planet Arrakis, the only source of the most valuable substance in the universe, a young heir is drawn into a war for its future.",
         last_year(9, 2), last_year(10, 14),
         "## Big ideas\n\n- Ecology as politics\n- The danger of **heroes**\n\nThe appendices are worth it. `Spice must flow.`"),
        ("Pride and Prejudice", "Jane Austen", "T. Egerton", "1813", 279,
         "Elizabeth Bennet and Mr Darcy misjudge each other at every turn in a sharp, funny novel of manners and money.",
         last_year(5, 1), last_year(5, 19), "Funnier than I remembered. ~~Darcy is awful~~ Darcy is *shy*."),
        ("Moby-Dick", "Herman Melville", "Harper & Brothers", "1851", 635,
         "Captain Ahab's obsessive hunt for the white whale, told by Ishmael, a sailor who signs on to the Pequod.",
         None, None, ""),
        ("The Overstory", "Richard Powers", "W. W. Norton", "2018", 502,
         "Nine strangers, each changed by a tree, are drawn together to try to save the last of the old forests.",
         None, None, "Recommended by Sam. Why do I want to read it? *Trees*, mostly."),
    ];
    let (mut piranesi, mut dune) = (String::new(), String::new());
    for (i, (title, author, publisher, year, pages, about, started, finished, body)) in
        books.into_iter().enumerate()
    {
        let book = find_or_create_book(
            conn,
            &NewBook {
                external_id: format!("/works/DEMO{}W", i + 1),
                title: title.into(),
                author: Some(author.into()),
                publisher: Some(publisher.into()),
                published_date: Some(year.into()),
                page_count: Some(pages),
                description: Some(about.into()),
                ..Default::default()
            },
        )?;
        let colour = [0x5c6e8fff, 0x9e6b59ff, 0x6b8273ff, 0xa08a52ff][i % 4];
        if let Some(pixbuf) =
            gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 360, 540)
        {
            pixbuf.fill(colour);
            let file = format!("{}.png", book.id);
            if pixbuf.savev(paths.cover_file(&file), "png", &[]).is_ok() {
                set_cover_path(conn, &book.id, &file)?;
            }
        }
        let input = SummaryInput {
            body: body.into(),
            started_on: started,
            finished_on: finished,
        };
        let entry = create_summary(conn, &avery.id, &book.id, &input)?;
        match title {
            "Piranesi" => piranesi = entry.id,
            "Dune" => dune = entry.id,
            _ => {}
        }
    }
    Ok((avery, piranesi, dune))
}
