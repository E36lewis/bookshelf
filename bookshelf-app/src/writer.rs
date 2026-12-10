//! The writing page: a quiet, centered column of monospace text in the
//! spirit of iA Writer. Markdown marks are dimmed, an optional focus mode
//! dims everything but the current sentence (and keeps it mid-screen), lists
//! carry on with Enter and nest with Tab, the caret keeps a few lines clear
//! of the page's edges, and the text autosaves as you type.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use bookshelf_core::export;
use bookshelf_core::models::*;
use bookshelf_core::text::edit::FormatAction;
use bookshelf_core::text::highlight::{self, StyleKind};
use bookshelf_core::text::lists::ListKey;
use bookshelf_core::writer::{prompts, word_count, WriterLayout, AUTOSAVE_MS};
use gtk::glib;

use crate::{display_path, editor, format, friendly, Ctx};

// Hotkeys: Ctrl+F focus mode, Ctrl+S save now, F11 full screen.
const KEY_FOCUS: gtk::gdk::Key = gtk::gdk::Key::f;
const KEY_SAVE: gtk::gdk::Key = gtk::gdk::Key::s;

struct Tags {
    heading: gtk::TextTag,
    bold: gtk::TextTag,
    italic: gtk::TextTag,
    quote: gtk::TextTag,
    code: gtk::TextTag,
    strike: gtk::TextTag,
    syntax: gtk::TextTag,
    dim: gtk::TextTag, // created last = highest priority, so it wins over the rest
}

impl Tags {
    fn new(buf: &gtk::TextBuffer) -> Self {
        let make = |name: &str| buf.create_tag(Some(name), &[]).expect("tag");
        let t = Self {
            heading: make("heading"),
            bold: make("bold"),
            italic: make("italic"),
            quote: make("quote"),
            code: make("code"),
            strike: make("strike"),
            syntax: make("syntax"),
            dim: make("dim"),
        };
        t.heading.set_weight(700);
        t.heading.set_scale(1.25);
        t.bold.set_weight(700);
        t.italic.set_style(gtk::pango::Style::Italic);
        t.quote.set_style(gtk::pango::Style::Italic);
        t.strike.set_strikethrough(true);
        t
    }
}

/// Tag colors follow the widget's text color, so light and dark both work.
fn recolor(tv: &gtk::TextView, t: &Tags) {
    let ink = tv.color();
    let with = |a: f32| gtk::gdk::RGBA::new(ink.red(), ink.green(), ink.blue(), a);
    t.syntax.set_foreground_rgba(Some(&with(0.38)));
    t.quote.set_foreground_rgba(Some(&with(0.72)));
    t.code.set_background_rgba(Some(&with(0.09)));
    t.dim.set_foreground_rgba(Some(&with(0.28)));
}

pub fn writer_page(ctx: &Rc<Ctx>, summary_id: &str) -> adw::NavigationPage {
    let loaded = get_summary(&ctx.conn, summary_id)
        .and_then(|s| get_book(&ctx.conn, &s.book_id).map(|b| (s, b)));
    let (summary, book) = match loaded {
        Ok(pair) => pair,
        Err(e) => return editor::error_page(&e.to_string()),
    };

    let settings =
        get_settings(&ctx.conn, &summary.user_id).unwrap_or_else(|_| UserSettings::defaults());
    let WriterLayout {
        column_width,
        wrap_gap,
        line_gap,
        ..
    } = WriterLayout::from_settings(&settings);

    let buffer = gtk::TextBuffer::new(None);
    buffer.set_text(&summary.body);
    buffer.place_cursor(&buffer.end_iter());
    let tags = Rc::new(Tags::new(&buffer));

    let text_view = gtk::TextView::builder()
        .buffer(&buffer)
        .wrap_mode(gtk::WrapMode::WordChar)
        .pixels_inside_wrap(wrap_gap)
        .pixels_below_lines(line_gap)
        .top_margin(40)
        .bottom_margin(360) // room to scroll the last line to mid-screen (more in a tall window, below)
        .left_margin(24)
        .right_margin(24)
        .vexpand(true)
        .css_classes(["writer"])
        .build();

    // Faint prompts on an empty page, gone as soon as you type.
    let prompt = gtk::Label::builder()
        .label(prompts(summary.milestone()))
        .wrap(true)
        .xalign(0.0)
        .valign(gtk::Align::Start)
        .margin_top(40) // matches the text view's margins, so it sits where you'll type
        .margin_start(24)
        .margin_end(24)
        .can_target(false)
        .visible(summary.body.is_empty())
        .css_classes(["writer-preview", "dim-label"])
        .build();
    let page_area = gtk::Overlay::builder().child(&text_view).build();
    page_area.add_overlay(&prompt);

    let status = gtk::Label::builder().css_classes(["writer-status"]).build();
    // Counted when the text is saved, not on every keystroke.
    let words = Rc::new(Cell::new(word_count(&summary.body)));
    set_status(&status, words.get(), true);

    let focus = Rc::new(Cell::new(false));
    let dirty = Rc::new(Cell::new(false));
    let pending_save: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    // Lines (first, last) the edit in progress touches. Recorded just before
    // GTK applies an insert or delete, and used by `changed` right after.
    let touched: Rc<Cell<Option<(i32, i32)>>> = Rc::default();

    // ---- saving ---------------------------------------------------------
    // Ok when everything is in the database (or nothing needed saving).
    let save_now: Rc<dyn Fn() -> Result<(), String>> = {
        let ctx = ctx.clone();
        let id = summary.id.clone();
        let buffer = buffer.downgrade(); // the buffer owns handlers holding this
        let dirty = dirty.clone();
        let status = status.clone();
        let words = words.clone();
        Rc::new(move || {
            let Some(buffer) = buffer.upgrade() else {
                return Ok(());
            };
            if !dirty.get() {
                return Ok(());
            }
            let body = full_text(&buffer);
            match update_summary_body(&ctx.conn, &id, &body) {
                Ok(()) => {
                    dirty.set(false);
                    words.set(word_count(&body));
                    set_status(&status, words.get(), true);
                    status.remove_css_class("error");
                    Ok(())
                }
                Err(e) => {
                    let message = friendly(&e);
                    status.set_label(&format!("Not saved: {message}"));
                    status.add_css_class("error");
                    Err(message)
                }
            }
        })
    };

    {
        let touched = touched.clone();
        buffer.connect_insert_text(move |_, at, text| {
            let first = at.line();
            touched.set(Some((first, first + text.matches('\n').count() as i32)));
        });
    }
    {
        let touched = touched.clone();
        buffer.connect_delete_range(move |_, start, _| {
            touched.set(Some((start.line(), start.line()))); // what's left joins one line
        });
    }
    {
        let tags = tags.clone();
        let focus = focus.clone();
        let dirty = dirty.clone();
        let status = status.clone();
        let words = words.clone();
        let save_now = save_now.clone();
        let prompt = prompt.clone();
        buffer.connect_changed(move |b| {
            prompt.set_visible(b.char_count() == 0);
            // Highlighting is per line, so only the edited lines need redoing.
            match touched.take() {
                Some((first, last)) => {
                    restyle_lines(b, &tags, first, last);
                    if focus.get() {
                        apply_focus(b, &tags, true);
                    }
                }
                None => restyle(b, &tags, focus.get()),
            }
            dirty.set(true);
            set_status(&status, words.get(), false);

            // One autosave timer, pushed back on every change.
            if let Some(old) = pending_save.borrow_mut().take() {
                old.remove();
            }
            let slot = pending_save.clone();
            let save_now = save_now.clone();
            let id = glib::timeout_add_local_once(Duration::from_millis(AUTOSAVE_MS), move || {
                slot.borrow_mut().take(); // it has fired; nothing left to cancel
                let _ = save_now(); // a failure shows in the status line; leaving rescues the text
            });
            *pending_save.borrow_mut() = Some(id);
        });
    }

    {
        // Pasting text copied from this page brings its old highlighting
        // along, applied after our per-line restyle; redo it once the paste lands.
        let tags = tags.clone();
        let focus = focus.clone();
        buffer.connect_paste_done(move |b, _| restyle(b, &tags, focus.get()));
    }

    // ---- focus mode -----------------------------------------------------
    // Keeping the line mid-page is done with the room around the caret, below.
    {
        let tags = tags.clone();
        let focus = focus.clone();
        buffer.connect_cursor_position_notify(move |b| {
            // Turning focus off clears the dimming (see the button), so
            // there's nothing to do here unless it's on.
            if focus.get() {
                apply_focus(b, &tags, true);
            }
        });
    }

    let focus_btn = gtk::ToggleButton::builder()
        .label("Focus")
        .tooltip_text("Focus mode (Ctrl+F): dim everything except the sentence you're writing")
        .build();
    {
        let tags = tags.clone();
        let focus = focus.clone();
        let buffer = buffer.clone();
        focus_btn.connect_toggled(move |btn| {
            focus.set(btn.is_active());
            apply_focus(&buffer, &tags, btn.is_active());
        });
    }

    if settings.focus_default {
        focus_btn.set_active(true);
    }

    // ---- list keys ------------------------------------------------------
    // Enter carries a list on, Tab and Shift+Tab nest and un-nest its items
    // (bookshelf_core::text::lists). Anywhere else, and while an input
    // method is composing, the keys do what they always do.
    {
        let composing = Rc::new(Cell::new(false));
        {
            let composing = composing.clone();
            text_view.connect_preedit_changed(move |_, preedit| {
                composing.set(!preedit.is_empty());
            });
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture); // before the text view's own
        let buffer = buffer.downgrade(); // the view owns the controller and the buffer
        keys.connect_key_pressed(move |_, key, _, state| {
            use gtk::gdk::{Key, ModifierType as M};
            let held = state & (M::SHIFT_MASK | M::CONTROL_MASK | M::ALT_MASK | M::SUPER_MASK);
            let list_key = match key {
                Key::Return | Key::KP_Enter if held.is_empty() => ListKey::Enter,
                Key::Tab | Key::KP_Tab if held.is_empty() => ListKey::Indent,
                Key::ISO_Left_Tab | Key::Tab | Key::KP_Tab if held == M::SHIFT_MASK => {
                    ListKey::Outdent
                }
                _ => return glib::Propagation::Proceed,
            };
            match buffer.upgrade() {
                Some(b) if !composing.get() && format::list_key(&b, list_key) => {
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        text_view.add_controller(keys);
    }

    // ---- colors follow the theme ---------------------------------------
    {
        let tags = tags.clone();
        let focus = focus.clone();
        let buffer = buffer.clone();
        text_view.connect_map(move |tv| {
            recolor(tv, &tags);
            restyle(&buffer, &tags, focus.get());
        });
    }
    let dark_handler = Cell::new(Some({
        // Weak ref, and disconnected when the page goes (see `hidden`).
        let weak = text_view.downgrade();
        let tags = tags.clone();
        let focus = focus.clone();
        adw::StyleManager::default().connect_dark_notify(move |_| {
            let weak = weak.clone();
            let tags = tags.clone();
            let focus = focus.clone();
            // Wait a beat so the palette swap has been applied before we read colors.
            glib::timeout_add_local_once(Duration::from_millis(80), move || {
                if let Some(tv) = weak.upgrade() {
                    recolor(&tv, &tags);
                    restyle(&tv.buffer(), &tags, focus.get());
                }
            });
        })
    }));

    // ---- layout ---------------------------------------------------------
    let title = adw::WindowTitle::new(&book.title, "Writing");
    let full_btn = gtk::Button::builder()
        .icon_name("view-fullscreen-symbolic")
        .tooltip_text("Full screen (F11)")
        .build();
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&title));
    header.pack_end(&full_btn);
    header.pack_end(&focus_btn);

    let clamp = adw::Clamp::builder()
        .maximum_size(column_width)
        .tightening_threshold(column_width - 120)
        .child(&page_area)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&clamp)
        .vexpand(true)
        .css_classes(["writer-surface"])
        .build();

    // ---- room around the caret --------------------------------------------
    // After an edit or a caret move from the keyboard (never a scroll of the
    // mouse's), a few lines stay clear between the caret and the page's top
    // and bottom; the view's bottom margin makes that room below the last
    // line. Focus mode keeps the line mid-page instead, on the same cue and
    // when it's turned on. A click never scrolls: in a drag, the page would
    // move under the pointer.
    {
        let queued = Rc::new(Cell::new(false));
        // The room wanted reaches past the page as it was last laid out (the
        // text grew): finished once the page has grown too.
        let unfinished = Rc::new(Cell::new(false));
        let view = text_view.downgrade(); // weak: the handlers live on the view, buffer and page
        let page = scroll.downgrade();
        let keep_room: Rc<dyn Fn()> = {
            let unfinished = unfinished.clone();
            let view = view.clone();
            let page = page.clone();
            let focus = focus.clone();
            Rc::new(move || {
                if queued.replace(true) {
                    return;
                }
                let queued = queued.clone();
                let unfinished = unfinished.clone();
                let view = view.clone();
                let page = page.clone();
                let focus = focus.clone();
                // Once per burst of changes and moves.
                glib::idle_add_local_once(move || {
                    queued.set(false);
                    if let (Some(tv), Some(scroll)) = (view.upgrade(), page.upgrade()) {
                        unfinished.set(!keep_caret_clear(&tv, &scroll, focus.get()));
                    }
                });
            })
        };
        let on_change = keep_room.clone();
        buffer.connect_changed(move |_| on_change());
        {
            let keep_room = keep_room.clone();
            text_view.connect_move_cursor(move |_, _, _, _| keep_room());
        }
        if focus.get() {
            keep_room(); // opened in focus mode: done once the page is laid out
        }
        focus_btn.connect_toggled(move |btn| {
            if btn.is_active() {
                keep_room();
            }
        });
        let focus = focus.clone();
        scroll.vadjustment().connect_changed(move |adj| {
            // However tall the window gets, the last line can still scroll
            // to mid-page (only ever grown, so it can't go back and forth).
            if let Some(tv) = view.upgrade() {
                let half = (adj.page_size() / 2.0) as i32;
                if tv.bottom_margin() < half {
                    tv.set_bottom_margin(half);
                }
            }
            if let (true, Some(tv), Some(scroll)) =
                (unfinished.get(), view.upgrade(), page.upgrade())
            {
                unfinished.set(!keep_caret_clear(&tv, &scroll, focus.get()));
            }
        });
    }

    let toolbar = adw::ToolbarView::new();
    toolbar.set_top_bar_style(adw::ToolbarStyle::Flat);
    toolbar.set_bottom_bar_style(adw::ToolbarStyle::Flat);
    toolbar.add_top_bar(&header);
    toolbar.add_top_bar(&format::bar(&text_view));
    toolbar.add_bottom_bar(&status);
    toolbar.set_content(Some(&scroll));
    toolbar.add_css_class("writer-page");

    let page = adw::NavigationPage::builder()
        .title(&book.title)
        .child(&toolbar)
        .build();

    // ---- full screen: the whole display, not just the app window ---------
    let toggle_fullscreen: Rc<dyn Fn()> = {
        let toolbar = toolbar.downgrade();
        let button = full_btn.downgrade();
        Rc::new(move || {
            let Some(toolbar) = toolbar.upgrade() else {
                return;
            };
            let Some(window) = toolbar.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let entering = !window.is_fullscreen();
            if entering {
                window.fullscreen();
            } else {
                window.unfullscreen();
            }
            if let Some(button) = button.upgrade() {
                button.set_icon_name(if entering {
                    "view-restore-symbolic"
                } else {
                    "view-fullscreen-symbolic"
                });
            }
        })
    };
    {
        let toggle = toggle_fullscreen.clone();
        full_btn.connect_clicked(move |_| toggle());
    }

    // ---- hotkeys ----------------------------------------------------------
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Local);
    shortcuts.set_propagation_phase(gtk::PropagationPhase::Capture); // run before the text view
    let ctrl = gtk::gdk::ModifierType::CONTROL_MASK;
    let plain = gtk::gdk::ModifierType::empty();

    add_shortcut(&shortcuts, KEY_FOCUS, ctrl, {
        let focus_btn = focus_btn.clone();
        move || {
            focus_btn.set_active(!focus_btn.is_active());
            true
        }
    });
    add_shortcut(&shortcuts, KEY_SAVE, ctrl, {
        // Autosave already runs; this is for the reflex. Failures show in the status line.
        let save_now = save_now.clone();
        move || {
            let _ = save_now();
            true
        }
    });
    add_shortcut(&shortcuts, gtk::gdk::Key::F11, plain, {
        let toggle = toggle_fullscreen.clone();
        move || {
            toggle();
            true
        }
    });
    add_shortcut(&shortcuts, gtk::gdk::Key::Escape, plain, {
        let toolbar = toolbar.downgrade();
        let toggle = toggle_fullscreen.clone();
        move || {
            let fullscreen = toolbar
                .upgrade()
                .and_then(|t| t.root())
                .and_downcast::<gtk::Window>()
                .is_some_and(|w| w.is_fullscreen());
            if fullscreen {
                toggle();
            }
            fullscreen // otherwise let Escape behave as usual
        }
    });
    add_shortcut(&shortcuts, gtk::gdk::Key::b, ctrl, {
        let buffer = buffer.clone();
        move || {
            format::apply(&buffer, FormatAction::Bold);
            true
        }
    });
    add_shortcut(&shortcuts, gtk::gdk::Key::i, ctrl, {
        let buffer = buffer.clone();
        move || {
            format::apply(&buffer, FormatAction::Italic);
            true
        }
    });
    toolbar.add_controller(shortcuts);

    // Closing the window while writing still saves the last few words. If
    // that fails, the window stays open and says where the text was rescued to.
    let close_guard: Rc<RefCell<Option<(gtk::Window, glib::SignalHandlerId)>>> = Rc::default();
    {
        let ctx = ctx.clone();
        let title = book.title.clone();
        let buffer = buffer.downgrade();
        let text_view = text_view.clone();
        let close_guard = close_guard.clone();
        let save_now = save_now.clone();
        page.connect_shown(move |p| {
            text_view.grab_focus();
            if close_guard.borrow().is_some() {
                return;
            }
            let Some(window) = p.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let ctx = ctx.clone();
            let title = title.clone();
            let buffer = buffer.clone();
            let save_now = save_now.clone();
            let force_close = Rc::new(Cell::new(false));
            let id = window.connect_close_request(move |w| {
                if force_close.get() {
                    return glib::Propagation::Proceed;
                }
                let Err(problem) = save_now() else {
                    return glib::Propagation::Proceed;
                };
                let body = buffer.upgrade().map(|b| full_text(&b)).unwrap_or_default();
                let rescued = rescue(&ctx, &title, &body, w);
                let dialog = adw::AlertDialog::builder()
                    .heading("Your writing couldn't be saved")
                    .body(format!("{problem}\n\n{rescued}"))
                    .build();
                dialog.add_responses(&[("keep", "Keep Open"), ("close", "Close Anyway")]);
                dialog.set_response_appearance("close", adw::ResponseAppearance::Destructive);
                dialog.set_default_response(Some("keep"));
                dialog.set_close_response("keep");
                let force_close = force_close.clone();
                let window = w.downgrade();
                dialog.connect_response(Some("close"), move |_, _| {
                    force_close.set(true);
                    if let Some(w) = window.upgrade() {
                        w.close();
                    }
                });
                dialog.present(Some(w));
                glib::Propagation::Stop
            });
            *close_guard.borrow_mut() = Some((window, id));
        });
    }
    page.connect_hidden(move |_| {
        if let Some((window, id)) = close_guard.borrow_mut().take() {
            window.disconnect(id);
        }
        if let Some(id) = dark_handler.take() {
            adw::StyleManager::default().disconnect(id);
        }
    });
    {
        let ctx = ctx.clone();
        let title = book.title.clone();
        let buffer = buffer.downgrade();
        let save_now = save_now.clone();
        page.connect_hiding(move |p| {
            if let Err(problem) = save_now() {
                // Already leaving, so keep the text somewhere and say where.
                let body = buffer.upgrade().map(|b| full_text(&b)).unwrap_or_default();
                let rescued = rescue(&ctx, &title, &body, p);
                let toast = adw::Toast::builder()
                    .title(format!("“{title}” couldn't be saved: {problem} {rescued}"))
                    .use_markup(false)
                    .timeout(0) // stays until dismissed
                    .build();
                ctx.toasts.add_toast(toast);
            }
            // Leaving the writer also leaves full screen.
            if let Some(window) = p.root().and_downcast::<gtk::Window>() {
                window.unfullscreen();
            }
        });
    }
    page
}

/// When the database won't take the text, keep it anyway: a recovery file
/// if possible, otherwise the clipboard. Returns a sentence saying where.
fn rescue(ctx: &Ctx, title: &str, body: &str, near: &impl IsA<gtk::Widget>) -> String {
    match export::save_recovery_copy(&ctx.paths, title, body) {
        Ok(path) => format!("A copy of your text is in {}.", display_path(&path)),
        Err(e) => {
            near.clipboard().set_text(body);
            format!(
                "A recovery copy couldn't be written either ({}), so your text was copied \
                 to the clipboard. Paste it somewhere safe before closing Bookshelf.",
                friendly(&e)
            )
        }
    }
}

pub(crate) fn add_shortcut(
    controller: &gtk::ShortcutController,
    key: gtk::gdk::Key,
    modifiers: gtk::gdk::ModifierType,
    action: impl Fn() -> bool + 'static,
) {
    let trigger = gtk::KeyvalTrigger::new(key, modifiers);
    let action = gtk::CallbackAction::new(move |_, _| {
        if action() {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    controller.add_shortcut(gtk::Shortcut::new(Some(trigger), Some(action)));
}

fn full_text(buffer: &gtk::TextBuffer) -> String {
    buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string()
}

fn set_status(label: &gtk::Label, words: usize, saved: bool) {
    let noun = if words == 1 { "word" } else { "words" };
    let state = if saved { "Saved" } else { "Saving…" };
    label.set_label(&format!("{words} {noun}  ·  {state}"));
}

/// Lines kept clear between the caret and the top and bottom of the page.
const CARET_ROOM_LINES: f64 = 3.0;

/// Scrolls just enough that `CARET_ROOM_LINES` lines of the page show
/// above and below the caret's line (as far as the window allows). False
/// if the page, as last laid out, ends too soon for that: the text has just
/// grown, and it's worth another go once the page has too.
///
/// `centre` (focus mode) puts the caret's line mid-page instead: typewriter
/// scrolling. The view's own `scroll_to_mark` can't do that here: the view
/// is as tall as its text and a viewport scrolls it, so to the view every
/// line is already showing.
fn keep_caret_clear(tv: &gtk::TextView, scroll: &gtk::ScrolledWindow, centre: bool) -> bool {
    let buffer = tv.buffer();
    let caret = tv.iter_location(&buffer.iter_at_mark(&buffer.get_insert()));
    let (x, y) = tv.buffer_to_window_coords(gtk::TextWindowType::Widget, caret.x(), caret.y());
    // The text view sits in a clamp in the scrolled window's viewport. The
    // caret is found on the clamp, the whole page, whose layout doesn't move
    // as the page scrolls; less the adjustment's value, that's where it is in
    // the window (0 is the page's top). Its place on screen read from the
    // widgets would lag: they move at the next frame, so a second key before
    // then (or the retry below) would count the same scroll twice.
    let content = scroll
        .child()
        .and_downcast::<gtk::Viewport>()
        .and_then(|viewport| viewport.child());
    let at = gtk::graphene::Point::new(x as f32, y as f32);
    let Some(at) = content.and_then(|c| tv.compute_point(&c, &at)) else {
        return true;
    };
    let adj = scroll.vadjustment();
    let at = f64::from(at.y()) - adj.value();
    let line = f64::from(caret.height().max(1));
    // A line of the page is the caret's height and the gap below a line.
    let room = CARET_ROOM_LINES * (line + f64::from(tv.pixels_below_lines().max(0)));
    let page = adj.page_size();
    let (top, bottom) = (at - room, at + line + room);
    let by = if centre {
        at + line / 2.0 - page / 2.0
    } else if bottom > page && top - (bottom - page) >= 0.0 {
        bottom - page
    } else if top < 0.0 && bottom - top <= page {
        top
    } else {
        return true; // already clear, or a window too short for the room
    };
    let wanted = adj.value() + by;
    let value = wanted.min(adj.upper() - page).max(adj.lower());
    if (value - adj.value()).abs() >= 1.0 {
        adj.set_value(value);
    }
    wanted <= adj.upper() - page + 1.0
}

// ------------------------------------------------------------ styling

fn restyle(buf: &gtk::TextBuffer, t: &Tags, focus: bool) {
    let (start, end) = buf.bounds();
    buf.remove_all_tags(&start, &end);
    highlight(buf, t);
    apply_focus(buf, t, focus);
}

/// Dim everything except the sentence around the cursor.
fn apply_focus(buf: &gtk::TextBuffer, t: &Tags, on: bool) {
    let (start, end) = buf.bounds();
    buf.remove_tag(&t.dim, &start, &end);
    if !on {
        return;
    }
    buf.apply_tag(&t.dim, &start, &end);

    let cursor = buf.iter_at_offset(buf.cursor_position());
    let mut from = cursor;
    if !from.starts_sentence() {
        from.backward_sentence_start();
    }
    let mut to = cursor;
    to.forward_sentence_end();
    buf.remove_tag(&t.dim, &from, &to);
}

/// Re-highlight just lines `first..=last` (focus dimming is left to the caller).
fn restyle_lines(buf: &gtk::TextBuffer, t: &Tags, first: i32, last: i32) {
    let start = buf.iter_at_line(first).unwrap_or_else(|| buf.end_iter());
    let mut end = buf.iter_at_line(last).unwrap_or_else(|| buf.end_iter());
    if !end.ends_line() {
        end.forward_to_line_end();
    }
    buf.remove_all_tags(&start, &end);
    let chars: Vec<char> = buf.text(&start, &end, false).chars().collect();
    style_lines(buf, t, &chars, start.offset() as usize);
}

fn highlight(buf: &gtk::TextBuffer, t: &Tags) {
    let chars: Vec<char> = full_text(buf).chars().collect();
    style_lines(buf, t, &chars, 0);
}

/// `chars` is whole lines of the buffer, starting at offset `base`.
fn style_lines(buf: &gtk::TextBuffer, t: &Tags, chars: &[char], base: usize) {
    for span in highlight::spans_of_chars(chars) {
        let tag = match span.kind {
            StyleKind::Heading => &t.heading,
            StyleKind::Bold => &t.bold,
            StyleKind::Italic => &t.italic,
            StyleKind::Quote => &t.quote,
            StyleKind::Code => &t.code,
            StyleKind::Strike => &t.strike,
            StyleKind::Syntax => &t.syntax,
        };
        let s = buf.iter_at_offset((base + span.start) as i32);
        let e = buf.iter_at_offset((base + span.end) as i32);
        buf.apply_tag(tag, &s, &e);
    }
}

#[cfg(test)]
mod tests {
    //! The room around the caret, on the real writing page in a real
    //! window. It needs a display, so it only runs with
    //! BOOKSHELF_GTK_TESTS=1. CI sets it and gives it an off-screen X
    //! server; it doesn't run by default so a window doesn't pop up on
    //! your desktop. To run it locally (Xvfb is in the xvfb package):
    //!
    //!     BOOKSHELF_GTK_TESTS=1 GDK_BACKEND=x11 xvfb-run -a \
    //!         cargo test -p bookshelf-app caret
    //!
    //! Not broadway: with no browser watching, it sometimes stops drawing.

    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::time::Instant;

    use bookshelf_core::openlibrary::OpenLibrary;
    use bookshelf_core::paths::AppPaths;

    fn find<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>) -> Option<T> {
        let mut child = root.as_ref().first_child();
        while let Some(w) = child {
            if let Ok(t) = w.clone().downcast::<T>() {
                return Some(t);
            }
            if let Some(t) = find::<T>(&w) {
                return Some(t);
            }
            child = w.next_sibling();
        }
        None
    }

    /// Runs the app's main loop until `done`, for at most `secs`.
    fn run_until(secs: f64, mut done: impl FnMut() -> bool) -> bool {
        let main = glib::MainContext::default();
        let start = Instant::now();
        while start.elapsed().as_secs_f64() < secs {
            if done() {
                return true;
            }
            while main.iteration(false) {}
            std::thread::sleep(Duration::from_millis(5));
        }
        done()
    }

    fn settle(secs: f64) {
        run_until(secs, || false);
    }

    /// Only what's ready now: idle callbacks, but rarely a new frame. Keys
    /// pressed this close together (a held key, a fast typist on a busy
    /// machine) come before the widgets have moved.
    fn pump() {
        let main = glib::MainContext::default();
        while main.iteration(false) {}
    }

    /// Whole lines of the page showing above and below the caret's line, as
    /// the widgets are drawn (not as `keep_caret_clear` works it out).
    fn lines_clear(tv: &gtk::TextView, scroll: &gtk::ScrolledWindow) -> (f64, f64) {
        let buffer = tv.buffer();
        let caret = tv.iter_location(&buffer.iter_at_mark(&buffer.get_insert()));
        let (x, y) = tv.buffer_to_window_coords(gtk::TextWindowType::Widget, caret.x(), caret.y());
        let at = gtk::graphene::Point::new(x as f32, y as f32);
        let at = f64::from(tv.compute_point(scroll, &at).expect("on the page").y());
        let height = f64::from(caret.height());
        let pitch = height + f64::from(tv.pixels_below_lines());
        let page = scroll.vadjustment().page_size();
        (at / pitch, (page - at - height) / pitch)
    }

    #[test]
    fn caret_keeps_room_while_typing_and_focus_mode_centres_it() {
        if std::env::var_os("BOOKSHELF_GTK_TESTS").is_none() {
            eprintln!("skipped: needs a display; set BOOKSHELF_GTK_TESTS=1 (see the module)");
            return;
        }
        gtk::init().expect("a display (see the module's note)");
        adw::init().expect("libadwaita");
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_enable_animations(false);
            settings.set_gtk_xft_dpi(96 * 1024); // broadway reports none
        }

        let dir = std::env::temp_dir().join(format!("bookshelf-caret-{}", std::process::id()));
        let paths = AppPaths::in_dir(&dir).unwrap();
        let conn = bookshelf_core::db::open(&paths.db_path).unwrap();
        let user = create_user(&conn, "Test", None).unwrap();
        let book = find_or_create_book(
            &conn,
            &NewBook {
                external_id: "/works/TEST1W".into(),
                title: "A long one".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let body: Vec<String> = (1..=60)
            .map(|i| format!("Paragraph {i}, with a few words in it."))
            .collect();
        let input = SummaryInput {
            body: body.join("\n\n"),
            started_on: None,
            finished_on: None,
        };
        let summary = create_summary(&conn, &user.id, &book.id, &input).unwrap();

        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let ctx = Rc::new(crate::Ctx {
            conn,
            paths,
            nav: nav.clone(),
            ol: OpenLibrary::new().unwrap(), // never used: no network
            toasts: toasts.clone(),
            home_refresher: RefCell::default(),
            covers: RefCell::new(HashMap::new()),
        });
        let window = adw::Window::builder()
            .default_width(1000)
            .default_height(700)
            .content(&toasts)
            .build();
        let page = writer_page(&ctx, &summary.id);
        nav.push(&page);
        window.present();

        let tv = find::<gtk::TextView>(&page).unwrap();
        let scroll = find::<gtk::ScrolledWindow>(&page).unwrap();
        let focus_btn = find::<gtk::ToggleButton>(&page).unwrap();
        tv.grab_focus();
        settle(1.0);

        // Each step, once the page has been drawn and nothing moves.
        let check = |what: &str, ok: &dyn Fn(f64, f64) -> bool| {
            run_until(5.0, || {
                let (above, below) = lines_clear(&tv, &scroll);
                ok(above, below)
            });
            settle(0.1);
            let (above, below) = lines_clear(&tv, &scroll);
            let adj = scroll.vadjustment();
            assert!(
                ok(above, below),
                "{what}: {above:.2} lines above the caret, {below:.2} below \
                 (scrolled to {:.0} of {:.0}, page {:.0})",
                adj.value(),
                adj.upper(),
                adj.page_size()
            );
        };
        let room = |_: f64, below: f64| (below - CARET_ROOM_LINES).abs() < 0.1;
        let room_above = |above: f64, _: f64| (above - CARET_ROOM_LINES).abs() < 0.1;
        let centred = |above: f64, below: f64| (above - below).abs() < 0.1;

        // Ctrl+End, then write on at the end: words that wrap, and new lines.
        tv.emit_move_cursor(gtk::MovementStep::BufferEnds, 1, false);
        check("the end of the text", &room);
        for line in 0..2 {
            tv.emit_insert_at_cursor("\n");
            check(&format!("Enter {line}"), &room);
            for word in 0..12 {
                tv.emit_insert_at_cursor("words ");
                check(&format!("line {line}, word {word}"), &room);
            }
        }
        // The same, faster than the page is drawn: one scroll mustn't be
        // counted twice.
        for _ in 0..3 {
            tv.emit_insert_at_cursor("\n");
            pump();
            for _ in 0..12 {
                tv.emit_insert_at_cursor("words ");
                pump();
            }
        }
        check("quick typing", &room);
        // Back up the page by keyboard, a held arrow key: the room is kept
        // above too.
        for _ in 0..25 {
            tv.emit_move_cursor(gtk::MovementStep::DisplayLines, -1, false);
            pump();
        }
        check("up 25 lines", &room_above);
        // A scroll of the mouse's is left where it is.
        scroll.vadjustment().set_value(0.0);
        settle(0.5);
        assert_eq!(scroll.vadjustment().value(), 0.0, "the page scrolled back");

        // Focus mode: the line being written stays mid-page.
        focus_btn.set_active(true);
        check("focus mode on", &centred);
        tv.emit_move_cursor(gtk::MovementStep::BufferEnds, 1, false);
        check("focus mode, the end", &centred);
        for word in 0..12 {
            tv.emit_insert_at_cursor("words ");
            check(&format!("focus mode, word {word}"), &centred);
        }
        tv.emit_insert_at_cursor("\n");
        check("focus mode, Enter", &centred);

        window.destroy();
        drop(ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
