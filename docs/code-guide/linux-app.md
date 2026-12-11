# The Linux app and the command-line tool

This guide covers two folders:

- `bookshelf-app/`: the Linux desktop app, built with GTK 4 and libadwaita.
- `bookshelf-cli/`: a small terminal tool for poking at the shared core.

It is written for people. It explains what each file is for and why some
of the code looks the way it does.

## How it fits together

Bookshelf has one shared Rust library, `bookshelf-core`. It holds the
database, the book sources, the Markdown rules and most of the wording.
The Mac and Windows apps reach it through a wrapper (`bookshelf-ffi`). The
Linux app is also written in Rust, so it calls `bookshelf-core` directly.

The app is one window. Inside it is a stack of pages (an
`adw::NavigationView`). You push a page to go forward and pop it to go
back. The usual path is:

1. **Profiles** ("Who's reading?") in `main.rs`.
2. **Home**: the three shelves (Reading, Finished, Eventually) in `main.rs`.
3. **Book page** in `editor.rs`.
4. **Writing page** in `writer.rs`, or the **reading view** in `reader.rs`.

From the home page you can also open **Add a book** (`search.rs`),
**Settings** (`settings.rs`) and the **User Manual** (`help.rs`).

Three dialogs open over the book page, from its "⋯" menu: **Edit details**
(`book_form.rs`, which also adds a book by hand from the search page),
**Update from a source** (`update.rs`) and **Edit history** (`history.rs`).

### Shared state

`Ctx` in `main.rs` is the state every page shares. It holds the database
connection, the data folder paths, the navigation stack, the book sources,
the app-wide toast overlay, a cache of decoded covers, and a hook to reload
the home page. Pages get an `Rc<Ctx>`.

### Data flow

- Pages read straight from the database with the functions in
  `bookshelf_core::models` (for example `get_summary`, `list_summaries`).
- Changes are written straight back the same way. There is no separate
  "save" step, except for the writing page, which autosaves, and the two
  book dialogs (Edit details, Update from a source), which save when you
  press their button.
- The home page asks the core (`present::shelf_view`) how to lay out each
  shelf: the cards, the year headings, the dated lines and the counts. The
  app only turns that into widgets.
- Shared behaviour lives in the core, so all three apps match: the
  keyboard shortcut table, Markdown parsing, list keys, highlighting,
  accent shades, the writing page's layout, and the words for edits and
  updates. The GTK code is glue.
- A book's details (title, author, cover and so on) belong to the book,
  not to a profile, so every profile on the computer sees the same
  details. Every change is recorded in the core's edit history (the
  `book_changes` table): who made it, which details, and whether it was a
  hand edit, an update from a source or a book added by hand. The book
  page and the shelf name who edited a book: "Edited by you", "Edited by
  Sam", or just "Edited" once that profile has been deleted, and
  "Multiple editors" when more than one profile's edits are still in
  place. The core works out who (`history::book_editors`) and the words
  (`Editors::pill`, `present.rs`).

### Threads

The UI thread owns the one main database connection. Slow work never runs
on it:

- Network work and saving books (searching, looking a book up for an
  update, saving a picked book, saving an edit or an update) run through
  `on_thread` in `main.rs`. It starts a new thread for each job, inside
  `glib::spawn_future_local`, and the result comes back to the UI thread.
  The search asks up to seven sources at once and some are slow (the
  Library of Congress can take half a minute). With a thread each, a slow
  source never takes a place in GLib's shared worker pool, which the
  covers below use.
- Image decoding (covers, and the search results' thumbnails, which are
  fetched and decoded in one go) uses `glib::spawn_future_local` with
  `gio::spawn_blocking` inside it. The blocking part runs on GLib's
  worker pool; the result comes back to the UI thread.
- A worker that needs the database opens **its own** connection. SQLite
  connections are not shared across threads.
- Daily backups run on a plain `std::thread`.

### Weak references

You will see `downgrade()` and `upgrade()` everywhere. GTK widgets own
their signal handlers. If a handler held a strong reference back to its
own widget (or to the page), neither would ever be freed. So handlers hold
weak references and check that the widget still exists.

The same goes for a page's own state. The search page and the update
dialog keep their widgets in one struct, shared as an `Rc`. Handlers on
those widgets must not hold that `Rc` strongly, or the widgets and the
state would keep each other alive after the page closes. So:

- One strong reference lives on the page or dialog itself, in a handler
  of its own (the search page's `hidden`, the update dialog's `closed`).
  When the page or dialog is freed, that handler goes, and the state with
  it.
- Every handler on a widget inside uses `weakly` (in `main.rs`), which
  holds the state weakly and does nothing once it is gone.
- A job that is still running (a search, a lookup) may hold the state
  strongly until it finishes. It is not a cycle: the job ends.

A handler that only needs its own widget takes it from its argument (the
`btn` in `connect_clicked(move |btn| …)`) instead of holding a clone.

### Markup gotchas

Many GTK labels read Pango markup, a small HTML-like language. Text that
contains `&` or `<` would break it, or even vanish.

- Toasts are made with `plain_toast`, which turns markup off.
- Status page descriptions are always markup, so text going into them is
  escaped with `glib::markup_escape_text`.
- The Markdown renderer escapes every bit of text it outputs.

### Debug builds

A debug build uses the app id `com.bookshelf.Bookshelf.Devel`, so it can
run next to the installed app instead of handing over to it. It still
opens the **same journal** in `~/.local/share/bookshelf`, unless you set
`BOOKSHELF_DIR` to another folder. Use a scratch folder while developing.

### Frozen tests

A few tests compare new code with a frozen copy of older code: the old
Markdown renderer, the old accent colours, the old shortcuts window. They
prove a refactor changed nothing. Never edit the frozen copies.

### Where to start reading

Start in `main.rs`: `main`, then `build_ui`, then `profiles_page` and
`home_page`. Then read `editor.rs` and `writer.rs`.

---

## bookshelf-app/src/main.rs

The entry point. It opens the journal, builds the window, and holds the
profiles page and the home page (the shelves). It also holds the small
helpers the other files share.

Startup:

- `APP_ID`: the application id. Debug builds get their own (see above).
- `main`: turns on logging to stderr, installs the theme, and starts the
  app. It also tells GTK not to select all of a label's text when the
  label gets keyboard focus. Titles, book details and the manual are
  selectable so you can copy from them, but by default GTK would
  highlight their text as a page opens.
- `build_ui`: if the app is launched again while it is running, the open
  window is brought forward instead of opening a second one. Otherwise it
  opens the journal and builds the window. It also:
  - adds F1 (the manual) and Ctrl+? (the shortcuts window) for the whole
    window;
  - makes today's backup, and checks again every hour (still one copy a
    day), so backups keep happening if Bookshelf stays open for days;
  - on quit, folds the database's write-ahead log back into the journal
    (`db::checkpoint`). A stale log left beside the file would be replayed
    onto a restored backup.
- `open_journal`: finds the data folder, opens the database and sets up
  the book sources. Any failure becomes one sentence for people.
- `startup_error`: shown instead of the app when the journal can't be
  opened, so the window explains itself rather than crashing. It points at
  the daily backups.
- `back_up_in_background`: today's safety copy, on its own thread and its
  own database connection.

Shared helpers:

- `Ctx`: the shared app state (see "Shared state" above).
  `refresh_home` reloads the home lists, for example after an Undo.
- `plain_toast`: a toast that shows its text as plain text, not markup.
- `friendly`: an error as a sentence for people ("That name is already
  taken.").
- `on_thread`: runs one job on a new thread (named `bookshelf-network`)
  and hands its result back through a one-shot channel
  (`futures-channel`). It returns `None` if the thread couldn't start or
  the job panicked; callers treat that as a failure.
- `weakly`: wraps a widget's handler so it holds a page's shared state
  weakly, and does nothing once the state is gone (see "Weak references"
  above).
- `sources_for`: the book sources for one profile. It reads the
  profile's email fresh each time (it may have changed in Settings) and
  gives it to Open Library only, as contact information.
- `display_path`: a path with the home folder shown as `~`.
- `PageKeys`: keyboard shortcuts that belong to one page. They act only
  while that page is the one showing. They are handled before anything
  else on the page, so pressing "1" switches shelves instead of starting a
  type-to-search. An action returns false to let the key through.
- `email_row`: the optional email field, used when creating and editing a
  profile. A visible information icon and tooltip explain that the email
  goes only to Open Library, with searches and cover downloads, so they
  can get in touch if there is a problem. No other source gets it.
- `cover_picture`: a book's cover, or an empty tinted box when there is
  none. The image is decoded on a worker thread and fills in when ready.
  It is decoded at twice the size on screen, so it stays sharp on
  high-density displays. Covers at the shelf size (`LIST_COVER`, 104×156)
  are kept decoded in memory, keyed by file name. That is safe because a
  cover file never changes: a new cover (from an edit or an update) is
  saved under a new name.
- `cover_file_picture`: the same, for a cover file name rather than a
  book. The update dialog uses it to show the cover you have now.
- `load_cover`: decodes a cover file, scaled. It refuses images over 40
  million pixels: a small file can still decode to gigabytes. The edit
  form uses it too, to preview an image you pick.

The profiles page:

- `profiles_page`: the list of profiles and a "New profile" form (name and
  optional email). On first run the heading reads "Welcome" instead of
  "Who's reading?". Each time the page shows, the neutral default look is
  applied, since nobody is chosen yet. If the profiles can't be read, a
  toast says so; showing "Welcome" would suggest the journal is empty.
- Creating a profile checks the email first, so a bad email doesn't leave
  a half-made profile behind.
- `populate_profiles`: fills the list. On a read error the list is left as
  it was.
- `label_then_icon`: a button label with an icon after it ("Create
  profile →").

The home page (the shelves):

- `TABS`: the three shelves. For each: its internal name, tab title, icon,
  milestone, page heading and empty-shelf text.
- `Tab`: one shelf. It holds the card grid, the count line, the empty
  state and the "Add a book" button.
  - `filter`: shows the cards that match the shelf search (all of them
    when there is no search) and the empty state when none match. Year
    headings have no text to match, so they hide while searching.
  - `card`: finds the card for a summary id. Each card's widget name is
    its summary id.
  - `show_empty_state`: an invitation normally, "No matches" while
    searching.
- `home_page`: builds the page. Things worth knowing:
  - Search state (the query, its words, and per summary the text it can be
    found by) is shared by all three tabs.
  - The shelf search opens with Ctrl+F or the search button. You can also
    just start typing. Closing the search clears it, so everything shows
    again.
  - Shortcuts: Ctrl+N adds a book, Ctrl+, opens Settings, Ctrl+F searches,
    and 1, 2, 3 (also on the keypad) switch shelves. While the search is
    open, digits go into the search instead.
  - The `refresh` closure rebuilds the lists each time the page shows. It
    skips the rebuild when nothing changed, so coming back from a book you
    only looked at doesn't rebuild every card. "Changed" means any of:
    writes on this connection (`total_changes`), writes by other
    connections such as cover downloads from worker threads (SQLite's
    `PRAGMA data_version`), or a new day (dated lines like "day 12").
  - When you come back from a book, the keyboard focus returns to its
    card, even when the shelf was rebuilt meanwhile and the card is a new
    widget.
- `shelf_tabs`: the three shelves as a row of pill buttons (styled in
  `style.css`), used instead of libadwaita's view switcher. Like it, they
  are a tab list to screen readers, with one tab selected. They follow the
  stack when something else, such as the 1/2/3 keys, changes the shelf.
- `populate_list`: fills one shelf from the core's layout of it. Finished
  books are grouped under year headings. Who edited each book comes from
  one query for the whole shelf (`history::shelf_editors`), handed to
  each card. If the shelf can't be read, the
  cards already showing are kept (an empty shelf would look like lost
  books) and a toast explains.
- `year_heading`: "2026 · 12 books" above that year's finished books.
- `book_card`: one entry as a card: cover, title, author, a dated line and
  a taste of what you wrote. If the book's details were edited, a round
  pencil badge sits on the cover's top right corner (`pills::edited_badge`),
  with "Edited by you", "Edited by Sam" or "Edited" as its tooltip. To
  screen readers the card is a single button named by all of that in one
  sentence, the editor's words included; the parts inside are hidden
  (the cover is decoration).
- `card_label`: a centred card line, cut short after a number of lines.

## bookshelf-app/src/editor.rs

The book page: what the book is, when you read it, and your summary shown
as a finished page. Writing itself happens on the writing page.

- `summary_page`: builds the page.
  - At the top: the cover, then title, subtitle, author and a line with
    publisher, date and page count. The text is selectable.
  - Under those, pills: where the book came from ("From Open Library",
    "From Inventaire", "Added by hand"), and, if its details were edited,
    a filled pill naming who ("Edited by you", "Edited by Sam",
    "Edited"). Then a line saying what changed and when, from the core
    (`present::edited_line`): "You changed: publisher, ISBN · " and the
    day, in the profile's date format.
  - "About this book": the description, in an expander, when there is
    one. Under it, "Description from Wikipedia (CC BY-SA)" when the core
    says the text is Inventaire's own (`Book::description_credit`):
    Inventaire's descriptions come from Wikipedia. The credit is not shown
    for a description that came from another source, or that someone
    edited.
  - "Reading dates": two date pickers. A date is saved the moment you pick
    it. You can't start after you finished, or finish before you started:
    those days are greyed out. The group's description says how many days
    the book took.
  - "My summary": the summary rendered from Markdown on a card. Clicking
    the card opens the writer. The Read button only shows when there is
    something to read. The Write button says "Edit" once there is text.
  - When more than one profile's edits are in place, the pill says
    "Multiple editors" and is a button (`pills::edited_pill_button`): it
    opens the edit history. With one editor it stays a plain pill.
  - The "⋯" menu has **Edit details…** (`book_form.rs`), **Update from a
    source…** (`update.rs`), **Edit history…** (`history.rs`, shown once
    the book has any history: edited, updated from a source or added by
    hand, whoever did it), then **Read it again** (a
    new entry for the same book, started today) and **Remove from my
    shelf**.
  - After an edit or an update, the top of the page and "About this book"
    are redrawn from the saved book (`show_book`), and the page title
    follows. A toast says "Details saved" or "Updated from Inventaire".
  - Remove happens at once, with a way back. The whole entry is kept in
    memory first, so the Undo button on the toast (10 seconds) can put it
    back exactly as it was. The toast names the book by its current title,
    so a title changed with Edit details shows the new one.
  - Keys: E to write, R to read (only when there is something to read).
  - Coming back from the writer or the reader, the preview is redrawn with
    the latest text.
  - When the page opens, the focus goes to the page itself, not the
    selectable title (which would show a text cursor). Arrow keys then
    scroll right away.
- `show_book`: fills the top of the page and "About this book" for a
  book, as seen by one profile (the viewer decides "you" or a name).
- `refresh_preview`: redraws the summary card and the Write/Read buttons.
- `days_text`: "Finished in 3 days", "Finished the same day".
- `error_page`: a page saying a book couldn't be opened. The writer and
  reader use it too.

## bookshelf-app/src/writer.rs

The writing page: a quiet, centred column of monospace text, in the
spirit of iA Writer.

- Markdown marks are dimmed, and headings, bold and so on are styled as
  you type.
- Focus mode dims everything except the sentence you are writing, and
  keeps your line in the middle of the page.
- Lists carry on with Enter and nest with Tab.
- The caret keeps a few lines clear of the page's top and bottom.
- The text autosaves as you type.

Main parts:

- `writer_page`: builds the page and wires everything together. The
  sections below follow its order.
- `Tags`: the text styles (heading, bold, italic, quote, code, strike,
  syntax marks, and focus-mode dimming). The dimming tag is created last.
  GTK gives later tags higher priority, so dimming wins over the others.
- `recolor`: tag colours are made from the widget's own text colour at
  different strengths, so light and dark themes both work. It runs when
  the view is shown, and shortly (80 ms) after a light/dark switch, once
  the new palette has been applied.

Saving:

- `save_now`: writes the text to the database if it changed. On failure
  the status line says "Not saved: …".
- One autosave timer, pushed back on every change (the delay comes from
  the core, `AUTOSAVE_MS`). Ctrl+S saves at once, for the reflex.
- The word count is updated when the text is saved, not on every
  keystroke. `set_status` shows "123 words · Saved" or "Saving…".
- An empty page shows faint prompts (from the core) where you will type.
  They vanish as soon as you type.

Styling as you type:

- Highlighting is per line, so after an edit only the touched lines are
  restyled (`restyle_lines`). Just before GTK applies an insert or delete,
  a handler records which lines it touches; the `changed` handler uses
  that right after. If nothing was recorded, the whole text is restyled
  (`restyle`).
- Pasting text copied from this page brings its old styling along, and
  GTK applies it after our restyle. So the whole text is restyled again
  once a paste lands.
- `style_lines` and `highlight` apply the core's highlight spans
  (`text::highlight`) as tags.
- `apply_focus`: focus mode. Dims everything, then un-dims the sentence
  around the caret (GTK's own sentence boundaries). Turning focus off
  clears the dimming.

List keys:

- Enter, Tab and Shift+Tab are caught before the text view sees them.
  `format::list_key` asks the core whether the key means something here
  (carry the list on, nest, un-nest). If not, the key does what it always
  does.
- While an input method is composing text (for example typing Japanese),
  the keys are always left alone.

Room around the caret (issue #44):

- `CARET_ROOM_LINES`: three lines kept clear above and below the caret.
- `keep_caret_clear`: scrolls just enough to keep that room, as far as the
  window allows. In focus mode it centres the caret's line instead
  (typewriter scrolling). It returns false if the page, as last laid out,
  ends too soon: the text has just grown, and it is worth another try once
  the page has grown too.
- Why not GTK's own `scroll_to_mark`? The text view is as tall as its
  text, and a scrolled window moves it. To the text view every line is
  already showing, so it never scrolls.
- How it measures: it finds the caret on the clamp (the whole page), whose
  layout does not move as you scroll, then subtracts the scroll position.
  Reading the caret's place on screen from the widgets would lag a frame.
  A second key pressed before the next frame would then count the same
  scroll twice.
- When it runs: after an edit or a caret move from the keyboard, once per
  burst (queued to an idle callback), and when focus mode is turned on.
  Never after a mouse scroll: the page stays where you scrolled it. A
  click never scrolls either, because during a drag the page would move
  under the pointer.
- When the page grows (the scroll range changes), an unfinished scroll
  is tried again.
- The text view starts with a 360-pixel bottom margin, so the last line
  can scroll up to mid-page. When the window is taller, the margin grows
  to half the visible height. It only ever grows, so it can't flicker back
  and forth.

Full screen and leaving:

- F11 or the button: the whole display, not just the app window. Escape
  leaves full screen; otherwise Escape behaves as usual. Leaving the page
  also leaves full screen.
- Other keys: Ctrl+F focus mode, Ctrl+B bold, Ctrl+I italic. The keys
  live on a controller that runs before the text view's own.
- Closing the window while writing still saves the last few words. If
  that fails, the window stays open in a dialog that says where the text
  was rescued to (Keep Open / Close Anyway). The close handler is
  connected while the page is showing and disconnected when it goes.
- Leaving the page saves too. If that fails, a toast that stays until
  dismissed says where the text went.
- `rescue`: when the database won't take the text, keep it anyway: a
  recovery file if possible (`export::save_recovery_copy`), otherwise the
  clipboard. Returns a sentence saying where.

Other helpers:

- `add_shortcut`: adds one key to a shortcut controller. The action
  returns true to stop the key there. Other files use it too.
- `full_text`: the buffer's whole text.

The test:

- `caret_keeps_room_while_typing_and_focus_mode_centres_it` opens the
  real writing page in a real window and checks the caret room while
  typing (slowly and quickly), moving up with the arrow keys, after a
  mouse-style scroll, and in focus mode.
- It needs a display, so it is skipped unless `BOOKSHELF_GTK_TESTS=1` is
  set. CI sets it and runs it under an off-screen X server. See
  `build-and-release.md` for how to run it yourself.
- `lines_clear` measures the room as the widgets are actually drawn, not
  the way `keep_caret_clear` works it out, so it is an honest check.
- `pump` runs only what is ready now (idle callbacks, rarely a new
  frame). That imitates keys pressed close together: a held key, or a fast
  typist on a busy machine.

## bookshelf-app/src/format.rs

The formatting bar above the writing page, and the glue for the list keys.

Every button just edits the Markdown text (`**bold**`, `# Heading`, and so
on). So typing the marks by hand and using the buttons are the same thing.
The edits themselves come from the core (`text::edit` and `text::lists`).

- `bar`: three groups of buttons: text styles (bold, italic, strike,
  code), headings H1 to H3, and blocks (quote, bulleted list, numbered
  list, link). Buttons don't take the focus when clicked, so the selection
  and caret stay where they are.
- `apply`: runs one formatting action as one undo step. Inline actions
  (bold, italic, …) work on the selection, or on the word around the
  caret. Line actions (headings, lists, quotes) work on the selection or
  the caret's line.
- `list_key`: Enter, Tab or Shift+Tab in a list, as one undo step. Returns
  false when the key isn't the list's here, so it does what it always
  does. An empty edit means "this key is the list's, but there is nothing
  to change".

Why the edits are applied in small steps: GTK's undo puts the caret back
step by step. Applying the core's edit as the same small steps the bar
always used keeps Ctrl+Z behaving as before.

- `edit_around`: inline marks and links add text on both sides of the
  selection, or take it away (the end first). The selected text itself is
  never retyped.
- `split_around`: where the selected text sits inside the new text, with
  text on both sides. It prefers the same text on both sides (a pair of
  marks), otherwise the first fit (a link).
- `edit_lines`: line actions retype only the lines that changed, top down.
- `selection_or_word`, `selection_or_caret`: the range an action works on.

## bookshelf-app/src/markdown.rs

Turns Markdown into Pango markup, for the summary preview, the reading
view and the manual. The core parses the Markdown into blocks (shared with
the other apps); this file only turns blocks into markup. Every bit of
text is escaped, so nothing you type can become markup. HTML you type
shows exactly as typed.

- `to_pango`: Markdown text to markup.
- `blocks_to_pango`: the core's blocks to markup. Headings get bigger
  bold text, list items are indented four spaces per level with "•" or a
  number, a loose list item gets a blank line after it, and a whole list
  ends with a blank line.
- `push_runs`: opens and closes style tags only where the styles change.
  So `**a *b* c**` stays one bold span with an italic span inside, as
  written.

Tests:

- `old_to_pango` is the renderer as it was before parsing moved into the
  core, frozen. The new one must match it byte for byte. Don't edit it.
  (This is the only reason `pulldown-cmark` is a dev-dependency.)
- The fixtures cover each Markdown construct, plus mixtures: every pair of
  fixtures run together with different separators, and some triples. That
  shakes out spacing between constructs no single fixture shows.
- The whole manual is compared too, and every fixture must be valid
  markup.

## bookshelf-app/src/reader.rs

A distraction-free view of a summary, for reading it back. In full screen
every bit of chrome disappears.

- `reader_page`: the title, author and the rendered summary in a column as
  wide as the writing page's. The edit button swaps the reader for the
  writer.
- Full screen: F11 or the button. A short hint says "Press Esc to leave
  full screen". Escape leaves it; otherwise Escape behaves as usual.
- The header hides whenever the window is full screen, however it got
  there (the button, F11 or the window manager), and comes back after.
  This watches the window, connected when the page shows and disconnected
  when it goes.
- Leaving the reader leaves full screen too.
- The scroller takes the focus on open, so arrow keys, space and Page
  Up/Down scroll right away.

## bookshelf-app/src/search.rs

The "Add a book" page: search, pick a result, choose a shelf. When
nothing fits, it offers the backup sources, or adding the book by hand.

The sources. The core knows seven sources to search (`Provider::ALL`).
Open Library and Inventaire are "the usual two"; the others are backups:
the Library of Congress, the German and French national libraries,
Crossref and HathiTrust. A profile searches the usual two unless it has
saved other choices (`search_sources` in the core).

- `search_page`: the page for a profile, with that profile's sources
  (`sources_for`, so the email goes to Open Library only).
- `search_page_from`: builds the page for given sources. It returns
  `Built` (the page, the search field and the Advanced toggle) so the
  screenshot tool can drive it.
- `Parts`: the page's widgets and search state, shared as `Ui`
  (`Rc<Parts>`). The page's `hidden` handler holds it; every handler on
  a widget inside holds it weakly (`weakly`), so a closed page is freed.
  Hiding the page also drops any answers still on their way and the
  cached thumbnails.
- `Source`: the two functions the page calls on worker threads: `ask`
  (one source, one query) and `thumbnail` (a result's cover). Normally
  they go to the core's `Sources`; the screenshot tool swaps in made-up
  ones. A cover that can't be had is simply left out: it is decoration.
- The search waits 400 ms after you stop typing. When the field is empty,
  or no source is picked, the page says which sources it will search
  ("Searches Open Library and Inventaire.") or asks you to pick one.
- The spinner in the header turns while a picked book is being saved.
  While searching, each source shows its own progress instead.

Advanced search (`advanced_panel`, `connect_advanced`):

- "Search by": Anything, Title, Author or ISBN, one at a time.
- "Sources": a card per source with a tick box and a short note from the
  core ("US library catalogue · slow, up to 30 s · no covers"). A count
  says how many are picked; "Use the usual two" resets the ticks. While it
  does, `syncing` stops each tick from starting a search of its own.
- "Search these every time": while it is ticked, the picks are saved for
  the profile on every change (`set_search_sources`). Unticking it saves
  the usual two. It starts ticked when the profile's saved sources aren't
  the usual two.
- The Advanced choices apply only while the panel is open. With it
  closed, a search is by "Anything" over the profile's saved sources
  (`chosen`). Opening or closing the panel searches again.

Running a search (`run`, `start`, `redraw`):

- Each source is asked in its own job (`on_thread`). The answers come
  back one at a time and are recorded in the core's `Search`, which
  merges the sources' lists. The page is redrawn after each answer.
- A counter (`generation`) makes sure only the newest search's answers
  count. An older search that finishes late is ignored. Leaving the page
  bumps the counter too.
- `redraw` rebuilds everything from the `Search` each time:
  - a status pill per source (`pills::status_pill`): "Searching…",
    "Found 6", "Nothing found", why it was skipped ("Needs an ISBN"), or
    "Unavailable", with the reason as its tooltip;
  - the results;
  - under them, "Not the one?" with "Search the backups" and "Add the
    book by hand";
  - when nothing was found: "Nothing found in Open Library or
    Inventaire", a "Search all backups" button and one button per backup,
    then "Still nothing? Add the book by hand". If every source failed,
    it says "Couldn't search for books" and why;
  - when some sources failed and others answered, a note: "Inventaire
    didn't answer, so these are from Open Library only.", with "Search
    the backups too" (`didnt_answer`).
- `backups_to_offer`: the backups not asked yet that can take this query.
  HathiTrust only searches by ISBN, and the Library of Congress is left
  out of ISBN searches (`can_try`).
- `search_backups`: asks the backups (all of those on offer, or one) the
  same query. It is a new search, so its answers replace the results
  shown.

Results:

- `result_row`: one result: title (with subtitle), then author, year and
  ISBN, and a small cover. A pill on the right names the source, with its
  marker. Screen readers skip the cover; the row's description says
  "From Open Library".
- `load_thumbnail`, `Thumbnails`: covers are queued and at most three load
  at once (`THUMBNAIL_LOADS`), on worker threads, so the list is never
  held up. Covers for results that are gone by their turn are skipped.
  The list is rebuilt after every answer, so covers already decoded are
  kept until the page goes. The core also limits how many it fetches at
  once and keeps what it fetched for the session.
- `decode_thumbnail`: decodes a cover at twice its on-screen size, for
  high-density displays. The core has already checked that it is an image
  of a sensible size. Inventaire's covers are WebP, which GTK can only
  decode when the gdk-pixbuf WebP loader is installed (see
  `build-and-release.md`). The test `inventaire_covers_decode_from_webp`
  decodes a tiny WebP image; it runs only with `BOOKSHELF_GTK_TESTS=1`.
- `pick`: you picked a result. It is saved on a worker thread with its own
  database connection (`service::save_book_from_search` also fetches the
  description and the cover). Then:
  - If the book is already on your shelf, `ask_open_or_reread` offers to
    open that entry or start a new reading.
  - Otherwise `ask_shelf` asks which shelf: Someday, Reading now (started
    today) or Finished (finished today). Escape adds nothing. Dates can be
    changed afterwards on the book page.
- `add_by_hand`: opens the empty book form (`book_form.rs`). Once the book
  is saved, `ask_shelf` asks which shelf.
- `open_entry`: goes back to the shelves and opens the book page.

## bookshelf-app/src/book_form.rs

A book's details as a form, in a dialog. It has two uses:

- **Edit details…** on the book page: the form is filled in from the
  book.
- **Add the book by hand** on the search page: the form starts empty.
  Only the title is needed.

Pieces:

- `open`: builds and shows the dialog. `editor` is the profile making the
  change; `on_saved` gets the saved book.
  - Fields: title, subtitle, author, publisher, year, pages, ISBN, and
    "About this book" (several lines). A detail that was edited before
    says so in its title ("Publisher · edited").
  - Cover: the current cover, "Choose image…" (JPEG, PNG, GIF or WebP)
    and "No cover". A picked image is previewed first, decoded on a worker
    thread with `load_cover`. One it can't open is refused with a
    sentence.
  - When editing, the line above the form says the change is for
    everyone who uses Bookshelf on this computer: book details are shared
    by every profile. The note below says that saving marks the book
    "Edited by you" and each changed detail "✎ Your edit", and that
    "Update from a source…" never ticks those for you and warns before
    replacing one.
  - Save (Add, for a new book): the only check made here is that pages is
    a whole number (`pages_from`). Everything else is checked by the core.
    Its message shows under the form, and the dialog stays open.
- `save_book`: runs on its own thread (`on_thread`). It reads the picked
  image file (`covers::read_image_file`), opens its own database
  connection, and calls `edits::edit_book` (with the editor) or
  `edits::add_book`. The core works out which details changed and marks
  them. A book added by hand is not marked as edited; its source is
  "Added by hand".
- `Cover`: keep the cover, remove it, or use an image file.

## bookshelf-app/src/update.rs

The "Update details from a source" dialog. It looks the book up in one
source, shows that source's details next to yours, and lets you tick the
ones to take.

- `open`: the dialog for a book. The lookup (`service::find_update`) runs
  on its own thread with its own database connection.
- `open_with`: the same, with any lookup function (`Finder`). The
  screenshot tool passes a made-up one.
- `Parts` (shared as `Ui`): the dialog's widgets, ticks and lookup state.
  The dialog's `closed` handler holds it; the chips, tick boxes and the
  button hold it weakly (`weakly`), so a closed dialog is freed.
- "Compare with": a chip per source. The usual two show; the backups are
  behind "More sources". It starts on the book's own source, or Open
  Library for a book added by hand. Picking a chip looks the book up
  there.
- `look_up`: shows "Looking in Inventaire…" (for the Library of Congress,
  "It can take half a minute." is added). A counter (`generation`) drops
  answers for an earlier chip, or that arrive after the dialog closed.
  The answer is: no match, "Couldn't look it up", "Already up to date"
  (nothing to offer), or the comparison.
- `show_comparison`: a table with the columns Use, Detail, Yours now and
  From <source>. The cover comes first (`table_order`). A row shows when
  the source offers something different, or has the same value as yours
  ("Same", with no tick box). The core (`edits::compare`) decides each
  row: what is offered, what is the same, which of yours were edited, and
  which start ticked. Only details you don't have yet start ticked;
  edited details are never ticked for you.
- `current_cell`: your value, or "Not set". An edited detail carries a
  mark saying whose edit it is: "✎ Your edit", "✎ Sam's edit", or
  "✎ Edited" once that profile is gone (`present::edit_mark`). Who edited
  the book is worked out once, when the dialog opens.
- `incoming_cell`: the source's value. Their cover is fetched on its own
  thread and shown as a thumbnail.
- `refresh_button`: runs on every tick. The button's words come from the
  core (`present::replace_button`): "Use 3 ticked", or, when a ticked
  detail was edited, "Replace my edit and use 3" ("Sam's edit", "the
  edit"). The button then turns the warning colour (`warn-action`)
  instead of the accent, and a warning shows above it
  (`present::replace_warning` and `replace_tail`): "This replaces your
  edit: publisher. What you wrote there will be gone, though you can
  always edit it again."
- `apply`: saves the ticked details on its own thread
  (`service::apply_update`), closes the dialog and hands the saved book
  to the book page. On failure the error shows in the dialog.
- `detail_name`: a detail's name with a capital letter ("Year", "ISBN").

## bookshelf-app/src/history.rs

The "Edit history" dialog: every change to a book's details, newest
first. It opens from the book page's "⋯" menu (Edit history…) and from
the "Multiple editors" pill.

- `open`: reads the book's history from the core
  (`history::book_history`, for the viewing profile, so their own changes
  say "You") and shows the dialog. The read is a small local query, so it
  runs on the UI thread with the main connection, like the rest of the
  book page. A failed read shows a sentence instead of the list.
- `lines`: one line per change, worded by the core: what happened
  (`present::change_line`: "Sam changed author", "You took cover from
  Inventaire", "You added this book by hand") and the day, in the
  profile's date format (`present::change_day`).
- Each change is a row in a list named "Changes, newest first" for
  screen readers. The rows can be reached with Tab and the arrow keys.
  The Close button has the focus when the dialog opens, so Enter or
  Escape closes it.

## bookshelf-app/src/settings.rs

The per-profile settings page. Every control saves and applies at once.

- The option tables (`THEMES`, `WRITING_FONTS`, `DATE_FORMATS`, …) pair
  the value stored in the database with the label people see.
- `change`: changes the settings, saves them and applies the look, in one
  go. A failed save shows a toast.
- `choice`: a drop-down row for one of the option tables.
- `settings_page`: the groups, in order:
  - **Profile**: name and email, each with an apply button. `report`
    marks the row and says what happened.
  - **Appearance**: theme (system, light, dark), accent colour, and the
    font for titles and summaries.
  - **Writing**: font, text size (10 to 28 points), line spacing, page
    width, and "Start in focus mode".
  - **Preview**: a sample sentence in the chosen writing font.
  - **Reading log**: date format, first day of the week, and which shelf
    opens first.
  - **Your data**: export, and the backups row.
  - **Help**: the shortcuts window and the manual.
  - **Delete this profile…**: see below.
- Deleting a profile takes two steps, so a stray click can't delete
  someone's journal. The first dialog offers "Export first…". The second
  (`confirm_delete_by_name`) only enables "Delete Forever" once you type
  the profile's name. The name is re-read first, since it may have been
  changed on this page.
- `export_to_folder`: pick a folder; every summary is written as a
  Markdown file into a "Bookshelf summaries" folder inside it. The toast
  has an Open button.
- `backups_row`: where the daily backups go and when the last was made.
  Buttons: open the folder, choose another folder (a USB drive or synced
  folder survives a failed disk), and go back to the default. If the
  chosen folder is missing (a drive unplugged), it says backups are paused
  until it is back. The open button's tooltip explains how to restore a
  backup by hand.
- `back_up_now`: after the folder changes, makes today's backup there at
  once, on a worker thread.
- `open_folder`: opens a folder in the file manager.
- `accent_row`: the colour swatches and a custom colour button. One
  gotcha: a swatch saves its colour **before** moving the custom button to
  it. Moving the custom button fires its own handler, which must see the
  colour as already chosen and then does nothing.

## bookshelf-app/src/shelf_grid.rs

The custom layout of the book cards on a shelf. GTK's `FlowBox` can't
centre a short last row, hence this layout.

- Three cards to a row when there is room, then two, then one.
- Every card is the same size. All cards are as tall as the tallest, so
  rows line up.
- A row that isn't full sits centred.
- A year heading runs the full width and starts a new row.
- The column count is worked out at layout time from the width. Resizing
  the window only moves the cards; nothing is rebuilt.
- If the cards wouldn't fit (very large text), fewer columns are used.

Pieces:

- `shelf_grid`: a box that uses this layout. Cards are the buttons in it;
  anything else (a year heading) is a full-width line of its own.
- `GAP`, `THREE_COLUMNS`, `TWO_COLUMNS`: 16 px between cards, and the
  narrowest widths (600 and 400 px) for three and two columns.
- `columns_for`: columns for a width.
- `lines`: groups the children into lines. Cards fill rows; a heading ends
  the row before it.
- `row_start`: where a row's first card goes so the row is centred.
- `Plan`: the grid worked out at one width: which children, which lines,
  the card size and the total height.
- `ShelfLayout`: the GTK layout manager. It asks for height-for-width. Its
  narrowest width is the widest single card or heading; its natural width
  allows three columns.
- `FixedLayout` and `fixed_size`: hold a widget at exactly one size. A
  cover picture would otherwise ask for its image's own size, which is
  twice the size on screen (decoded that way to stay sharp). It still
  measures the child before placing it, because GTK expects every child
  to be measured before it is given a size.

## bookshelf-app/src/pills.rs

Small rounded labels for sources and edits, shared by the search page,
the book page, the update dialog and the shelf.

- `marker`: a source's small shape, from the core (`Provider::marker`): a
  dot for Open Library, a square for Inventaire, a ring for the backups,
  and none for a book added by hand. Screen readers skip it.
- `source_pill`: a marker and some words ("From Open Library").
- `edited_pill`: a filled pill with a pencil ("Edited by you").
- `edited_pill_button`: the same pill as a flat button, for "Multiple
  editors". Its tooltip and its name for screen readers say what it does:
  "Multiple editors. Show the edit history". Hover, keyboard focus and
  press darken the pill a little (`pill-button` in `style.css`).
- `edited_badge`: the round pencil badge on a shelf card's cover. The
  editor's words are its tooltip and its name for screen readers.
- `status_pill`, `state_words`: one source's progress on the search page:
  a spinner while searching, then "Found 6", "Nothing found", "Needs an
  ISBN" or "Unavailable". An unavailable source's reason is the tooltip
  and the description for screen readers.

## bookshelf-app/src/wrap.rs

A box whose children run left to right and wrap onto a new line when the
next one would not fit, like words in a paragraph. The search page uses it
for the source status pills and the backup buttons; the update dialog for
the backup chips.

- `wrap_box`: a box with this layout. `clear` empties it.
- `GAP`: 8 px between children, across and down.
- `lines`: which children go on which line. A child wider than the box
  gets a line of its own.
- `WrapLayout`: the GTK layout manager. It asks for height-for-width. Its
  narrowest width is its widest child. Each child keeps its natural
  width, cut down to the box's width if needed.

## bookshelf-app/src/date_picker.rs

A date row with a calendar popover, used for the started and finished
dates.

- `DatePicker::new`: the row, a "Today" button and a calendar button.
  - "Today" is one tap. If today isn't allowed, the calendar opens
    instead, to show why (today is greyed out).
  - The calendar opens on the selected date's month (or this month).
  - « ‹ › » move by a year or a month.
  - "Clear date" unsets it.
  - Days that would make the dates contradict each other are greyed out,
    using the `allowed` callback the book page passes in.
  - The week starts on Sunday or Monday, from the settings.
- `Inner`: state shared by the picker's handlers. It refers to its widgets
  weakly. The widgets own the handlers and the handlers own this, so
  nothing keeps the page alive after it is gone.
- `render`: redraws the month grid. The selected day is highlighted and
  today has a ring.
- `days_in_month`, `first_of_month`, `shift_month`: date arithmetic.

## bookshelf-app/src/theme.rs

The look, applied live from a profile's settings: light or dark, the
accent colour and the fonts. Fixed shapes and type live in `style.css` and
the palette files; this file layers the user's choices on top.

- `install`: call once at startup. It loads `style.css`, the swatch
  colours, the palette, and empty slots for the accent and fonts. The
  accent and fonts sit one priority level above the defaults. When light
  and dark flip (a system change or the Theme setting), the palette and
  accent are reloaded.
- `apply`: applies a profile's look. It is cheap and safe to call often.
  Reloading style sheets restyles every widget, so it does nothing when
  the look hasn't changed.
- `render_palette`: loads `palette-light.css` or `palette-dark.css`.
- `render_accent`, `accent_css`: the accent as libadwaita's three accent
  colours. The shades come from the core's rule (`theme::accent_colors`),
  shared with the other apps.
- `render_fonts`: the title font (serif, or the system sans) and the
  writing font (iA Writer Duo by default, Source Serif, system sans or
  system monospace) and size (clamped to 10–28 pt). Each font has
  fallbacks. Note: the list of title selectors here repeats the
  typography list at the top of `style.css`; keep the two in step.
- `ACCENTS`: the accent choices, from the core.
- The test compares the accent CSS with a frozen copy of how it was built
  before the colour rule moved to the core. Don't edit the frozen copy.

## bookshelf-app/src/help.rs

Help: the user manual and the keyboard shortcuts window.

- `MANUAL`: `MANUAL.md` from the top of the repo, built into the app. It
  is the same file GitHub shows, so the two never drift apart.
- `open_manual`: opens the manual, unless it is already showing.
- `manual_page`: the manual, split by the core into an intro and
  sections, for Linux. Each section is its own label, so the Contents can
  scroll to it. The Contents list is on the page, and the top-level
  entries are also in a "Contents" menu in the header, so there's no
  scrolling back up. The scroller takes the focus on open, so arrow keys
  work and no text starts out selected.
- `show_shortcuts`, `shortcuts_ui`: the standard GNOME "Keyboard
  Shortcuts" window, built as GtkBuilder XML from the core's Linux
  shortcut table.
- `xml_escape`: escapes text inside an XML element.

Tests: the manual and each section must be valid markup (a mistake would
blank the whole page); every accelerator must name a real key (otherwise
GTK shows a blank key); and the shortcuts window must match, exactly, the
hand-written XML it replaced (frozen; don't edit it). That every Contents
entry finds its section is tested in the core, next to the parser.

## bookshelf-app/src/shots.rs

Debug builds only. Takes screenshots of the app on a made-up journal, for
the README and the website (`site/screenshots/`). It is not compiled into
release builds. How to run it is in `build-and-release.md`.

- `run`: does nothing unless `BOOKSHELF_SCREENSHOTS` is set. It refuses to
  run without `BOOKSHELF_DIR`, or on a journal that already has profiles,
  so it never touches a real journal. It turns animations off (no pages
  caught mid-slide) and sets the text DPI to GTK's normal 96. (The
  Broadway display reports none, which shrinks libadwaita's clamps to
  nothing.)
- `STEPS`: the pages shown, in order: profiles, shelf, tabs, search,
  book, settings, dialog, add, results, writer, reader, advanced,
  backups, edited, badge, edit, update, editors, history. Each is taken
  in light and then dark, as `linux-<step>-<theme>.png`. Long pages get
  several shots (`-1`, `-2`, …):
  - **settings**: a screenful at a time, up to six.
  - **add**: empty, then with stand-in result rows.
  - **tabs**: the keyboard focus on the shelf tabs, first as pills, then
    in an alternative "joined" look (one group, only the outer corners
    rounded) for comparison. The joined look is not in the app. GTK hides
    the focus ring again after a while, so it is turned back on before
    each shot.
  - **search**: the shelf's own search, which needs no network.
  - **dialog**: the "Delete this profile" dialog, to show a dialog's
    buttons.
  - **results**: the Add a book page with made-up results and covers,
    from Open Library and Inventaire.
  - **advanced**: Advanced search open, with three backups ticked too,
    searching "piranesi".
  - **backups**: a search the usual two can't help with (Inventaire
    "fails"), so the backups are offered.
  - **edited**: the book page after the demo book (Piranesi) has been
    edited by Avery (`edit_piranesi`, a real edit on the demo journal),
    so it says "Edited by you" and what changed.
  - **badge**: the shelf again, now with the pencil badge on that book.
  - **edit** and **update**: the Edit details form, and the Update from a
    source dialog with every box ticked, so the warning about replacing
    an edit shows. The update uses a made-up lookup (`demo_finder`).
  - **editors**: the book page for Dune after two profiles changed it
    (`share_dune`): Sam takes its ISBN from Inventaire and changes the
    publisher, then Avery changes the page count. The pill says
    "Multiple editors", and the line "You and Sam changed: …".
  - **history**: the same page with the Edit history dialog open, opened
    by clicking that pill.
- `seed`: the demo journal. Profiles "Avery" and "Sam", and Avery's nine
  books from the Mac app's demo journal
  (`apple/BookshelfKit/Sources/BookshelfKit/DemoJournal.swift`), each with
  a plain-coloured cover, as a download would leave it.
- `edit_of`: a book's current details as an edit, to change one or two.
- `demo_search`, `demo_answer`: made-up answers per source, with
  plain-coloured covers (a few results have none, to show the empty cover
  box). HathiTrust always says it needs an ISBN.
- `demo_page`: the Add a book page on those made-up answers.
- `stand_in_results`: rows that stand in for real results on the "add"
  shot.
- `snap`: the window as a PNG, cropped to its content (no shadow).
- `joined_tabs`: switches the alternative tab look on and off.

## bookshelf-app/src/style.css

The app's fixed structure, type and shape. Colours come from the palette
files. The few colours defined here are only mixes of palette colours:

- `journal_edge`: light ink, for button edges.
- `journal_field`: medium ink, for fields and switches.
- `journal_link` and its hover: the accent a shade darker, for filled
  buttons. That keeps their text at a contrast of 4.5:1 or more with every
  accent.

Sections, top to bottom:

- **Typography**: titles, excerpts and summaries in a serif (Source Serif
  4, then fallbacks). `theme.rs` overrides this list at runtime from the
  heading font setting.
- **The shelf**: the book cards, with their own hover and pressed shades.
- **Covers**: slightly rounder on the right, "a hint of spine", with a
  soft shadow and an inner highlight on the left edge.
- **Book page**: title, subtitle, author, meta line, and the summary card.
- **Buttons**: calm pill shapes, led by their words. Flat text buttons in
  popovers and rows ("Today", "Clear date", menu items) keep the pill
  shape. A dialog's own buttons are left as libadwaita draws them. The main
  action uses the darker accent; destructive actions a darker red;
  switched-on toggle buttons (search, Focus) are ink-coloured.
- **Focus ring**: one ring for everything you can tab to: the accent, two
  pixels out.
- **Header**: round icon buttons, and the pill shelf tabs.
- **Panels**: settings lists and search results as rounded cards. Group
  headings are set like the app's other headings.
- **Text fields**: a plain bordered field. The shelf search sits on the
  page, not in a bar of its own. Name and email rows are drawn as a field
  with the title inside the border; the focus ring is on the field.
- **Choices**: a drop-down's value shown as a pill with a small chevron.
- **Switches**, the **writing page** (iA Writer fonts, accent caret, soft
  selection), the **settings** swatches, the **calendar** popover and the
  **reading view**.
- **Sources and edits**: the source pills and their markers, the
  clickable "Multiple editors" pill (`pill-button`), the shelf's edited
  badge, the "edited" and Wikipedia lines on the book page, the
  search page's panels, chips and source cards, link-style buttons
  (`text-link`), the book form, and the update dialog's table and
  warning. `warn-action` is the warning-coloured button the update dialog
  uses when it would replace an edit. Note that `.panel-heading` ("Nothing
  found in …") names the serif itself, so it does not follow the heading
  font setting.

## bookshelf-app/src/palette-light.css and palette-dark.css

The app's colours, converted from the shared web stylesheet (from OKLCH
to sRGB). Edit these few colours to re-tint the whole app.

- Five journal colours: `journal_paper` (the window, "the desk"),
  `journal_card` (pages and cards, "the page"), `journal_ink` (text),
  `journal_muted` (secondary text) and `journal_rule` (lines).
- These are mapped onto libadwaita's named colours (window, view, header
  bar, card, popover, dialog).
- The default accent is blue, and there are success, warning, error and
  destructive colours.
- In the dark palette the accent text colour is lighter, to stay
  readable.

`theme.rs` loads one or the other, and reloads when light and dark flip.

---

## bookshelf-cli/src/main.rs

A throwaway terminal front end for trying out the core without a window.
It is not part of the app people install.

- It uses the same data folder as the Linux app,
  `~/.local/share/bookshelf`, unless `BOOKSHELF_DIR` points elsewhere. Set
  `BOOKSHELF_DIR` to a scratch folder to experiment safely.
- Commands (run it with no arguments to see the list):
  - `user add <name> [email]`, `user list`;
  - `search <query>`;
  - `add <user> <n> <query>`: saves the n-th search result for a user;
  - `list <user> [finished|reading|eventually]`;
  - `update <summary-id>` with `--started`, `--finished` or `--body`;
  - `delete <summary-id>`, `refresh <book-id>`;
  - `fetch-covers`: downloads any missing covers;
  - `import <dir>`: imports the old Rails app's CSV export. Only in a
    build with `--features rails-import`; meant for an empty data folder.
- `search`: asks the usual two sources (`Provider::usual`), by
  "Anything", and waits for both (`Sources::search`). Unlike the Linux
  app, it ignores a profile's saved sources and never asks the backups.
  A source that fails is named on stderr; the others' results still
  print. If every source fails, the command fails.
- When adding a book, the user's email (if any) is sent to Open Library
  only, as contact information.
- `find_user`: users are found by name, ignoring case.
