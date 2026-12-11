# The Mac app: a guide to the code

This guide is for people who are new to the Mac app's code. It explains
what each file is for, how the parts fit together, and why some of the
code looks the way it does. The code itself has no explanatory comments;
this guide holds that knowledge instead.

Everything described here lives under `apple/`. The Rust core, which does
the real work, lives in `bookshelf-core/` and `bookshelf-ffi/`.

## How it fits together

### The short version

Bookshelf for the Mac is a SwiftUI app with a single main window. The
window shows one page at a time, just like the Linux app: the profiles,
then a profile's shelves, then a book's page, then that book's reading or
writing page. There is also a Settings window and a Help window with the
user manual.

The app holds very little logic of its own. Everything shared with the
Linux and Windows apps lives in the Rust core: the database, book search
across several sources, covers, Markdown, the wording of shelf lines and
of edits, keyboard shortcuts, accent colours and the writing page's text
rules. The Mac app calls the core, shows what comes back, and handles the
Mac-only parts: menus, windows, the sandbox, the text view and VoiceOver.

### The layers

From the bottom up:

1. **The Rust core** (`bookshelf-ffi`, built on `bookshelf-core`). It is
   compiled into a static library and wrapped in an xcframework by
   `apple/scripts/build-xcframework.sh`.
2. **The generated bindings** (`BookshelfKit/Sources/BookshelfFFI` and
   `BookshelfKit/Headers`). UniFFI writes these from the Rust code with
   `scripts/gen-bindings.sh`. Never edit them by hand. They give Swift a
   `Journal` object and plain Swift types such as `Profile`, `ShelfView`
   and `EntryDetail`.
3. **BookshelfKit** (`BookshelfKit/Sources/BookshelfKit`). The Swift code
   that isn't views: `JournalWorker` (the only way the app talks to the
   journal), the words and groupings the app shows, the demo journal,
   and the writing page's text engine. It is a Swift package, so all of it
   can be tested with `swift test`, without the app.
4. **The app** (`apple/Bookshelf`). SwiftUI views, the menus, the
   `AppModel` that holds what the windows show, and the AppKit pieces
   (the writing page's text view, alerts, the full-screen toolbar).

### How a click becomes a core call, and back

Take clicking a book's card on a shelf:

1. `EntryCard` (in `Views/ShelfPage.swift`) calls `model.openBook(id)`.
2. `AppModel` (on the main actor) sets `page = .book` at once, so the book
   page appears, and starts a task that awaits `worker.entry(id)`.
3. `JournalWorker` is an actor. It runs the call off the main thread and
   calls the core's synchronous `journal.entry(...)`.
4. The result comes back to `AppModel`, which also asks the worker to lay
   out the summary's Markdown as blocks. It checks the user hasn't moved
   on to another book meanwhile, then stores `entry` and `summaryBlocks`.
5. `AppModel` is `@Observable`, so `BookPageView` redraws with the data.

Every feature follows this shape: a view calls a method on `AppModel`;
the model awaits `JournalWorker`; the worker calls the core; the model
keeps the result; SwiftUI redraws.

### Where to start reading

- `Bookshelf/BookshelfApp.swift`: the app's windows.
- `Bookshelf/Views/RootView.swift`: how the main window picks a page.
- `Bookshelf/App/AppModel.swift`: nearly everything the app does.
- `BookshelfKit/Sources/BookshelfKit/JournalWorker.swift`: how the core
  is called.
- For the writing page: `Bookshelf/Writer/WriterView.swift`, then
  `WritingEditor.swift`, `WritingTextView.swift`, and
  `BookshelfKit/Sources/BookshelfKit/Writing/WritingSession.swift`.

### The threading model

The core's calls are synchronous: they block until they finish. If the
app called them on the main thread, the window would freeze while the
database or the network worked. So:

- **`AppModel` lives on the main actor.** It owns all the state the
  windows show, and only ever changes it on the main thread.
- **`JournalWorker` is an actor.** Every call into the journal goes through
  it and runs off the main thread. Calls that are actor-isolated run one
  at a time, so the journal's queue keeps autosaves and other writes in
  order.
- **Slow calls run beside that queue.** Starting a book search, fetching
  search covers, saving a search result, finding and applying an update
  from a source, backups and export are marked `nonisolated`. They run on
  a plain background thread (a GCD global queue, via `inBackground`).
  Waiting for a search's next answer (`nextUpdate`) is static and also
  waits on a GCD thread. This matters: a slow book source or an
  unplugged USB stick must never hold up an autosave. The core has its own
  lock that keeps their database steps safe, and the core never holds that
  lock while it waits on the network or a slow drive.
- **Why not Swift's cooperative thread pool for those?** It has only a few
  threads and must never be kept waiting. Blocking calls go to GCD
  instead.
- **Quick, pure helpers are static.** `JournalWorker+Text.swift` has
  static functions for Markdown, the manual, colours, shortcuts and the
  shelf search. They need no journal (the manual can open even if the
  journal can't), so they run on the shared pool, not the journal queue.
  This way the app makes no core call on the main actor at all.
- **Writes that must land in order** (settings changes, reading dates)
  also go through `SerialTasks` in `AppModel`, which chains each write
  after the one before.
- **Quitting can't wait.** `JournalWorker.closeNow()` is `nonisolated`, so
  `applicationWillTerminate` can checkpoint the journal at once, without
  queueing. A call still queued behind it is safe: the journal stays
  usable after a close.

### Saving and rescue on the writing page

The writing page must never lose what someone typed. `WritingSession`
(in BookshelfKit) looks after this:

- **Autosave.** Each change calls `update(_:)`. That marks the text
  unsaved and restarts a short timer. When typing pauses for the core's
  autosave delay (700 ms), the session saves.
- **Save now.** File › Save (⌘S) saves at once and announces "Saved" to
  VoiceOver. The app also saves when it stops being the active app.
- **Leaving.** Going back, switching profile, opening the reader or
  quitting all call `finish()`, which makes one last save.
- **When the save fails.** The status line turns red ("Not saved: …") and
  VoiceOver announces it once. The word count still follows the text, so
  it doesn't stick at the last saved number.
- **Rescue.** If the last save on leaving fails, the text is written to
  the core's recovery folder instead. If even that fails, the text is put
  on the clipboard. Only then does `RescueAlert` ask what to do: **Keep
  Open** (the default) stays on the page; **Close Anyway** (or **Quit
  Anyway** when quitting) leaves, since the text is now safe elsewhere.
  The alert has a **Show in Finder** button for the recovery copy. It
  names the file but not the full path, because the recovery folder is
  deep inside the app's sandbox container.
- **Quitting.** `AppDelegate` answers "terminate later" while the writing
  page is open, runs the last save, and only then lets the app quit. If
  the person picks Keep Open, the quit is cancelled and the window comes
  back.
- **Guarding against doubles.** `AppModel` has `leavingWriter` and
  `openingWriter` flags so a second click on Back (or a quit during a
  leave) doesn't start a second save-and-ask.

### TextKit 1, caret room and typewriter scrolling

The writing page's text view is built by hand with **TextKit 1**: an
`NSTextStorage`, an `NSLayoutManager` and an `NSTextContainer`. TextKit 1
is predictable, and the live highlighter, focus mode and typewriter
scrolling are all written against it. Don't let it switch to TextKit 2.

- **Live highlighting.** `LiveHighlighter` is the text storage's delegate.
  Before the storage finishes processing an edit, it asks
  `MarkdownStyler` to restyle just the lines that edit touched, using the
  core's Markdown spans. So each line is laid out once, already styled.
- **Focus mode** dims everything except the sentence being written. It
  uses the layout manager's temporary attributes, which change only how
  text is drawn. The text itself, its undo history and what VoiceOver
  reads are untouched.
- **Typewriter scrolling.** In focus mode, the line being written is kept
  in the middle of the page. After each edit or caret move, the text view
  waits until AppKit has finished its own scrolling and layout, then
  scrolls (animated, or instantly when Reduce Motion is on).
- **Caret room.** Outside focus mode, after typing or a caret move from
  the keyboard, the page scrolls so three lines stay clear above and
  below the caret. Writing never happens at the very edge of the page.
  Clicks, drags and scrolling are left alone, so the page stays where the
  mouse put it. If the window is too short for the room, the caret just
  stays in view.
- **Room below the last line.** The page leaves half a window of space
  (at least 120 pt) below the last line, so you can write mid-page rather
  than at the bottom edge.

### Book sources, and details every profile shares

A book's details (title, author, cover and so on) come from one of
several **sources**. The core knows them all and names them; the Mac app
gets the names, pills and markers once at launch (`BookWords`, kept in
`AppModel.words`). Open Library and Inventaire are "the usual two", and
the rest are backups: slower, mostly without covers, but they know books
the usual two don't. A book can also be **added by hand**.

- **Searching.** Add a Book asks the profile's chosen sources at once.
  `startSearch` returns a handle; the app then waits for update after
  update (`nextUpdate`), each a whole `BookSearch`: the results so far
  and where each source has got to. The last one is marked finished.
  Cancelling the Swift task cancels the core's search too, so a newer
  query stops the older one.
- **Which sources.** Each profile keeps its own list in the core
  (`searchSources`, `setSearchSources`; at least one). The usual two
  until someone ticks "Search these every time". Searching the backups
  from the "nothing found" panel is a one-off and isn't kept.
- **Details are shared.** There is one record per book, used by every
  profile on the Mac. Editing a book's details changes them for everyone
  (the form says so). `editBook(_:_:for:)` passes the open profile, so
  the core remembers which details were edited, when, and by whom.
- **Saying who edited.** The core writes the words, for the profile
  that's looking: "Edited by you", "Edited by Sam", or just "Edited" once
  that profile is deleted. When the book's current edits come from more
  than one profile (`book.editors`, latest first), the pill says
  "Multiple editors" and the line names them all ("Sam and you changed:
  title, publisher · Dec 10, 2026"). The shelf card's badge uses the
  row's `editedWords`, already worked out by the core. The book page asks
  `JournalWorker.editedWords` for its pill and its line and keeps them in
  `AppModel.edited`.
- **The edit history.** The core keeps one line per change, newest
  first: "Sam changed author", "You took cover from Inventaire", "You
  added this book by hand", each with its day in the profile's date
  format. The Edit History sheet shows them. It opens from the ⋯ menu on
  any book with a history (edited, updated from a source or added by
  hand), and from the "Multiple editors" pill.
- **Updating from a source.** The core finds the book in one source and
  compares it, detail by detail, with what's saved (`findSourceMatch`).
  Only details the book doesn't have yet start ticked; edited ones are
  never ticked for you. Ticking an edited one turns the button red (and
  Return no longer presses it) and shows a warning. Each edited detail
  names its own editor (`FieldComparison.editor`), so the mark (✎ Your
  edit, ✎ Sam's edit) is per row. The warning, button title and
  follow-up line come from the core for the editors of the ticked edits
  ("This replaces 2 edits by Ann and Sam: Title, Author.", "Replace 2
  edits and use 3"). `UpdateTicks` gathers them.
  `applySourceMatch` saves the ticked details.
- **A book added by hand.** Every detail filled in counts as edited when
  compared with a source. `addBook(_:for:)` records the profile that
  added it, so those details are that profile's edits.
- **The Wikipedia credit.** A description from Inventaire comes from
  Wikipedia, so the book page shows the core's credit line
  (`book.descriptionCredit`). It goes once someone edits the description.

### Build channels: Stable and Preview

Every build is one of two channels:

- **Stable** is the release. It is called "Bookshelf", has the real bundle
  ID (`io.github.e36lewis.Bookshelf`) and opens the real journal.
- **Preview** is every other build: development builds, CI builds, test
  builds. It is called "Bookshelf Preview" and has its own bundle ID
  (`…Bookshelf.Preview`). Because the sandbox gives each bundle ID its own
  container, a preview has its own journal and never touches real books.

How it's wired: `project.yml` sets the build setting `BOOKSHELF_CHANNEL`
to `Preview`. `apple/scripts/build-dmg.sh Stable` overrides it to
`Stable`. The setting picks the bundle ID and is written into Info.plist
as `BookshelfChannel`. At run time, `BuildChannel.current` reads that
value. Anything other than exactly "Stable" (missing, empty, misspelled,
lower case) counts as a preview, so a mistake can never open the real
journal by accident.

The release workflow builds the Stable channel by calling the macOS
workflow with `channel: Stable`.

### UI tests and screenshots in CI, without a Mac

The owner has no Mac, so the Mac app is tested and reviewed entirely in
GitHub Actions (`.github/workflows/apple.yml`, on a `macos-15` runner):

1. Build the Rust core into the xcframework.
2. Run the BookshelfKit unit tests (`swift test`).
3. Generate the Xcode project with XcodeGen.
4. Run the XCUITests (`xcodebuild test`), saving a result bundle.
5. Export the screenshots attached by the tests, rename them after their
   attachment names (such as `06-book-page-dark.png`) and upload them as
   the `mac-screenshots` artifact. Download that to review the UI.
6. Build the Release disk image with `build-dmg.sh`, which also checks the
   app.
7. Install the app from the disk image into /Applications, open it, and
   check it runs sandboxed with its journal in its own container.

How the UI tests stay repeatable and safe:

- They launch the app with `-BookshelfFreshJournal` (an empty journal) or
  `-BookshelfDemoJournal` (a made-up one). Either way the journal is a new
  temporary folder inside the app's sandbox, never anyone's real journal.
- They also pass `-BookshelfAppearance light|dark` and
  `-BookshelfWindowSize WxH`, so screenshots look the same every run.
- The demo journal never goes online. Its books are saved from search
  results that already have a description and no cover URL. Add a Book
  shows made-up results and plain coloured covers, filtered by the
  sources picked. Update from a Source compares with made-up details
  instead of asking a source.
- Debug builds understand three test switches: `-BookshelfFailSaves` and
  `-BookshelfFailRescue` force the rescue path, and
  `-BookshelfStyleProbe` adds invisible elements that report what the
  styler set and how much room is around the caret. UI tests can't read a
  text view's attributes, so these probes are how they check them.
- Every screenshot is kept as an attachment with `lifetime =
  .keepAlways`. A screenshot is also taken right after launch and kept
  only if the test fails, to show what was on screen.

There is also a manual testing checklist for people with a Mac:
`docs/testing-mac.md`.

### Gotchas and odd-looking code

- **macOS 15 and the main window.** A SwiftUI app with an app delegate can
  finish launching without opening its window, especially when launched
  from the command line as UI tests do. `AppDelegate` checks half a
  second after launch and, if no window is showing, opens it through the
  Window menu.
- **macOS 15 and full screen.** The system's View › Enter Full Screen now
  answers only to fn-F. Bookshelf watches for ⌃⌘F itself (the key the
  core's shortcut table and the manual give) in any of its windows.
- **The full-screen toolbar.** On macOS 15 SwiftUI can hide the toolbar
  in full screen. On macOS 14 the app sets the system's presentation
  options instead, because SwiftUI owns the window's delegate where this
  would normally go. Auto-hiding the toolbar is only allowed together
  with full screen and an auto-hiding menu bar.
- **⌘⌫ means two things.** It removes a book, but in a text field it also
  deletes to the start of the line. If someone is typing, the menu item
  does the text edit instead.
- **⌘F means two things.** On the shelves, book page and reader it opens
  the shelf search. On the writing page it opens the text view's find
  bar instead, because there is nothing to search there.
- **Two undo histories.** The writing page's text view has its own
  `UndoManager`, so undoing typing never mixes with undoing a book's
  removal. Removals are registered with the window's undo manager, so
  Edit › Undo names them ("Undo Remove “Dune”").
- **Undo then Redo.** To make Redo work for removals, `undo` registers
  the redo action while the undo is running; AppKit puts it on the redo
  stack.
- **Styling never enters the undo history.** Attributes set straight on
  the text storage aren't undoable, unlike edits that go through the text
  view. An undo brings back the old text with its old attributes, and the
  highlighter restyles it like any edit.
- **Input methods.** While text is being composed (for example Japanese
  input), the highlighter and the list keys leave it alone until it is
  committed.
- **Smart quotes, smart dashes and text replacement start off.** They
  quietly turn Markdown's `"`, `--` and `(c)` into other characters.
  People can turn them on in Edit › Substitutions; the choice is
  remembered.
- **Offsets are UTF-16.** The core counts text in UTF-16 code units, like
  `NSString` and `NSTextView`. Emoji take two units. Keep it that way when
  passing ranges to the core.
- **The sandbox and the home folder.** In the sandbox,
  `NSHomeDirectory()` is the app's container. To show paths with `~`, the
  app reads the real home folder from the user database (`HomeFolder`).
- **The sandbox and the backup folder.** A folder someone picks is only
  reachable until the app quits. A security-scoped bookmark, kept in user
  defaults, is what lets Bookshelf back up there tomorrow
  (`BackupFolderAccess`). If the bookmark can't be made, the app switches
  backups back to the default folder rather than failing silently later.
- **Points versus pixels.** The core measures the writing page in pixels
  at 96 per inch; the Mac uses points at 72 per inch. The app multiplies
  by 0.75. The column then holds the same number of characters on every
  platform, because the font scales by the same factor.
- **Colours that follow light and dark.** Many colours are made with
  `NSColor(name:dynamicProvider:)`, so they are worked out at draw time for
  the window's current look. Switching appearance recolours everything
  without restyling.
- **Accessible greys.** The system's secondary label grey falls just short
  of 4.5:1 contrast on the writing page, so the app uses its own
  `quietText` grey and `errorText` red, both 4.5:1 or better in light and
  dark.
- **Toolbar buttons need their own items and names.** Buttons that shared
  one toolbar item all took the first one's accessibility name, so each
  header button is its own item with an explicit label.
- **A page count that isn't a number becomes 0.** `BookForm` turns
  "lots" into 0 rather than dropping it, so the core refuses the save
  with its own message instead of quietly clearing the field.

## apple/.gitignore

Lists what is generated and never committed: the Xcode project (made from
`project.yml`), the Rust xcframework, the Swift package's build folder,
the `build/` output folder, and the `Info.plist` and entitlements file
that XcodeGen writes from `project.yml`.

## apple/Bookshelf/BookshelfApp.swift

The app's entry point and its windows.

- `BookshelfApp`: declares three scenes. The main window shows `RootView`
  and starts the model. Its name is "Bookshelf" or "Bookshelf Preview"
  depending on the build (this shows in the Window menu and About). Its
  toolbar is each page's header, as on Linux, so the window title isn't
  shown in it. There is also a "Bookshelf Help" window and the Settings
  window. All three get the same `AppModel` from the app delegate.

## apple/Bookshelf/App/AppDelegate.swift

Owns the `AppModel` and looks after launching and quitting.

- `applicationWillFinishLaunching`: applies the light or dark look before
  any window shows, so screenshots never flash the wrong look.
- `applicationDidFinishLaunching`: starts the full-screen key watcher and,
  after half a second, opens the main window if macOS forgot to (see
  Gotchas).
- `watchFullScreenKey`: a local key monitor for ⌃⌘F that toggles full
  screen on the key window.
- `showMainWindowIfNeeded`: if no main-capable window is visible, picks
  the app's own item in the Window menu, the way a person would.
- `applicationDidBecomeActive`: refreshes the shelves if the journal or the
  day changed. Coming back the next day, "day 12" becomes "day 13".
- `applicationShouldTerminateAfterLastWindowClosed`: returns true. It is a
  single-window app, so closing the window quits.
- `applicationWillResignActive`: switching to another app saves the
  writing page now, rather than after the autosave pause.
- `applicationShouldTerminate`: while writing, delays the quit, makes the
  last save (and rescue, and asks if needed), then replies.
- `applicationWillTerminate`: checkpoints the journal.

## apple/Bookshelf/App/AppModel.swift

The heart of the app. `AppModel` holds everything the windows show, on
the main actor. Every call into the journal goes through `JournalWorker`,
off the main thread; the model awaits it and keeps what comes back.

- `Phase`: opening the journal, failed (with a message), welcome (no
  profiles yet) or ready (shelves showing).
- `Page`: what the main window shows, one page at a time: profiles,
  shelves, a book's page over them, and its reader or writer over that.
  Back goes one page down.
- `Problem`: an error to show in an alert. `PickedBook`: a book just
  picked in Add a Book, saved and waiting for a shelf, with this
  profile's existing entry for it, if any.
- State worth knowing: `keys` (the core's Mac shortcuts by title),
  `words` (the core's names for book sources and details), `edited` (who
  edited the open book, as its pill and line say it), `shelf` (the
  selected tab), `isSearchOpen` and `searchFocusRequest` (a
  counter bumped to ask the search field to take focus), `searchResults`
  (`nil` when not searching), `returningTo` (the book whose page was just
  left, so its card can take focus back), `writer` (the writing session
  while the writer is open), `lastRemoval` (the entry just removed, shown
  with an Undo button until another book is opened), `bookSheet` (the
  book page's open sheet: Edit Details, Update from a Source or Edit
  History; `nil` again once the book is left), `editor` (the
  writing page's text view, which the Format, Find and text menus act
  on), and `shelvesStamp` (the journal's change token and the day the
  shelves were laid out for).
- `start`: called once as the main window appears. Starts core logging,
  opens the journal off the main thread (it may migrate the database),
  reads the shortcut table, accent choices and book sources' words, seeds
  the demo journal if
  asked, opens the last profile and starts daily backups.
- `loadProfiles`: opens the preferred profile, else the last one used
  (kept in user defaults), else the first; with none, the welcome page.
- `openProfile`: switches to a profile's settings and shelves. It clears
  the undo history, because undoing a removal from someone else's shelves
  would be a surprise.
- `switchTo`, `showProfiles`, `newProfile`, `createProfile`: moving to and
  from the profiles page. Any writing is saved first.
- `show(_:title:)`: logs an error and shows it in an alert.
- `calendar`: the current calendar with the profile's first weekday.
- `accent`, `accentText`, `journalAccent`: the profile's accent for a
  light or dark window, as a tint, as text, and as the controls use it.
- `apply` (private): applies settings at once, fetching new accent
  shades only when the accent changed, and the page layout.
- `updateSettings`: changes a setting, applies it at once and saves it in
  order. If saving fails it shows the error and goes back to the old
  settings. A date format change reloads the shelves and the open book
  (its edited line has a date). `settingsWrites`, the queue these writes
  go through, is shared with the sources to search (`AppModel+Books`).
- `rename`, `setEmail`, `deleteProfile`: profile edits.
- `reloadShelves`: reads all three shelves, splits them into sections,
  records the change token and the day, and reruns the search. It drops
  the result if the profile changed meanwhile.
- `refreshIfChanged`: reloads only when the journal or the day changed.
- `show(_ shelf:)`: shows a shelf from any page (⌘1–3). A search stays and
  filters the new shelf too.
- `leaveToShelves`: back to the shelves; returns false if a failed save
  kept the writer open.
- `runSearch`, `visibleSections`, `focusSearch`, `toggleSearch`,
  `closeSearch`: the shelf search. A newer search makes an older one's
  results go away unseen. While searching, the year headings are
  dropped, as on Linux.
- `openBook`, `loadEntry`, `selectedEntry`: the book page. `loadEntry`
  also lays out the summary and asks who edited the book. If the entry
  can't be read, the app goes back to the shelf rather than showing an
  empty page.
- `setDates`: saves reading dates in order. The book may move shelf; the
  tabs follow it and VoiceOver announces the move.
- `readAgain`: starts another reading of a book today, on Reading.
- `remove`, `registerUndo`, `undo`, `redo`, `restore`: removing an entry
  with full undo and redo (see Gotchas). `undoLastRemoval` is the shelf
  note's Undo button. `dismissRemoval` hides the note; Edit › Undo still
  works.
- `announce`: a VoiceOver announcement.
- `pick`: saves a picked result as a book and says whether it's already
  on a shelf. (Searching and editing are in `AppModel+Books.swift`.)
  `add`: puts it on a shelf and opens its page. `openEntry`: "Open My
  Entry" from Add a Book.
- `hasOpenSheet`: Add a Book or one of the book page's sheets is open.
  Add a Book, New Profile, the shelves (⌘1–3), Search and the Book menu
  are off while it's true, so nothing changes behind a sheet.
- `canOpenPages`: whether the Book menu's page items apply.
- `openReader`, `openWriter`: open the reader or the writer. The writer
  starts in focus mode if the profile likes it.
- `writingStore` (private): where the writing page's text goes. In Debug
  builds with `-BookshelfFailSaves`, saves always fail (and with
  `-BookshelfFailRescue`, recovery copies too), to test the rescue path.
- `closePage`, `closeBook`, `returned`: back from the reader or writer to
  the book page, and from the book page to the shelf.
- `leavePage`: leaves the reader or writer for the book's page. The
  writer saves first; if that fails, the text is rescued and the alert
  asks. Returns whether the page was left.
- `finishWritingBeforeQuit`, `finish`: the same, for quitting.
- `startBackups`: today's backup at launch, then an hourly check (still one
  backup a day), so it keeps happening if the app stays open for days.
- `backUpNow`, `closeJournal`: a backup, and the checkpoint on quit.
- `SerialTasks`: runs async work one piece at a time, in the order it was
  added, so writes land in order.

## apple/Bookshelf/App/AppModel+Books.swift

Finding books and changing their details (see "Book sources, and details
every profile shares"). A demo journal never goes online: it gets
made-up results, covers and comparisons from `DemoJournal`.

- `searchSources`, `setSearchSources`: the sources this profile searches
  every time. Reading falls back to the usual two. Saving goes through
  the settings queue, ignores an empty list, and shows an error if it
  fails.
- `searchBooks`: runs a search and hands each update to `onUpdate` until
  the core says it's finished. A demo journal answers once.
- `searchThumbnail`: a search result's cover, by URL. Trouble returns
  nil: covers are decoration.
- `addByHand`: saves a book typed in by hand, as this profile. It isn't
  on any shelf yet, so it comes back as a `PickedBook` for the shelf
  question.
- `saveDetails`: Edit Details' Save, as this profile.
- `findUpdate`, `applyUpdate`: Update from a Source. `nil` from
  `findUpdate` means the source has no match. In a demo journal the
  ticked details are saved as an ordinary edit.
- `history`: the book's edit history for the Edit History sheet, in the
  profile's date format and the Mac's time zone.
- `bookChanged` (private): after a change, reloads the open book and the
  shelves and tells VoiceOver what happened.

## apple/Bookshelf/App/AppModel+Data.swift

Export and backups, for Settings › Data. The slow parts (a USB stick, a
big export) run beside the journal's queue, off the main thread.

- `BackupInfo`: the backup status plus the folder written with `~`.
- `backupInfo`: reads the status with the remembered folder open.
- `setBackupFolder`: keeps backups in a newly picked folder (or the
  default for `nil`) and makes a copy there at once. It saves a bookmark
  so the folder is still reachable after a restart; if that fails, it
  goes back to the default folder and reports the error.
- `export`: writes the profile's summaries into a "Bookshelf summaries"
  folder inside the chosen folder.
- `accentForeground`: the colour for text and icons on the accent (the
  avatar's initial).

## apple/Bookshelf/App/AppModel+Writer.swift

The writing page's menu commands. They act on its text view wherever the
keyboard focus is in the window (the find bar's field, say).

- `isWriting`: whether the writing page is showing. The Format menu, Find
  and the other text menus only work then.
- `attach`: the text view arrived or left.
- `format`: a Format menu or toolbar command, as one undoable edit named
  after the command.
- `find`, `textCommand`: Edit › Find actions and standard text commands
  (spelling, transformations, speech).
- `saveWriting`: File › Save (⌘S). It saves as you type anyway; this is
  for the reflex.
- `helpText`: a toolbar button's tooltip, such as "Bold (⌘B)".
- `KeyCombo.matches`: whether a key event is this key with exactly these
  modifiers. `KeyCombo.symbols`: the combo as menus write it (⌃⇧⌘F).

## apple/Bookshelf/App/Commands.swift

The menu bar. Keys come from the core's shortcut table, the same table
every Bookshelf and the manual share. Menu items are small views, so they
update as the model changes.

- `BookshelfCommands`: About names the build ("About Bookshelf Preview"
  in anything but a release). It also adds the File items, the text and
  Format items, the shelves in View, Focus Mode, a Book menu and Help.
  The toolbar menu items are removed, because the toolbar is how you get
  around (back, the shelf tabs) and must not be hidden or rearranged.
- `FileMenuItems`: Add a Book…, New Profile… (the profiles page with its
  form ready) and Save. Like the shelves, Search and the Book menu, Add
  a Book and New Profile are off while a sheet is open (`hasOpenSheet`).
- `ShelfMenuItems`: one item per shelf, with ⌘1–3.
- `BookMenuItems`: Write or Edit Summary, Read Summary, Read It Again and
  Remove from My Shelf (⌘⌫, which gives way to text editing while typing).
- `HelpMenuItem`: opens the Help window.
- `SceneID`: the window IDs.

## apple/Bookshelf/App/LaunchOptions.swift

What the app was launched with. Normally nothing: this build's journal in
Application Support. UI tests ask for a journal of their own, a fixed
window size and a light or dark look, so their screenshots are repeatable
and never touch anyone's real journal.

- `JournalChoice`: `own` (the real journal in a release, the preview
  journal otherwise), `fresh` (an empty temporary journal) or `demo` (a
  temporary journal filled by `DemoJournal`).
- `appearance`, `windowSize`: forced look and window content size.
- `failSaves`, `failRescue`, `styleProbe`: Debug-only test switches.
  UI tests run Debug builds, so Release never needs them.
- `init(arguments:)`: reads the flags. The look, size and test switches
  are only honoured with a test journal. Window sizes outside a sane
  range are ignored.
- `openJournal`: opens the journal this launch uses. It is slow (it may
  migrate the database), so call it off the main thread.

## apple/Bookshelf/App/SystemBridges.swift

Small bridges to AppKit and the system.

- `Appearance.apply`: sets light, dark or the system's look for every
  window. A UI test's forced look wins over the profile's setting.
- `TextEditing.activeTextView`: the text view being typed in, if any (a
  text field's editor counts). Used so ⌘⌫ leaves the text alone.
- `FolderPicker.choose`: a folder picker. In the sandbox, the folder is
  readable and writable until the app quits. `reveal` shows a file in
  the Finder.
- `HomeFolder.path`: the real home folder, read from the user database,
  because in the sandbox `NSHomeDirectory()` is the app's container.
- `BackupFolderAccess`: remembers the picked backup folder with a
  security-scoped bookmark. `whileAccessing` opens it for a piece of work
  (the folder may be on a drive that isn't plugged in). If the bookmark
  is stale (the folder was moved or renamed), it saves a fresh one.
- `Color(hex:)`, `Color.hex`: colours to and from `#rrggbb`.
- `KeyCombo.keyboardShortcut`: a core key combo as a SwiftUI shortcut.
- `AppModel.shortcut`, `AppModel.help`: a menu item's keys, and a tooltip
  with the keys added, such as "Add a book (⌘N)".

## apple/Bookshelf/App/WriterCommands.swift

The writing page's menus. They act on the page's text view through the
model, so they work wherever focus is in the window, and are off when the
writing page isn't showing.

- `TextMenuItems`: Edit's text group, in the usual Mac order:
  - **Search Your Shelves**, with ⌘F on the shelves, book page and reader.
  - **Find ▸** for the writing page: Find… takes ⌘F while that page shows,
    plus Find and Replace…, Find Next and Previous, Use Selection for
    Find and Jump to Selection, all through the text view's find bar.
  - **Spelling and Grammar ▸** and **Substitutions ▸**, remembered across
    launches (see `WritingPreferences`).
  - **Transformations ▸** and **Speech ▸**.
- `FormatMenuItems`: the Format menu, the same commands as the writing
  page's toolbar. Bold, Italic and Link take their keys from the core.
- `FocusModeMenuItem`: View › Focus Mode (⇧⌘F), also on the toolbar.

## apple/Bookshelf/Help/HelpView.swift

Help › Bookshelf Help (⌘?): the user manual, from the same source as every
other Bookshelf, with its contents down the side.

- `HelpView`: a split view. The sidebar lists the contents; picking one
  scrolls to that section. The sidebar is wide enough for the longest
  titles.
- `LaidOutManual`: the manual's intro and sections, laid out once.
- `layOut`: fetches the Mac's version of the manual and turns each part
  into blocks. The manual's own "contents" section is skipped, because
  the sidebar already is the contents.

## apple/Bookshelf/Look/BlocksView.swift

Markdown drawn natively from the core's blocks: the summary on a book
page, the reader, and the manual. HTML is never interpreted; it shows as
the text that was typed.

- `BlocksView`: lays out headings, paragraphs, list items, code, rules
  and so on, with the chosen family, size and line spacing. Headings get
  the right VoiceOver heading level. Bullets are hidden from VoiceOver;
  numbers are read.
- `text(_:code:)`: joins a paragraph's runs into one `Text`, each with its
  bold, italic, strikethrough or code style.

## apple/Bookshelf/Look/CoverView.swift

Book covers.

- `CoverCache`: decodes covers off the main thread, at the size they're
  shown, and keeps them in memory. Covers never change once saved, so the
  file path and size are the whole key. It uses `NSCache`, which is
  thread-safe and lets go of covers under memory pressure. ImageIO makes
  the thumbnail straight from the file, without decoding the full-size
  image first. Search-result covers (raw bytes) are decoded but not kept,
  because the core keeps those bytes.
- `CoverView`: a book's cover, or a made-up one when there's no image.
- `SearchCoverView`: a search result's cover, fetched by its thumbnail
  URL through the core as the row appears. Until then, and for good when
  there is no cover, it shows the made-up cover. Update from a Source
  uses it for the source's cover too.
- `SearchCoverLoads`: an actor that lets only three search covers load at
  a time. When a load finishes and others are waiting, its slot is handed
  straight to the next one in line. A row that's gone by its turn (a newer
  search replaced it) loads nothing.
- `CoverFrame`: a cover's look: the image, a hint of a spine on the left,
  corners rounded a little more away from the spine (3 and 6 pt, as on
  Linux), and a shadow. Covers are hidden from VoiceOver, since the title
  is always beside them.
- `CoverPlaceholder`: a plain cover in one of six muted colours (sage,
  clay, slate, plum, ochre, teal), with the title in serif. The colour is
  picked from the title with a small hash of its own, because Swift's
  `hashValue` changes every launch.

## apple/Bookshelf/Look/JournalStyle.swift

The journal's look, the same as on Linux (`style.css` and
`palette-*.css` in `bookshelf-app`): paper behind, white cards, ink text,
calm pill buttons and round icon buttons. The only colours are the shared
palette's and the profile's accent, mixed the same way as in `style.css`.

- `Shade`: one palette colour in light and dark. `mixed` is `style.css`'s
  `mix()`. `color` follows the window's look.
- `Palette`: the shared colours and their mixes: `paper` (the desk behind
  everything), `card` (cards, panels, tabs and buttons), `ink` (text),
  `rule` (lines between rows), `edge` (light ink for edges), `field`
  (medium ink for fields and an off switch), hover and pressed shades,
  the destructive reds, the blue of Inventaire's square marker
  (`markerBlue`), a picked source card (`selectedCard`), and the warning
  box's fill, edge and text.
- `JournalAccent`: the accent as controls use it. A filled button or an
  on switch uses the accent a shade deeper, so the words on it keep 4.5:1
  contrast with every accent. `standard` is the default blue until a
  profile's accent is known. It's passed down as an environment value.
- `PillButtonStyle`: a calm pill led by its words: plain (card with an
  edge), primary (accent), destructive (red) or selected (ink, for the
  chosen one of a set, such as Search by or the source to compare with).
- `IconThenTitle`: a label's icon then its title, a little apart.
- `CircleButtonStyle`: the header's round icon buttons; `isOn` (the open
  search) fills them with ink. `CircleChrome` draws the same circle around
  a menu, which draws its own button inside.
- `BackButtonStyle`: back, plain and muted, darker under the pointer.
- `ShelfTabStyle`: a shelf tab pill; ink when selected.
- `CardButtonStyle`: a book card, a touch darker under the pointer, with
  the accent's focus ring 2 pt outside it.
- `pageBackground`: a page's background, with the toolbar the same colour
  and no line between them, as on Linux.
- `Panel` / `panel()`: the card colour, an edge and round corners, for
  Settings groups and book-page sections. `GroupHeading`: a group's
  heading in the title font.
- `FieldChrome` / `fieldChrome()`: a text field drawn on the page, with a
  focus ring while typing and a red edge when invalid.
- `Choice`, `ChoicePicker`: a choice shown as a pill with a chevron that
  opens a menu of the others.
- `JournalSwitchStyle`: a pill switch with a sliding knob.

## apple/Bookshelf/Look/Typeface.swift

The app's typefaces. iA Writer Duo and Source Serif 4 are bundled in the
app's `Resources/Fonts` and registered for this app only by
`ATSApplicationFontsPath`. Sans-serif and monospace are the system's.

- `title`, `text`: titles and summaries, in Source Serif or the system
  sans-serif (the profile's "Titles and summaries" setting).
- `writing`: the writing font as a SwiftUI font, for the settings preview.
- `writingFonts`: the writing font as AppKit fonts. Code is set in the
  system monospace, unless the writing font is already fixed-width (or iA
  Writer Duo, which nearly is).
- `code`: code in summaries.
- `ProfileSettings.textSize`: the writing size in points.
- `PageLayout.columnPoints`, `wrapPoints`, `linePoints`: the core's pixel
  measurements in points (× 0.75; see Gotchas).

## apple/Bookshelf/Settings/DataSettingsTab.swift

Settings › Data: export and daily backups.

- `DataSettingsTab`: Export… asks for a folder and writes the summaries
  there, then offers Show in Finder. The backups group shows the folder
  (truncated in the middle, so the folder's own name stays in view), when
  the latest backup was made, and Change…, Use Default and Show in
  Finder. It reminds people to keep backups on another disk.

## apple/Bookshelf/Settings/SettingsView.swift

Settings (⌘,) for the open profile. Every change is saved and applied at
once. It's a normal Mac Settings window with a tab for each part, drawn
like the Linux settings page: groups of rows in panels, pill buttons,
choices as pills, and a switch.

- `SettingsView`: the tabs, or "No Profile Yet" before there is one.
- `AppModel.setting`: a binding to one setting that saves on change.
- `SettingsPage`, `SettingsGroup`, `SettingRow`, `RowRule`,
  `SettingLabel`, `SettingNote`: the building blocks of every tab.
- `ProfileSettingsTab`: name, email (with why it's asked), and deleting
  the profile. Delete first offers Export First…, then a second step.
- `DeleteProfileSheet`: the second step: the name has to be typed, so a
  stray click can't delete someone's journal.
- `AppearanceSettingsTab`: theme, accent and the titles font, with a
  preview.
- `AccentPicker`: the core's eight accent colours, plus a colour well for
  any other colour.
- `WritingSettingsTab`: writing font, size, line spacing, page width and
  "start in focus mode", with a preview.
- `ReadingLogSettingsTab`: date format, first day of the week (for the
  date pickers) and which shelf to open to.

## apple/Bookshelf/Views/AddBookSheet.swift

Add a Book (⌘N): search the profile's book sources as you type, pick a
result, then pick its shelf. For a book already logged, it offers to open
the entry or read it again. If nothing is found, it offers the backup
sources, then adding the book by hand.

- `AddBookSheet`: two pages in one sheet, the search and the by-hand
  form.
  - **The search.** The query, what to search by, and the sources make up
    the search's key. When any of them changes, the search task restarts:
    it waits 400 ms, then shows each update as it comes, and a newer
    search cancels the older one. While anything is still searching, the
    field shows a spinner.
  - **Advanced** opens a panel: Search by (Anything, Title, Author,
    ISBN, which also changes the field's prompt), and a card per source
    with a checkbox. "Use the usual two" resets the picks. "Search these
    every time" saves the picks as the profile's sources, and keeps
    saving them while it's ticked; unticking it goes back to the usual
    two. It starts ticked when the saved sources aren't the usual two.
  - **One-off searches.** The backups' buttons, and "Search the backups
    too", search other sources just this once (`oneOff`). Typing a new
    query, changing Search by or changing the picks drops back to the
    picked sources.
  - **What it shows**, in order: a failed search (it needs the
    internet), "Find a Book" before anything is typed, "Pick a Source"
    with none picked, then the results. If a source didn't answer, a note
    above the results says so. When everything has finished with
    nothing, `BackupsPanel` takes their place.
  - **Picking** a result saves the book, then asks which shelf (or, if
    it's logged already, "Open My Entry" or "Read It Again"). The row
    being saved is known by source and id together, since two sources
    can use the same id.
  - **By hand.** Add by Hand… (or the link under the backups) opens the
    form, filled in from the query: the title, the author or the ISBN,
    depending on Search by. Save needs a title, then asks which shelf.
    Back (or Esc) returns to the search.
- `SheetMessage`: an icon, a heading and a line, for the empty states.
- `SourceCard`: a source in the Advanced panel: its name, marker,
  "· usual" for the usual two, and a note on what it's good for.
- `SearchNote`: which sources didn't answer, with "Search the backups
  too" when backups are left to ask.
- `BackupsPanel`: "Nothing found in Open Library or Inventaire", then
  Search All Backups and one button per backup not yet asked (its
  tooltip is the source's note), and "Add the book by hand".
- `ResultRow`: a result's cover, title, subtitle, author and year, and a
  pill naming its source. The cover is hidden from VoiceOver, since the
  row names the book.

## apple/Bookshelf/Views/BookFormView.swift

A book's details as a form, for adding by hand and for Edit Details.

- `BookFormFields`: the cover on the left, with Choose Image… (JPEG, PNG,
  GIF or WebP) and No Cover, and the details beside it. Labels come
  from the core's field names; a detail someone edited reads "Title ·
  edited". The cover shows the choice so far: the picked file, or the
  plain cover after No Cover.
- `FormField`, `AboutField`: a labelled text field, and the taller box
  for "About this book".
- `FormButtons`: a problem line (read out by VoiceOver), a spinner while
  saving, Cancel (Esc) and Save (Return, off until there's a title).
- `EditDetailsSheet`: Book page › ⋯ › Edit Details…. The form, filled in
  from the book, with a note that the change is for everyone on this
  computer. Save goes through `saveDetails` as the open profile; a
  refusal from the core (a page count that isn't a number, say) shows on
  the problem line and the sheet stays open.

## apple/Bookshelf/Views/BookPageView.swift

A book's page.

- `BookScreen`: the book page, or a moment's wait while the entry loads.
- `BookBackButton`: back to the shelf (Esc). It's switched off while a
  sheet is open, so Esc in a sheet only ever closes the sheet.
- `BookPageView`: as on Linux: the book, what it's about, when it was
  read, and the summary, in one readable column. Under the book's facts
  are a pill naming where its details came from ("From Open Library",
  "Added by hand") and, if someone edited them, a pill and a line saying
  who and when. With more than one editor the pill reads "Multiple
  editors" and is a button that opens the edit history. "About this
  book" ends with the Wikipedia credit when the core gives one. The
  header has back, the book's title, and a ⋯ menu (Edit Details…, Update
  from a Source…, Edit History… for a book with a history, Read It Again,
  Remove). The three sheets hang off this page through
  `AppModel.bookSheet`, so the menus know one is open. Clicking the
  summary opens the writing page.
- `ReadingDatesView`: started and finished dates, each with a calendar,
  Today and Clear, and "Finished in 10 days" once both are set. Days that
  would contradict the other date can't be picked.
- `DateRow`, `CalendarPopover`: one date and its calendar, with the week
  starting on the profile's day.

## apple/Bookshelf/Views/EditHistorySheet.swift

Book page › ⋯ › Edit History…, or the "Multiple editors" pill.

- `EditHistorySheet`: "Edit History" and the book's title, then one row
  per change, newest first: the core's line ("Sam changed publisher")
  with its day beneath. Each row is one element to VoiceOver. The
  history loads through `AppModel.history`, off the main thread; until
  then it says "Loading the history…", and it shows the error if that
  fails. Done (Return) or Esc closes it.

## apple/Bookshelf/Views/ProfilesView.swift

Who's reading: every profile, and a form for a new one, as on Linux. Back
from the shelves comes here. The first time, it is the welcome page.

- `ProfilesView`: the list and the form.
- `ProfileRow`: a profile's initial, name and a chevron.
- `Avatar`: a profile's initial in a circle of the accent colour. The
  letter is near-black on light accents and white on the rest.
- `ProfileForm`: name and optional email (with why it's asked). On the
  welcome page, or after File › New Profile…, the name field takes the
  keyboard focus.

## apple/Bookshelf/Views/ReaderView.swift

The summary on its own, for distraction-free reading: one centred column
on the card colour. Its titles and text use the profile's "Titles and
summaries" font, at the writing page's text size (so Settings › Writing ›
Text size also sizes the reader). The column is as wide as the writing
page's. Full screen (⌃⌘F) hides everything else. Esc leaves full screen
first, then the page.

- `ReaderView`: the page, with generous line spacing since it's for
  reading. The header has back, the title in the middle (as on Linux,
  which also keeps Edit at the right) and Edit.
- `leaveFullScreenOrPage`: Esc's two steps.

## apple/Bookshelf/Views/RootView.swift

The main window: one page at a time, as on Linux.

- `RootView`: picks the page from the model's phase and page. It also
  hosts the Add a Book sheet (the accent is applied outside the sheet so
  the sheet gets it too), the error alert, and the window setup. The
  window's undo manager is handed to the model so Edit › Undo names
  removals. The title bar separator is turned off so the header is flat,
  as on Linux. A UI test's window size is applied here.
- `StartupErrorView`: shown instead of the shelves when the journal can't
  be opened, so the window explains itself. It mentions the daily
  backups kept beside the journal.
- `WindowAccessor`: hands over the hosting `NSWindow` once, after SwiftUI
  has finished sizing the window itself.

## apple/Bookshelf/Views/ShelfPage.swift

A profile's shelves, as on Linux. The header has back (to the profiles)
and Add a Book on the left, the three shelf tabs in the middle, and search
and Settings on the right. Below it are the shelf's books as cards, and
the search field when it's open.

- `ShelfPage`: the page and its header. Each header button is its own
  toolbar item with its own name (see Gotchas).
- `ShelfTabs`: the three shelves as pills; the showing one is filled with
  ink and read as selected by VoiceOver.
- `ShelfSearchField`: filters the shelf as you type; Esc closes it. When
  the search opens (⌘F or the header button), it takes the keyboard once
  it's in the window.
- `ShelfGrid`: the shelf's heading, then its books as cards, a year at a
  time on Finished. Up to three cards a row, every row centred, every
  card as tall as the tallest. When anything the card heights depend on
  changes (profile, shelf, search, font, card text, cover, edited badge,
  column count), the grid is rebuilt so it measures afresh.
- `ShelfColumn`: the grid at one width. Cards share the tallest height
  measured so far; it only grows, since cards are measured as they scroll
  into view. Back from a book page, it scrolls that book's card into view.
- `SectionHeader`: "2026" with "12 books" beside it.
- `EmptyShelf`: what an empty shelf, or a search with no matches here,
  says.
- `EntryCard`: one book: cover, title, author, date line and a taste of
  the summary. A book whose details were edited has a small pencil badge
  in its top corner; its tooltip, and the card's VoiceOver label, say who
  ("Edited by Sam"). It is one button to VoiceOver; click, Space or Return
  opens it. The date line may shrink a touch to fit, because the Mac's
  bold is a little wider than Linux's. Back from its page, it takes the
  keyboard and VoiceOver focus again.
- `RemovedNote`: "Removed “Dune”" with Undo, at the bottom of the shelf
  until another book is opened.

## apple/Bookshelf/Views/SourceViews.swift

The small pieces that name a book's source or its editor, shared by Add a
Book, the book page, the shelf and Update from a Source.

- `SourceMarkerView`: a source's marker, as the core picks it: a dot
  (Open Library), a blue square (Inventaire), an outline (the backups),
  or nothing (added by hand). `onInk` draws it on a selected pill.
  Markers are hidden from VoiceOver; the name beside them is read.
- `SourcePill`: a marker and a name in a pill ("From Inventaire").
- `EditedPill`: a pencil and "Edited by you" (or "Multiple editors") in
  an ink pill.
- `EditedBadge`: the shelf card's round pencil badge, with the words as
  its tooltip and VoiceOver label.
- `SourceStatusPill`, `SourceStatusRow`: one pill per source asked, above
  the results: a spinner while it searches, then "2 found", "nothing
  found", why it was skipped ("needs an ISBN") or "didn't answer". The
  tooltip and VoiceOver give the source's own message when it didn't
  answer.
- `WrapLayout`: lays its views out in rows, starting a new row when the
  next one won't fit.

## apple/Bookshelf/Views/UpdateFromSourceSheet.swift

Book page › ⋯ › Update from a Source…: compare the book with one source
and take the details you tick (see "Book sources, and details every
profile shares").

- `UpdateFromSourceSheet`: "Compare with" the usual two as pills, plus
  the book's own source if it's a backup, and More Sources for the rest.
  It starts on the book's source (Open Library for a book added by hand).
  Picking another source looks again; an answer that comes after the
  switch is dropped. It shows "Looking in …", "… has no match", the
  error, "Already up to date", or the table. Under the table, the
  warning box shows once an edited detail is ticked. The button's title
  comes from the ticks ("Use 2 ticked", "Replace my edit and use 2"); it
  is red, and not the default button, when it would replace an edit.
  Warnings and problems are read out by VoiceOver.
- `CompareTable`: Use, Detail, Yours now and From the source. A detail
  is a row if the source offers something different, or if the book
  already has it and the source agrees. Only offered details get a
  checkbox; the rest say "Same". An edited detail carries its own
  editor's mark (✎ Your edit, ✎ Sam's edit). The cover row shows both
  covers.
- `WarningBox`: the warning in bold, then the core's follow-up line
  ("What you wrote there will be gone, though you can always edit it
  again.").

## apple/Bookshelf/Writer/FullScreenToolbar.swift

In full screen, the toolbar slides away on the reader and writer, and
comes back when the pointer reaches the top of the screen, as in other
writing apps. Elsewhere (the shelves, with their search field) it stays.

- `toolbarHidesInFullScreen`: the modifier pages use.
- `FullScreenToolbarHiding`: SwiftUI's own setting on macOS 15; on macOS
  14, a `FullScreenToolbar` watcher.
- `FullScreenToolbar.Watcher`: watches its window enter and leave full
  screen and sets the app's presentation options to auto-hide the
  toolbar (allowed only together with full screen and an auto-hiding menu
  bar). It remembers the options from before, to restore them.

## apple/Bookshelf/Writer/RescueAlert.swift

Asks what to do when leaving the writing page (or quitting) and the
summary couldn't be saved. By then the text is already safe in the
recovery folder, or on the clipboard; the alert says which.

- `RescueAlert.ask`: shows the alert as a sheet on the window if it's
  visible, else on its own, and returns `keepOpen` or `closeAnyway`. Keep
  Open is the default. The other button reads Quit Anyway when quitting,
  else Close Anyway.
- `Revealer`: the Show in Finder button under the message. It sits in the
  alert's accessory view, centred, at least as wide as the alert's text,
  and leaves the alert open when clicked.
- `Announcer.say`: a spoken VoiceOver note. High priority interrupts what
  is being read; medium and low wait their turn.

## apple/Bookshelf/Writer/WriterView.swift

The writing page: a quiet, centred column of Markdown in the writing
font, with the marks dimmed, a formatting bar, focus mode, and a status
line with the word count and whether it's saved.

- `WriterView` / `WriterPage`: the editor, the status line and the
  toolbar (Done, the format bar, Focus and Read). Each summary opened gets
  a new text view.
- `look`: the editor's look from the profile's settings and the core's
  page layout, with the caret in the accent colour.
- `announceChange`: the status line is read when someone goes to it. Only
  a failed save, and the first good save after one, are announced.
  Routine autosaves stay quiet, or VoiceOver would interrupt every pause
  in typing.
- `WriterStatusLine`: "65 words · Saved", or "Not saved: …" in red.
- `FormatBar`: the toolbar's formatting buttons and Heading menu.
- `Color.quietText`, `Color.errorText`: the app's accessible grey and red
  (see Gotchas).

Done's tooltip is "Save and go back to the book": it returns to the
book's page, not the shelf.

## apple/Bookshelf/Writer/WritingEditor.swift

Puts the AppKit text view into SwiftUI. The text view owns the text while
the page is open; the session hears about each change and saves it.

- `WritingEditor.Look`: font, size and column width (points), spacing, and
  the caret colour for light and dark.
- `makeNSView`, `updateNSView`, `dismantleNSView`: create the page, keep
  its look, focus mode and spelling settings current, and tell the model
  when the text view arrives or leaves (menu commands go to it).
- `Coordinator.textDidChange`: passes each change to the session.
- `Coordinator.textView(_:doCommandBy:)`: Return, Tab and Shift-Tab in a
  list follow the core's list rules (next item, nest, un-nest). Anywhere
  else, with Shift-Return (always a plain line break) or another modifier,
  or while an input method is composing, they do what they always do.
- `WritingPageView`: the scroll view and text view as one centred column.
  It builds the TextKit 1 stack by hand. The text view is plain text
  only: pasting brings words, not someone else's fonts. Link and data
  detection are off, since they mean nothing in plain text. The find bar
  sits above the text.
- `apply`: restyles everything for a new look; does nothing if unchanged.
- `updateMargins`: centres the column, never lets the page scroll
  sideways, and leaves half the window (at least 120 pt) below the last
  line.
- `viewDidMoveToWindow`: once on screen, gives the text view the focus
  and shows the caret (mid-page in focus mode).
- `StyleProbe`, `CaretProbe`: invisible elements for UI tests
  (`-BookshelfStyleProbe`). The first reports what the styler set; the
  second reports how many lines show above and below the caret.

## apple/Bookshelf/Writer/WritingPreferences.swift

Edit › Spelling and Grammar and Edit › Substitutions for the writing page,
remembered across launches in user defaults.

- `WritingPreferences`: the values, saved on change. Spell checking and
  smart copy/paste start on; grammar starts off; automatic correction
  follows System Settings › Keyboard until changed here. Smart quotes,
  smart dashes and text replacement start off, because they change
  Markdown's characters.
- `binding`: a menu toggle's binding.
- `Values(view)`: what a text view has now (changed from its own menus or
  panels). `apply(to:)`: sets them, touching only what differs.

## apple/Bookshelf/Writer/WritingTextView.swift

The writing page's text view (TextKit 1, plain text): the centred column,
the prompts on an empty page, focus mode, typewriter scrolling, caret
room, and its own undo history.

- `topMargin`: space above the first line. `textContainerOrigin` puts the
  text there. The text view adds the container inset twice when it sizes
  itself, which is how the room below the last line is made.
- `pageUndo`, `undo`, `redo`, `validateMenuItem`: the page's own undo
  history. Edit › Undo and Redo reach the text view first while it has
  focus.
- `prompts`, `draw`, `didChangeText`: the questions drawn where the text
  starts while the page is empty. They go on the first keystroke and come
  back on an empty page.
- `isFocusing`, `refreshFocus`, `dimmedColor`: focus mode (see "TextKit
  1, caret room and typewriter scrolling").
- `scheduleCentering`, `centerCaretLine`: typewriter scrolling.
- `caretRoomLines`, `scheduleCaretRoom`, `keepCaretClear`: caret room.
- `caretRoomDescription`: for UI tests, "above=12.0 below=3.0".
- `caretLineRect`: the caret's line, including the extra line after a
  final newline or on an empty page.
- `cancelOperation`: Esc leaves full screen first; otherwise it does what
  it always does in text (offers completions).
- `performFind`, `perform(command:)`, `format`: menu commands, each first
  making the text view the focus.
- `applyChecking` and the overridden checking properties: the app's
  saved spelling and substitution settings go in; changes made from the
  text view's context menu or the system's Substitutions panel come back
  out to be remembered. `reportsChecking` stops the app's own changes
  from echoing back.

## apple/BookshelfKit/Package.swift

The Swift package for everything that isn't a view: it wraps the core,
holds the app's models, and the writing page's text engine (AppKit text,
no windows), so all of it can be tested with `swift test`.

- `bookshelf_ffiFFI`: the Rust core as a binary target, built by
  `build-xcframework.sh` (not committed).
- `BookshelfFFI`: the generated bindings. They link SystemConfiguration,
  Security and CoreFoundation, which the Rust networking code needs (proxy
  settings and TLS).
- `BookshelfKit` and its tests.

## apple/BookshelfKit/Sources/BookshelfKit/BuildChannel.swift

Which build this is (see "Build channels").

- `channel(infoValue:)`: only the exact string "Stable" is a release.
- `current`: this app's channel, from Info.plist.
- `appName`: "Bookshelf" or "Bookshelf Preview", for the main window and
  About.

## apple/BookshelfKit/Sources/BookshelfKit/Conveniences.swift

Small helpers around the core's types.

- `JournalDate`: dates as the core writes them, `YYYY-MM-DD`, a day on the
  user's calendar with no time or time zone. `date(from:)` refuses days
  that don't exist (Feb 30) instead of rolling them into the next month.
  `utcOffsetMinutes` gives the calendar's offset from UTC (UTC+2 is 120).
- `Date(unixMilliseconds:)`: a timestamp from the core.
- `EntryDetail.startedDate`, `finishedDate`, `createdAt`, `updatedAt`.
- `TextEdit.range`, `newSelection`: a core edit as `NSRange`s (UTF-16).
- `formatEdit`, `listKeyEdit`: what a formatting button or list key does
  with the current selection. `nil` from `listKeyEdit` means the key
  isn't the list's here; an empty edit means it is, with nothing to do.
- `CoreError.userMessage`: the error as a sentence to show people.

## apple/BookshelfKit/Sources/BookshelfKit/CoreLog.swift

Sends the core's log messages to the unified log (Console.app), under the
app's subsystem and the "core" category. The core never logs what anyone
wrote, so its messages are logged as public.

- `CoreLog.start`: routes the core's messages here from now on.

## apple/BookshelfKit/Sources/BookshelfKit/DemoJournal.swift

A made-up journal for screenshots and UI tests: three profiles (Avery,
Sam, Jordan), books on every shelf across two years, and summaries with
Markdown. It never goes online.

- `seed`: fills an empty journal and returns Avery's profile. The
  chosen theme is set on every profile, so screenshots can be light or
  dark. Dates count back from "today", with two books finished last year.
  A book can carry `edits`, saved as an ordinary edit by the profile
  whose book it is. Avery has edited Piranesi's publisher
  (`editedPublisher`), so "Edited by you" shows. Avery edited Dune's
  publisher and Sam its ISBN (`dunesIsbn`), so Dune shows "Multiple
  editors" and an edit history. Moby-Dick comes from Inventaire, so its
  description has the Wikipedia credit.
- `searchResults`: Ursula K. Le Guin's books, from Open Library,
  Inventaire and the Library of Congress. Two have no cover, to show the
  stand-in.
- `search`: what Add a Book finds in a demo journal. It matches the
  query the way the core does, keeps only the sources asked (never "by
  hand"), and gives each a status: HathiTrust skips anything but an ISBN
  search, the Library of Congress skips ISBNs. It answers once, finished.
- `searchCover`: a plain PNG in one of three muted colours, the size of an
  Open Library thumbnail, for a made-up `demo-cover:` URL. Any other URL
  gets nothing.
- `comparison`: Update from a Source without a source. The source
  "offers" the publisher the book was seeded with, 300 pages and a
  made-up ISBN where the book has none, and a made-up description. The
  cover is never offered. Each edited detail's editor is worked out for
  the viewer (`editor(of:field:viewer:)`): the profile whose seeded edit
  it was, else the book's latest editor. A book added by hand in the
  demo, with no editors, reads as the viewer's ("✎ Your edit"), as the
  core says for the profile that added it. `applying` turns the ticked
  details into an ordinary edit.
- `averysBooks`, `samsBooks`: the books. Sam has Dune too: the same book,
  a separate entry.

## apple/BookshelfKit/Sources/BookshelfKit/Highlighting.swift

- `highlightRanges`: the core's Markdown highlighting as ranges in a Swift
  string, counted in UTF-16 like `NSString`.

## apple/BookshelfKit/Sources/BookshelfKit/JournalWorker.swift

Runs calls into the Rust core off the main thread (see "The threading
model"). It also re-exports the generated bindings, so the app only
imports `BookshelfKit`.

- `init(directory:)`, `init(channel:)`: open or create a journal in a
  folder, or this Mac's journal in Application Support (a preview build
  has its own).
- `close`, `closeNow`: checkpoint the journal. Safe to call twice; the
  journal stays usable.
- `changeToken`: changes whenever the journal does, to skip refreshes.
- Profiles, settings, shelves and entries: thin wrappers around the
  core. `shelf` lays a shelf out for a given day ("day 12", "Added Sep
  5"). `setDates` refuses finishing before starting. `saveBody` stores
  line ends as `\n`. `rescueBody` writes to the recovery folder and
  returns the file. `remove` returns a `Removal`; `restoreEntry` puts it
  back exactly as it was.
- Books and their details, on the queue: `book`, `addBook(_:for:)` (by
  hand, as a profile; no shelf yet), `editBook(_:_:for:)` (as a profile,
  so the core can say who edited), and `searchSources`,
  `setSearchSources` (the profile's sources to search every time).
- Beside the queue: `startSearch` (returns a handle), `searchThumbnail`
  (a result's cover by URL; the core refuses hosts that aren't a
  source's, keeps a few downloading at once, and keeps them for the
  session), `saveSearchResult` (with description and cover),
  `findSourceMatch` (`nil` when the source has no match),
  `applySourceMatch` (saves the ticked fields), `history` (a book's
  changes as lines with their day, newest first, for a profile, in a
  date format and the Mac's time zone at that moment), `backupStatus`,
  `setBackupFolder`, `backUpNow` (once a day; returns the new file),
  `exportMarkdown`.
- `nextUpdate(of:)`: waits for a search's next update on a GCD thread;
  `nil` once the search is over. Cancelling the waiting task cancels the
  search.
- `inBackground`: runs blocking work on a GCD thread.
- `SourceUpdate`: a source's comparison, and the match that
  `applySourceMatch` needs (none in a demo journal, which can't apply
  one).
- `Removal`: what Undo and the announcement need: the handle, the id and
  the title.

## apple/BookshelfKit/Sources/BookshelfKit/JournalWorker+Text.swift

The core's journal-free helpers, as static functions on `JournalWorker`
(see "The threading model"): Markdown blocks, the Mac's manual and
shortcuts, accents and their light and dark shades, the page layout,
writing prompts, the autosave delay, word count, email checking (blank is
`nil`), the shelf search (`nil` with no query) and paths with `~`.

- `bookWords`: the core's names for book sources and details, as
  `BookWords`.
- `editedWords`: who edited a book, for the profile looking at it:
  `EditedWords`, a pill ("Edited by Sam", "Multiple editors") and a line
  ("Sam changed: publisher · Dec 10, 2026"), or `.unedited`. The date is the local day
  of the edit.
- `AccentPalettes`: one accent's shades for light and dark windows.

## apple/BookshelfKit/Sources/BookshelfKit/Presentation.swift

The words and groupings the Mac app shows, kept out of the views so they
can be tested. The core lays out the shelves; this is what's left.

- `Shelf.inOrder`, `title`, `heading`, `addTitle`, `emptyMessage`,
  `systemImage`: each shelf's names, as every Bookshelf has them ("Reading
  now", "Finished", "Someday"), and its icon.
- `ShelfSection`: a run of entries under one heading: a year on Finished,
  a shelf in search results, or a whole shelf with no heading. Its id
  stays stable across refreshes.
- `ShelfLayout.sections`: a shelf's rows as sections; a heading with
  nothing under it is dropped. `search`: matches from every shelf, one
  section per shelf, in tab order. `count`: entries in all sections.
- `BookGrid`: the card grid as every Bookshelf lays it out. The column is
  at most 688 pt (a 720 pt clamp less 16 pt each side, as on Linux),
  cards are 16 pt apart, three to a row from 600 pt, two from 400 pt,
  else one. Only the last row can be short.
- `JournalDate.display`: a date in the profile's format, the same way the
  core writes it in meta lines ("Sep 5, 2026").
- `Wording`: the app's sentences: "Finished in 10 days", word and summary
  counts, a search result's byline, a book's facts, the backup line, and
  why a profile can have an email (it is sent only to Open Library).
  For Add a Book: what to search by and the field's prompt, a source's
  status ("2 found", "didn't answer"), "Nothing found in Open Library or
  Inventaire", "Inventaire didn't answer, so these are from Open Library
  only." and "· 3 of 7 picked". For the details sheets: the edit note,
  the update sheet's intro and its "Looking in …", "no match" and "up to
  date" lines. `joined` lists names as people write them ("A, B or C").
- `BookWords`: the core's names for each source (name, pill, marker),
  its list of sources with notes, and each detail's label. `usual` and
  `backups` split the sources; `inOrder` puts picks in the core's order.
  `fieldName` and `formLabel` are a detail's name in the update table and
  on the form ("About", "About this book", "Title · edited").
- `SearchPicture`: reads a search update: which sources failed, found
  nothing or answered, whether nothing was found once it finished, which
  backups are left to ask, the headline and the note about sources that
  didn't answer.
- `BookForm`: the form's text fields. It fills from a book, or from a
  query (into the title, author or ISBN, by what was searched). `edit`
  makes the core's `BookEdit`: blank fields become `nil`, and a page
  count that isn't a number becomes 0 so the core refuses it (see
  Gotchas). `hasTitle` decides whether Save is on.
- `UpdateTicks`: the update table's rows and what's ticked. It starts
  with the core's ticks. Only offered details can be ticked.
  `replacedEdits` are ticked details that were edited, and
  `replacedEditors` who edited each ("someone" when the core names
  nobody). `warning`, `buttonTitle` and `tail` are the core's words for
  those editors; `mark(_:)` is one row's.
- `RGB`: an sRGB colour as `#rrggbb`, as the core stores accents.
- `MenuShortcuts`: the titles the Mac app looks up in the core's shortcut
  table, and `table` to build the lookup.

## apple/BookshelfKit/Sources/BookshelfKit/Writing/FormatCommand.swift

The writing page's formatting commands, in the order the Format menu and
toolbar show them. Each maps to one of the core's `FormatAction`s.

- `title`: the menu item, the button's label, and the name Edit › Undo
  gives it.
- `action`, `systemImage`, `shortcutTitle` (only Bold, Italic and Link
  have keys).
- `groups`: the menu's groups, with a divider between each. `headings`:
  the toolbar's Heading menu.

## apple/BookshelfKit/Sources/BookshelfKit/Writing/LiveHighlighter.swift

- `LiveHighlighter`: keeps Markdown styled as it's edited (see "TextKit
  1"). Only the lines an edit touched are restyled, before the storage
  finishes processing the edit. Fonts are still fixed up afterwards, for
  emoji and other characters the writing font lacks. Styling never
  registers undo. Text still being composed is left alone until it is
  committed, which is an edit of its own. `lastRestyled` records the
  lines, for tests. Text storage edits happen on the main thread, so the
  delegate method assumes the main actor.
- `Sentences.around`: the sentence around the caret, for focus mode. It
  stays within the caret's line, since a Markdown line is its own
  heading, list item or paragraph. Between two sentences it's the next
  one; at the end of a line, the last. An empty line has none. Spaces
  after a sentence aren't part of it.
- `applyFormat`: a formatting command as one undoable step. With nothing
  selected, inline styles take the word at the caret. The undo step is
  kept separate from the typing before and after it.
- `applyListKey`: a list key as one undoable step. Returns false when the
  key isn't the list's, so it does what it always does.
- `wordRange`: the word at the caret, as a double-click would select it,
  or the word just before it. Spaces and punctuation aren't a word.

## apple/BookshelfKit/Sources/BookshelfKit/Writing/MarkdownStyler.swift

Styles Markdown on the writing page from the core's spans: headings bold
and larger, real bold and italic faces, quotes in italic and a softer
colour, code on a faint background, struck text, and the marks themselves
dimmed. The core highlights each line on its own, so after an edit only
the touched lines need restyling.

- `markdownStyle` attribute key and `MarkdownStyle`: the styles a run has,
  stored on the text but never drawn. Bits hold bold, italic, quote,
  code, strike and marks; bits 8 to 10 hold the heading level. Tests and
  the UI tests' probe read it.
- `restyleAll`, `restyle(_:around:)`: restyle all text, or the whole lines
  a range touches. Call inside a batch of edits so the changes are laid
  out once.
- `spaceLines`: space below a line only when a line of text follows it.
  None below a blank line or the line before one. The line before the
  edited lines is redone too, since whether a blank line follows it may
  have changed.
- `styles(of:length:)`: each UTF-16 unit's styles. A heading's level is the
  number of `#`s its line starts with.
- `attributes(for:)`: the attributes for a style, made once and cached.
  Fonts without a real bold or italic face are thickened or slanted.
- `describe`: a short text listing of the styles set, like `bold 8-13`,
  for tests and the probe.

## apple/BookshelfKit/Sources/BookshelfKit/Writing/WritingLook.swift

- `WritingFonts`: the writing font and the faces Markdown needs. When a
  family has no bold or italic face, the regular face stands in and is
  marked synthetic.
- `WritingLook`: fonts and spacing. `paragraphStyle` has space below;
  `blankLineStyle` has none. A blank line is the gap between paragraphs,
  so it takes one line's height (as in iA Writer), not a line plus
  spacing below it and below the line before. `headingScale` makes levels
  1 to 3 larger.
- `WritingPalette`: the page's colours, each worked out at draw time for
  the current look (light, dark, increased contrast), so switching
  appearance recolours the page without restyling. `ink` is the text
  colour at an alpha, stronger when Increase Contrast is on.

## apple/BookshelfKit/Sources/BookshelfKit/Writing/WritingSession.swift

The writing page's text while it's open, and getting it saved (see
"Saving and rescue on the writing page").

- `Status`: saved, unsaved (typed since the last save), saving, or failed
  with a reason.
- `Outcome`: how leaving went: saved, rescued to a file, or copied to the
  clipboard.
- `Store`: where the text goes: `save` (returns the word count), `rescue`
  (returns the file) and `count` (counts words when a save fails).
- `text` and the other private state are not observed, so views don't
  redraw on every keystroke.
- `update`, `save`, `finish`: autosave, save now, and the last save. If
  someone types during a save, the status stays unsaved. A failed save's
  word count is only kept if no newer text has been counted since.
- `statusText`: "Saved", "Saving…" or "Not saved: …".
- `Wording.notSaved`, `Wording.rescue`: the rescue alert's title and text.

## apple/BookshelfKit/Tests/BookshelfKitTests/BuildChannelTests.swift

Only a release build may open the real journal: any missing, empty or
mistyped channel value is a preview. `swift test` runs without the app's
Info.plist, so it is a preview too.

## apple/BookshelfKit/Tests/BookshelfKitTests/DemoJournalTests.swift

The demo journal fills every shelf offline (two on Reading, five on
Finished across two years, two on Eventually), with no covers downloaded,
Markdown summaries, and one book with nothing written. Piranesi is
edited by Avery ("Edited by you", its publisher) and Dune by Avery and
Sam ("Multiple editors"; its history and comparison name each), and
Moby-Dick, from Inventaire, has the Wikipedia credit. Removing and restoring round-trips. Its search
results have made-up PNG covers (two without) and save offline, keeping
their source. Its comparison ticks only the gaps, and applying it saves.
Its search keeps to the sources asked, in the core's order, and skips
HathiTrust without an ISBN.

## apple/BookshelfKit/Tests/BookshelfKitTests/JournalWorkerTests.swift

The journal as the Mac app uses it, end to end, without the network
(books come from search results with a description and no cover URL):
making a profile, adding a book, writing (CRLF becomes LF), the shelf
line and excerpt (a heading line is skipped), dates and the refusal to
finish before starting, remove and restore, read again, backups (one a
day), export, settings, profile edits, date parsing, UTF-16 offsets and
the core's pure helpers. Also: editing a book records only the details
that changed, and who did it, as each profile sees it ("Edited by you"
for Avery, "Edited by Avery" for Sam); a page count that isn't a number
is refused; a book added by hand isn't counted as edited, needs a
title, and its history says who added it. When two profiles edit a
book it says "Multiple editors" (on the book and its shelf card), the
line names both, and the history lists each change, newest first, as
each profile sees it. The sources to search start as the usual two, are kept in the
core's order and can't be empty, and a cover from a host that isn't a
source's is refused. A search streams to a finished update (offline:
HathiTrust skips a title search), and cancelling the waiting task stops
it.

## apple/BookshelfKit/Tests/BookshelfKitTests/PresentationTests.swift

The Mac app's words, groupings and lookups, without any UI: sections,
the grid's columns and card widths, search across shelves, date formats,
wording, colours, that every menu title is in the core's shortcut table,
and the worker's static helpers. Also: the sources' names, pills and
markers from the core (seven, the usual two first), Add a Book's wording
and `SearchPicture` (nothing found, a source that didn't answer, backups
left), the edited words for you, another profile, a deleted one and
several ("Multiple editors"), the demo's editor for each detail, the
form becoming an edit, and the update ticks (gaps ticked, edits never;
each row's mark; the warning and button for your edit, Sam's, or both
together).

## apple/BookshelfKit/Tests/BookshelfKitTests/WritingSessionTests.swift

Saving the writing page against a fake store: autosave after a pause, save
now, nothing to save, the status line, a failed save still counting words,
the rescue file, the clipboard when the rescue fails too, recovering after
a failure, and typing during a slow save. The fake store uses the default
word counter (the core's), as the app does.

## apple/BookshelfKit/Tests/BookshelfKitTests/WritingTests.swift

The writing page's text engine on an offscreen TextKit 1 text view, built
as the app builds it. Each step is its own undo group, as typing and menu
commands are. It covers styling from the core's spans, heading sizes,
emoji and CRLF offsets, restyling only the edited line, line spacing
around blank lines, styling staying out of undo, colours following the
appearance, synthetic faces, the probe's text, formatting and list keys
as single undo steps, the word at the caret, the Format menu's keys, and
focus mode's sentences.

`testHighlightingTenThousandWordsIsQuick` is a guard, not a benchmark. It
fails if styling a 10,000-word summary in full takes over a second, or if
restyling after one keystroke takes over 10 ms (well within a frame), or
if a keystroke restyles more than its line.

## apple/BookshelfUITests/ScreenshotTests.swift

Drives the app like a person would, on a journal of its own, and keeps
screenshots of every main screen in light and dark, so the Mac UI can be
reviewed from CI without a Mac. Nothing goes online: the demo journal's
books need no network, and Add a Book shows made-up results.

- `firstRun`: the welcome page and a new profile's empty shelf.
- `tour`: the shelves, the grid, a book page, the reader, the writer,
  shelf search (including no matches and Esc), Add a Book with its
  made-up covers, every Settings tab (Settings reopens on the last tab
  used, so the test clicks Profile first), Help, removing a book and
  undoing it, the profiles, Sam's one-book shelf (a note records Dune's
  card frame: it should be only as tall as it needs, not as tall as
  Avery's tallest), and About (last, because closing the panel ends the
  test; the whole screen is kept, so the Dock's icon shows too). Edit › Undo is found by its
  action, `undo:`, because AppKit retitles it as the menu opens and the
  accessibility tree keeps the plain title.
- `sourcesAndEdits` (light and dark): Add a Book's Advanced panel with
  the Library of Congress ticked, so a backup's result shows; "Use the
  usual two"; a search that finds nothing and offers the backups; the
  by-hand form (Esc goes back to the search, Esc again closes the sheet).
  Then Piranesi: the card's label says "Edited by you", the book page
  shows the edited pill, and the ⋯ menu's Edit Details and Update from a
  Source sheets. Ticking the edited publisher must show the warning and
  turn the button into "Replace my edit…". Then Dune: its card and pill
  say "Multiple editors", and the pill opens the Edit History sheet. Esc
  on that sheet closes it and leaves the book page open.
- `checkGrid`, `narrowWindow`: in a wide window, three cards fill a row
  and a short row is centred; in a narrow one (588 pt for the grid), two
  to a row with the last centred. Same widths, 16 pt gaps.
- `testAccessibilityAudit`: runs Xcode's accessibility audit on each main
  screen, collects every issue, and fails once at the end so one run
  reports them all. It checks that every toolbar control has a name and
  that the tabs say which shelf is selected. Before each audit it waits
  two seconds, so pages finish fading in (the contrast check samples
  pixels). The audit misreads the
  contrast of small text, so some text is measured from the screenshot's
  pixels instead (`checkContrast`, which needs 4.5:1).
- `allowed`: issues that aren't ours to fix, each with a reason. The Touch
  Bar's emoji button and placeholder. Small text the audit misreads
  (reading date labels, book facts, the status line, the profiles lede),
  which is measured instead. Book cards, whose verdict swings with the
  cover; their colours are checked separately, and the accent text is
  4.5:1 for every accent (the core's theme tests). "Nearly passed" near
  misses. SwiftUI's Menu, which opens with a different action and doesn't
  expose its label the usual way. SwiftUI's unnamed layout containers.
  And, only while typing in the search field, a parent/child issue with
  no element, taken to be AppKit's field editor.
- `testTheReaderFollowsTheTextSize`: macOS has no Dynamic Type; people
  pick the size in Settings › Writing › Text size, and the reader follows
  at once.

## apple/BookshelfUITests/UITestSupport.swift

Helpers shared by the UI tests.

- `Look`, `Journal`: light or dark; fresh or demo journal.
- `launch`: starts the app with a test journal, look and window size. If
  no window appears, it notes this and opens the window from the Window
  menu (tests run preview builds, so the item is "Bookshelf Preview"). It
  keeps a screenshot just after launch if the test fails.
- `entry`: a book's card by title. `keep`, `keepScreen`, `note`: keep a
  window screenshot, a full-screen screenshot (for menus and full
  screen), or a text note.
- `measuredContrast`: the contrast of an element's text, from a
  screenshot. The background is its commonest colour; the text is the
  pixel that differs most from it. Anti-aliasing only ever lightens
  strokes, so this is the least contrast the text has. Uses the WCAG 2
  formulas.
- `waitFor`: polls an element's value or label until a test passes.

## apple/BookshelfUITests/WriterTests.swift

The writing page, driven like a person would.

- `writerTour`: screenshots in light and dark: Markdown, focus mode, the
  View menu, full screen (the toolbar must slide away, and Esc must come
  back; the pointer is parked mid-page, away from the top edge where the
  toolbar would slide back), the Format menu, Edit › Find and the find bar, and an empty page
  with its prompts. It measures the status line's contrast, and checks
  that focus mode's dimming is only drawn: VoiceOver still has every word.
- `testTypingIsHighlightedAndFormattingUndoesInOneStep`: typed Markdown
  is highlighted; ⌘B takes the word at the caret and ⌘Z undoes it in one
  step; the Format menu and toolbar format lines; ⌘K makes a link.
- `testListKeysAndTheRoomAroundTheCaret`: lists continue with Return, nest
  with Tab and un-nest with Shift-Tab, each undone by one ⌘Z; Return on an
  empty item ends the list. After an undo, the restored text is selected,
  so the test moves to the end of the line before typing. Then, writing
  on and on, at least two lines stay clear below the caret, and above it
  when going back up.
- `testAutosaveKeepsTheTextAcrossLeavingAndComingBack`: autosave, ⌘S,
  the shelf excerpt, and the text still there on return.
- `testWhenSavingFailsTheTextIsRescued`: the status line says "Not saved"
  and keeps counting words. Leaving and quitting both show the rescue
  alert, which mentions the recovery folder but not the sandbox path, and
  has Show in Finder (not clicked, since the Finder would take over the
  screen). Keep Open stays; Close Anyway leaves.
- `testWhenTheRecoveryCopyFailsTooTheTextIsOnTheClipboard`.
- `alertButton`: a button on the rescue alert's sheet. The Touch Bar has
  copies of alert buttons that can't be clicked, so the test looks only
  in sheets.

## apple/icon/AppIcon.svg

The Mac app icon: the Linux icon (`packaging/com.bookshelf.Bookshelf.svg`)
on Apple's icon grid. The body is a continuous-corner rounded rectangle,
824 × 824 at (100, 100) with a 185.4 corner radius, over a soft shadow,
with a light sheen and a thin edge. The book on top is drawn on the Linux
icon's 128 grid and scaled up: its shadow, the page, the spine, four
written lines and a bookmark ribbon. `make-icons.sh` renders it.

## apple/project.yml

The XcodeGen spec. `xcodegen generate` (run in `apple/`) makes
`Bookshelf.xcodeproj`, which isn't committed.

- Settings: macOS 14 or newer, the version (`MARKETING_VERSION`, which
  About shows), and the channel (see "Build channels"). Signing is
  ad hoc: there's no Developer ID for now, so Gatekeeper asks once before
  opening the app. The hardened runtime is on.
- The app target bundles the typefaces (SIL Open Font License) flat into
  `Resources/Fonts`, where `ATSApplicationFontsPath` registers them for
  this app only, with each licence beside them.
- Entitlements: the sandbox, outgoing network, read-write access to
  folders the user picks, and app-scoped bookmarks (to remember the backup
  folder across launches).
- Previews get their own bundle ID, and so their own sandbox container,
  so they never touch a real journal.
- The app icon comes from `Bookshelf/Assets.xcassets`, made from
  `icon/AppIcon.svg` by `make-icons.sh`.
- The UI test target, and the scheme that runs it.

## apple/scripts/build-dmg.sh

Builds `Bookshelf.app` (Release, universal for Apple silicon and Intel),
checks it, and packs it into a disk image to drag into Applications.

- `build-dmg.sh Stable` makes `apple/build/Bookshelf-<version>.dmg`, the
  release. `build-dmg.sh Preview` (the default) makes
  `Bookshelf-Preview-<version>.dmg`, which has its own bundle ID and
  journal, so trying it never touches real books.
- It needs the xcframework (`build-xcframework.sh`) and the Xcode project
  (`xcodegen generate` in `apple/`) first. The built app stays in
  `build/dd-<channel>`.
- The app is ad-hoc signed with its sandbox entitlements, not with a
  Developer ID, so Gatekeeper asks once before opening it. `MANUAL.md`
  tells people how to get past that.
- Checks: the channel and bundle ID in Info.plist; the version is
  `project.yml`'s `MARKETING_VERSION` (not XcodeGen's default 1.0); the
  binary is universal; all eight fonts and both licences are there; the
  icon is there; the app is ad-hoc signed (Apple silicon runs nothing
  unsigned), sealed and sandboxed. It reads entitlements with PlistBuddy
  rather than plutil, because plutil's key paths split on the dots in the
  key's name.
- The disk image holds the app (named for its channel, so a preview can
  sit beside the release in Applications) and a link to Applications.

## apple/scripts/build-xcframework.sh

Builds the Rust core for Apple silicon and Intel, joins them into one
static library and wraps it with the generated header and module map in
`apple/BookshelfKit/Frameworks/bookshelf_ffiFFI.xcframework`. macOS only
(it needs `lipo` and `xcodebuild`). Symbols are left in the static
library; Xcode strips the final app.

## apple/scripts/make-icons.sh

Renders `apple/icon/AppIcon.svg` into every size the asset catalog wants
(16, 32, 128, 256 and 512 points, at 1x and 2x), and writes the catalog's
JSON files. The PNGs are committed, so builds don't need this; run it after
changing the SVG. It needs `rsvg-convert` (`brew install librsvg`, or
`apt install librsvg2-bin`) or Inkscape. Inkscape
gets absolute paths, because a sandboxed (snap) Inkscape resolves relative
ones elsewhere. If `oxipng` is installed, the PNGs are made smaller
without losing anything.
