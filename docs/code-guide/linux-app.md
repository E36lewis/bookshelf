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

### Shared state

`Ctx` in `main.rs` is the state every page shares. It holds the database
connection, the data folder paths, the navigation stack, the book sources,
the app-wide toast overlay, a cache of decoded covers, and a hook to reload
the home page. Pages get an `Rc<Ctx>`.

### Data flow

- Pages read straight from the database with the functions in
  `bookshelf_core::models` (for example `get_summary`, `list_summaries`).
- Changes are written straight back the same way. There is no separate
  "save" step, except for the writing page, which autosaves.
- The home page asks the core (`present::shelf_view`) how to lay out each
  shelf: the cards, the year headings, the dated lines and the counts. The
  app only turns that into widgets.
- Shared behaviour lives in the core, so all three apps match: the
  keyboard shortcut table, Markdown parsing, list keys, highlighting,
  accent shades and the writing page's layout. The GTK code is glue.

### Threads

The UI thread owns the one main database connection. Slow work never runs
on it:

- Network work (searching, downloading covers, saving a picked book) and
  image decoding run on worker threads.
- The usual pattern is `glib::spawn_future_local` with
  `gio::spawn_blocking` inside it. The blocking part runs on a worker
  thread; the result comes back to the UI thread.
- A worker that needs the database opens **its own** connection. SQLite
  connections are not shared across threads.
- Daily backups run on a plain `std::thread`.

### Weak references

You will see `downgrade()` and `upgrade()` everywhere. GTK widgets own
their signal handlers. If a handler held a strong reference back to its
own widget (or to the page), neither would ever be freed. So handlers hold
weak references and check that the widget still exists.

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
- `display_path`: a path with the home folder shown as `~`.
- `PageKeys`: keyboard shortcuts that belong to one page. They act only
  while that page is the one showing. They are handled before anything
  else on the page, so pressing "1" switches shelves instead of starting a
  type-to-search. An action returns false to let the key through.
- `email_row`: the optional email field, used when creating and editing a
  profile. A visible information icon and tooltip explain that the email
  goes only to Open Library, with searches and cover downloads, so they
  can get in touch if there is a problem.
- `cover_picture`: a book's cover, or an empty tinted box when there is
  none. The image is decoded on a worker thread and fills in when ready.
  It is decoded at twice the size on screen, so it stays sharp on
  high-density displays. Covers at the shelf size (`LIST_COVER`, 104×156)
  are kept decoded in memory; covers never change once saved.
- `load_cover`: decodes a cover file, scaled. It refuses images over 40
  million pixels: a small file can still decode to gigabytes.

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
  books are grouped under year headings. If the shelf can't be read, the
  cards already showing are kept (an empty shelf would look like lost
  books) and a toast explains.
- `year_heading`: "2026 · 12 books" above that year's finished books.
- `book_card`: one entry as a card: cover, title, author, a dated line and
  a taste of what you wrote. To screen readers it is a single button named
  by all of that in one sentence; the parts inside are hidden (the cover
  is decoration).
- `card_label`: a centred card line, cut short after a number of lines.

## bookshelf-app/src/editor.rs

The book page: what the book is, when you read it, and your summary shown
as a finished page. Writing itself happens on the writing page.

- `summary_page`: builds the page.
  - At the top: the cover, then title, subtitle, author and a line with
    publisher, date and page count. The text is selectable.
  - "About this book": the description, in an expander, when there is
    one.
  - "Reading dates": two date pickers. A date is saved the moment you pick
    it. You can't start after you finished, or finish before you started:
    those days are greyed out. The group's description says how many days
    the book took.
  - "My summary": the summary rendered from Markdown on a card. Clicking
    the card opens the writer. The Read button only shows when there is
    something to read. The Write button says "Edit" once there is text.
  - The "⋯" menu has **Read it again** (a new entry for the same book,
    started today) and **Remove from my shelf**.
  - Remove happens at once, with a way back. The whole entry is kept in
    memory first, so the Undo button on the toast (10 seconds) can put it
    back exactly as it was.
  - Keys: E to write, R to read (only when there is something to read).
  - Coming back from the writer or the reader, the preview is redrawn with
    the latest text.
  - When the page opens, the focus goes to the page itself, not the
    selectable title (which would show a text cursor). Arrow keys then
    scroll right away.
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

The "Add a book" page: search, pick a result, choose a shelf.

In the Linux app the search goes to Open Library only. (The core can ask
other sources too; the command-line tool does.)

- `Source`: where results and their covers come from. Normally Open
  Library; the screenshot tool swaps in made-up results. Both functions
  run on worker threads. A cover that can't be had is simply left out:
  it is decoration.
- `search_page`: the page. It reads the profile's email fresh, because it
  may have changed in Settings since the profile was loaded. The email is
  sent only to Open Library, as contact information.
- `search_page_from`: builds the page for a given source. Details:
  - The search waits 400 ms after you stop typing.
  - The network work runs on a worker thread.
  - A counter (`generation`) makes sure only the newest search's results
    are shown. An older search that finishes late is ignored.
  - When the page goes, the result list is cleared. The rows' handlers
    hold on to the list, so clearing lets everything be freed.
- `result_row`: one result: title (with subtitle), author and year, and a
  small cover. Screen readers skip the cover; the row says which book it
  is.
- `load_thumbnail`, `Thumbnails`: covers are queued and at most three load
  at once (`THUMBNAIL_LOADS`), on worker threads, so the list is never
  held up. Covers for results that are gone by their turn are skipped.
  The core also limits how many it fetches at once and keeps what it
  fetched for the session.
- `decode_thumbnail`: decodes a cover at twice its on-screen size, for
  high-density displays. The core has already checked that it is an image
  of a sensible size.
- `pick`: you picked a result. It is saved on a worker thread with its own
  database connection (`service::save_book_from_search` also fetches the
  description and the cover). Then:
  - If the book is already on your shelf, `ask_open_or_reread` offers to
    open that entry or start a new reading.
  - Otherwise `ask_shelf` asks which shelf: Someday, Reading now (started
    today) or Finished (finished today). Escape adds nothing. Dates can be
    changed afterwards on the book page.
- `open_entry`: goes back to the shelves and opens the book page.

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
  book, settings, dialog, add, results, writer, reader. Each is taken in
  light and then dark, as `linux-<step>-<theme>.png`. Long pages get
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
  - **results**: the Add a book page with made-up results and covers.
- `seed`: the demo journal. Profiles "Avery" and "Sam", and Avery's nine
  books from the Mac app's demo journal
  (`apple/BookshelfKit/Sources/BookshelfKit/DemoJournal.swift`), each with
  a plain-coloured cover, as a download would leave it.
- `demo_search`: made-up search results with plain-coloured covers,
  except the last, which shows the empty cover box.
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
- `search`: unlike the Linux app, this asks all the "usual" sources
  together (`Provider::usual`). A source that fails is named on stderr;
  the others' results still print.
- When adding a book, the user's email (if any) is sent to Open Library
  only, as contact information.
- `find_user`: users are found by name, ignoring case.
