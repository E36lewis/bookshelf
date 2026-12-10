using System.Diagnostics;
using System.Runtime.InteropServices;
using Bookshelf.Core.Editing;
using Bookshelf.Ffi;
using Bookshelf.Writing;
using DispatcherQueuePriority = Microsoft.UI.Dispatching.DispatcherQueuePriority;
using Microsoft.UI.Input;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;
using Windows.UI.Core;
using Windows.UI.ViewManagement;

namespace Bookshelf;

public sealed class WritingBox
{
    private readonly RichEditBox _box;
    private readonly UndoHistory _history = new();
    private readonly Typewriter _typewriter;
    private readonly UISettings _system = new();
    private WritingColors _colors;
    private WriterSpacing? _spacing;
    private string _text = "";
    private (int Start, int End) _selection;
    private (int Start, int End) _bright;
    private readonly PendingLines _pending = new();
    private bool _applying;
    private bool _caretUpdateQueued;
    private bool _backgroundQueued;
    private bool _endsWithOwnBreak;
    private (float Above, float Below) _room;
    private bool _composing;
    private bool _byKeyboard;

    private const double CaretRoomLines = 3;

    private const int LinesNow = 60;

    private const int LinesPerChunk = 8;
    private const double ChunkMs = 12;

    public bool Highlight { get; set; } = true;

    public float TextSize { get; set; } = 14;

    public string Text => _text;

    public bool IsFocusMode { get; private set; }

    public EditTimings Timings { get; } = new();

    public event Action? Timed;

    public bool LogTimings
    {
        get => _logTimings;
        set => _logTimings = _typewriter.LogScrolls = value;
    }

    private bool _logTimings;
    private int _editCount;
    private bool _sampling;

    public event Action? Edited;

    public WritingBox(RichEditBox box)
    {
        _box = box;
        _box.Document.UndoLimit = 0;
        _colors = WritingColors.For(box);
        _typewriter = new Typewriter(box);
        _box.TextChanged += (_, _) => OnTextChanged();
        _box.SelectionChanged += (_, _) =>
        {
            if (_applying) return;
            _selection = CurrentSelection();
            QueueCaretUpdate();
        };
        _box.PreviewKeyDown += OnPreviewKeyDown;
        _box.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => _byKeyboard = false), handledEventsToo: true);
        _box.TextCompositionStarted += (_, _) => _composing = true;
        _box.TextCompositionEnded += (_, _) => _composing = false;
        _box.Paste += OnPaste;
        _box.ActualThemeChanged += (_, _) => Recolor();
        _box.Loaded += (_, _) => RestyleAll();
        _system.ColorValuesChanged += OnSystemColorsChanged;
        _box.Unloaded += (_, _) => _system.ColorValuesChanged -= OnSystemColorsChanged;
    }

    public void SetText(string text)
    {
        var clock = Stopwatch.StartNew();
        var plain = text.Replace("\r\n", "\r").Replace('\n', '\r');
        _applying = true;
        _box.Document.SetText(TextSetOptions.None, plain);
        _applying = false;
        _box.Document.GetText(TextGetOptions.None, out var raw);
        _endsWithOwnBreak = raw.Length == plain.Length + 1 && raw[^1] == '\r' && raw.StartsWith(plain, StringComparison.Ordinal);
        _text = Read();
        _history.Clear();
        _pending.Clear();
        _selection = CurrentSelection();
        var loaded = clock.Elapsed.TotalMilliseconds;
        ApplySpacing();
        if (_box.IsLoaded) RestyleAll();
        if (LogTimings)
        {
            StartupLog.Step($"Writer: opened {_text.Length:N0} characters in {clock.Elapsed.TotalMilliseconds:F0} ms " +
                $"(the text {loaded:F0}, spacing{(_box.IsLoaded ? " and highlighting" : "")} {clock.Elapsed.TotalMilliseconds - loaded:F0})");
        }
    }

    public void CatchUp() => OnTextChanged();

    public void SetRoom(double above, double below)
    {
        var room = ((float)(above * PointsPerPixel), (float)(below * PointsPerPixel));
        if (room == _room) return;
        _room = room;
        _applying = true;
        try
        {
            ApplyRoom();
        }
        finally
        {
            _applying = false;
        }
    }

    private const double PointsPerPixel = 72.0 / 96.0;

    private void ApplyRoom()
    {
        var doc = _box.Document;
        doc.GetRange(0, 0).ParagraphFormat.SpaceBefore = _room.Above;
        doc.GetRange(_text.Length, _text.Length).ParagraphFormat.SpaceAfter = Math.Max(SpaceAfter, _room.Below);
    }

    private float SpaceAfter => (float)(_spacing?.SpaceAfterPoints ?? 0);

    public void SetSpacing(WriterSpacing spacing)
    {
        _spacing = spacing;
        ApplySpacing();
    }

    public void RestyleAll()
    {
        var clock = Stopwatch.StartNew();
        _pending.Clear();
        var lines = RestyleSoon(0, _text.Length);
        Note(clock, lines);
    }

    public bool Format(FormatAction action)
    {
        CatchUp();
        var clock = Stopwatch.StartNew();
        var (start, end) = CurrentSelection();
        if (FormatCommands.Apply(_text, start, end, action) is not { } result) return false;
        var before = new EditorState(_text, start, end);
        var oldBright = _bright;
        var change = Replace(result.Change, result.Inserted, result.Text);
        _history.RecordStep(before);
        Select(result.SelectionStart, result.SelectionEnd);
        var lines = RestyleEdit(change, oldBright);
        Note(clock, lines);
        Edited?.Invoke();
        QueueCaretUpdate();
        return true;
    }

    public bool PressListKey(ListKey key)
    {
        if (_composing) return false;
        _byKeyboard = true;
        CatchUp();
        var clock = Stopwatch.StartNew();
        var (start, end) = CurrentSelection();
        if (ListKeys.Apply(_text, start, end, key) is not { } result) return false;
        if (ListKeys.ChangesNothing(result)) return true;
        var before = new EditorState(_text, start, end);
        var oldBright = _bright;
        var change = Replace(result.Change, result.Inserted, result.Text);
        _history.RecordStep(before);
        Select(result.SelectionStart, result.SelectionEnd);
        var lines = RestyleEdit(change, oldBright);
        Note(clock, lines);
        Edited?.Invoke();
        QueueCaretUpdate();
        return true;
    }

    public bool PressLineBreak()
    {
        if (_composing) return false;
        _byKeyboard = true;
        CatchUp();
        var clock = Stopwatch.StartNew();
        var (start, end) = CurrentSelection();
        var before = new EditorState(_text, start, end);
        var oldBright = _bright;
        var expected = _text[..start] + "\n" + _text[end..];
        var change = Replace(new TextChange(start, end, start + 1), "\n", expected);
        _history.RecordStep(before);
        Select(start + 1, start + 1);
        var lines = RestyleEdit(change, oldBright);
        Note(clock, lines);
        Edited?.Invoke();
        QueueCaretUpdate();
        return true;
    }

    public void SetFocusMode(bool on)
    {
        if (on == IsFocusMode) return;
        IsFocusMode = on;
        if (!on)
        {
            RestyleAll();
            return;
        }
        CatchUp();
        _bright = SentenceBounds.Around(_text, CurrentSelection().Start);
        var doc = _box.Document;
        _applying = true;
        doc.BatchDisplayUpdates();
        try
        {
            doc.GetRange(0, _text.Length).CharacterFormat.ForegroundColor = _colors.Dim;
        }
        finally
        {
            doc.ApplyDisplayUpdates();
            _applying = false;
        }
        Restyle(_bright.Start, _bright.End);
        QueueCaretUpdate();
        _restyled = true;
    }

    private string Read()
    {
        _box.Document.GetText(TextGetOptions.None, out var raw);
        if (_endsWithOwnBreak && raw.Length > 0 && raw[^1] == '\r') raw = raw[..^1];
        return raw.Replace('\r', '\n').Replace('\v', '\n');
    }

    private (int Start, int End) CurrentSelection()
    {
        var s = _box.Document.Selection;
        return (s.StartPosition, s.EndPosition);
    }

    private void Select(int start, int end)
    {
        _box.Document.Selection.SetRange(start, end);
        _selection = (start, end);
    }

    private void OnTextChanged()
    {
        if (_applying) return;
        var clock = Stopwatch.StartNew();
        var now = Read();
        if (now == _text) return;

        var change = TextDiff.Between(_text, now);
        var compared = clock.Elapsed.TotalMilliseconds;
        var inserted = now.Substring(change.Start, change.NewEnd - change.Start);
        _history.Record(new EditorState(_text, _selection.Start, _selection.End), inserted, DateTime.UtcNow);
        _text = now;
        _pending.Shift(change, _text.Length);
        var oldBright = _bright;
        _selection = CurrentSelection();
        _sampling = LogTimings && ++_editCount % 10 == 0;
        var lines = RestyleEdit(change, oldBright);
        if (_sampling)
        {
            StartupLog.Step($"Writer: an edit in {_text.Length:N0} characters took {clock.Elapsed.TotalMilliseconds:F1} ms, " +
                $"{compared:F1} of them reading the text and finding the change");
            _sampling = false;
        }
        Note(clock, lines);
        Edited?.Invoke();
        QueueCaretUpdate();
    }

    private void OnPreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        _byKeyboard = true;
        if (!IsDown(VirtualKey.Control) || IsDown(VirtualKey.Menu)) return;
        var shift = IsDown(VirtualKey.Shift);
        if (e.Key == VirtualKey.Z && !shift)
        {
            e.Handled = true;
            CatchUp();
            Apply(_history.Undo(Snapshot()));
        }
        else if (e.Key == VirtualKey.Y || (e.Key == VirtualKey.Z && shift))
        {
            e.Handled = true;
            CatchUp();
            Apply(_history.Redo(Snapshot()));
        }
    }

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    private EditorState Snapshot() => new(_text, _selection.Start, _selection.End);

    private void Apply(EditorState? target)
    {
        if (target is null) return;
        var clock = Stopwatch.StartNew();
        var diff = TextDiff.Between(_text, target.Text);
        var oldBright = _bright;
        var change = Replace(diff, target.Text.Substring(diff.Start, diff.NewEnd - diff.Start), target.Text);
        Select(target.SelectionStart, target.SelectionEnd);
        var lines = RestyleEdit(change, oldBright);
        Note(clock, lines);
        Edited?.Invoke();
        QueueCaretUpdate();
    }

    private TextChange Replace(TextChange change, string inserted, string expected)
    {
        var oldLength = _text.Length;
        _applying = true;
        try
        {
            _box.Document.GetRange(change.Start, change.OldEnd).SetText(TextSetOptions.None, inserted.Replace('\n', '\r'));
        }
        finally
        {
            _applying = false;
        }
        _text = Read();
        if (_text == expected)
        {
            _pending.Shift(change, _text.Length);
            return change;
        }

        _applying = true;
        try
        {
            _box.Document.SetText(TextSetOptions.None, expected.Replace('\n', '\r'));
        }
        finally
        {
            _applying = false;
        }
        _text = Read();
        _pending.Clear();
        ApplySpacing();
        return new TextChange(0, oldLength, _text.Length);
    }

    private async void OnPaste(object sender, TextControlPasteEventArgs e)
    {
        e.Handled = true;
        string? plain = null;
        for (var attempt = 0; attempt < 6 && string.IsNullOrEmpty(plain); attempt++)
        {
            if (attempt > 0) await Task.Delay(200);
            try
            {
                var content = Clipboard.GetContent();
                if (content.Contains(StandardDataFormats.Text)) plain = await content.GetTextAsync();
            }
            catch (Exception ex) when (ex is COMException or UnauthorizedAccessException)
            {
                if (LogTimings) StartupLog.Step($"Writer: the clipboard can't be read yet: {ex.GetType().Name}");
            }
        }
        if (string.IsNullOrEmpty(plain))
        {
            if (LogTimings) StartupLog.Step("Writer: a paste found no text on the clipboard");
            return;
        }
        var selection = _box.Document.Selection;
        selection.SetText(TextSetOptions.None, plain.Replace("\r\n", "\r").Replace('\n', '\r'));
        selection.Collapse(false);
    }

    private void QueueCaretUpdate()
    {
        if (_caretUpdateQueued || !(IsFocusMode || _byKeyboard)) return;
        _caretUpdateQueued = true;
        _box.DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () =>
        {
            _caretUpdateQueued = false;
            if (!IsFocusMode)
            {
                var (start, end) = CurrentSelection();
                if (_byKeyboard && start == end) _typewriter.KeepClear(CaretRoomLines, _spacing?.LinePitch ?? 0);
                return;
            }
            CatchUp();
            var next = SentenceBounds.Around(_text, CurrentSelection().Start);
            if (next != _bright)
            {
                var old = _bright;
                _bright = next;
                RestyleBoth(old, next);
                _restyled = true;
            }
            _typewriter.CenterCaret();
        });
    }

    private int RestyleEdit(TextChange change, (int Start, int End) oldBright)
    {
        if (change.Start > 0 && _text[change.Start - 1] == '\n') change = change with { Start = change.Start - 1 };
        if (!IsFocusMode) return RestyleSoon(change.Start, change.NewEnd);
        _bright = SentenceBounds.Around(_text, _selection.Start);
        var edited = (Math.Min(change.Start, _bright.Start), Math.Max(change.NewEnd, _bright.End));
        return RestyleBoth(TextDiff.Moved(oldBright, change), edited);
    }

    private int RestyleBoth((int Start, int End) a, (int Start, int End) b)
    {
        var la = TextDiff.WholeLines(_text, a.Start, a.End);
        var lb = TextDiff.WholeLines(_text, b.Start, b.End);
        if (la.End < lb.Start || lb.End < la.Start) return RestyleSoon(la.Start, la.End) + RestyleSoon(lb.Start, lb.End);
        return RestyleSoon(Math.Min(la.Start, lb.Start), Math.Max(la.End, lb.End));
    }

    private int RestyleSoon(int start, int end)
    {
        var (from, to) = TextDiff.WholeLines(_text, start, end);
        if (PendingLines.LineCount(_text, from, to) <= 3 * LinesNow) return Restyle(from, to);
        _applying = true;
        try
        {
            var paragraphs = _box.Document.GetRange(from, to + 1).ParagraphFormat;
            paragraphs.SpaceBefore = 0;
            paragraphs.SpaceAfter = SpaceAfter;
            if (from == 0 || to >= _text.Length) ApplyRoom();
        }
        finally
        {
            _applying = false;
        }
        var caret = Math.Clamp(_selection.Start, from, to);
        var (nearFrom, nearTo) = PendingLines.Around(_text, caret, LinesNow);
        nearFrom = Math.Max(nearFrom, from);
        nearTo = Math.Min(nearTo, to);
        var lines = Restyle(nearFrom, nearTo);
        _pending.Add(from, nearFrom);
        _pending.Add(nearTo + 1, to);
        Timings.AddBackground(0, restart: true);
        QueueBackground();
        return lines;
    }

    private void QueueBackground()
    {
        if (_backgroundQueued || _pending.IsEmpty) return;
        _backgroundQueued = true;
        _box.DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, RestyleWhileIdle);
    }

    private void RestyleWhileIdle()
    {
        _backgroundQueued = false;
        CatchUp();
        var clock = Stopwatch.StartNew();
        while (clock.Elapsed.TotalMilliseconds < ChunkMs && _pending.Take(_text, LinesPerChunk) is { } lines)
        {
            Restyle(lines.Start, lines.End);
        }
        Timings.AddBackground(clock.Elapsed.TotalMilliseconds);
        if (_pending.IsEmpty)
        {
            if (LogTimings) StartupLog.Step($"Writer: highlighting the rest took {Timings.Background:F0} ms while idle");
            Timed?.Invoke();
        }
        QueueBackground();
    }

    private void OnSystemColorsChanged(UISettings sender, object args) =>
        _box.DispatcherQueue.TryEnqueue(Recolor);

    private void Recolor()
    {
        _colors = WritingColors.For(_box);
        RestyleAll();
    }

    private void ApplySpacing()
    {
        if (_spacing is not { } spacing) return;
        var doc = _box.Document;
        var lineSpacing = (float)spacing.RowPoints;
        var after = (float)spacing.SpaceAfterPoints;
        var defaults = doc.GetDefaultParagraphFormat();
        defaults.SetLineSpacing(LineSpacingRule.AtLeast, lineSpacing);
        defaults.SpaceBefore = 0;
        defaults.SpaceAfter = after;
        doc.SetDefaultParagraphFormat(defaults);
        _applying = true;
        try
        {
            var all = doc.GetRange(0, _text.Length + 1).ParagraphFormat;
            all.SetLineSpacing(LineSpacingRule.AtLeast, lineSpacing);
            all.SpaceBefore = 0;
            all.SpaceAfter = after;
            ApplyRoom();
        }
        finally
        {
            _applying = false;
        }
    }

    private int Restyle(int start, int end)
    {
        var (from, to) = TextDiff.WholeLines(_text, start, end);
        var doc = _box.Document;
        var c = _colors;
        var clock = LogTimings ? Stopwatch.StartNew() : null;
        double resetAt = 0, spansAt = 0, marksAt = 0;
        var spanCount = 0;
        _applying = true;
        doc.BatchDisplayUpdates();
        try
        {
            var all = doc.GetRange(from, to + 1).CharacterFormat;
            all.Bold = FormatEffect.Off;
            all.Italic = FormatEffect.Off;
            all.Strikethrough = FormatEffect.Off;
            all.Size = TextSize;
            all.ForegroundColor = c.Ink;
            all.BackgroundColor = c.Background;
            var paragraphs = doc.GetRange(from, to + 1).ParagraphFormat;
            paragraphs.SpaceBefore = 0;
            paragraphs.SpaceAfter = SpaceAfter;
            if (from == 0 || to >= _text.Length) ApplyRoom();
            resetAt = clock?.Elapsed.TotalMilliseconds ?? 0;

            if (Highlight && to > from)
            {
                var spans = BookshelfFfiMethods.MarkdownSpans(_text.Substring(from, to - from));
                spansAt = clock?.Elapsed.TotalMilliseconds ?? 0;
                spanCount = spans.Length;
                foreach (var span in spans.Where(s => s.Kind != StyleKind.Syntax).Concat(spans.Where(s => s.Kind == StyleKind.Syntax)))
                {
                    var f = doc.GetRange(from + (int)span.Start, from + (int)span.End).CharacterFormat;
                    switch (span.Kind)
                    {
                        case StyleKind.Heading:
                            var level = HeadingSizes.Level(_text, from + (int)span.Start, from + (int)span.End);
                            f.Bold = FormatEffect.On;
                            f.Size = TextSize * HeadingSizes.Scale(level);
                            break;
                        case StyleKind.Bold: f.Bold = FormatEffect.On; break;
                        case StyleKind.Italic: f.Italic = FormatEffect.On; break;
                        case StyleKind.Quote: f.Italic = FormatEffect.On; f.ForegroundColor = c.Quote; break;
                        case StyleKind.Code: f.BackgroundColor = c.CodeBackground; break;
                        case StyleKind.Strike: f.Strikethrough = FormatEffect.On; break;
                        case StyleKind.Syntax: f.ForegroundColor = c.Syntax; break;
                    }
                }
            }
            else
            {
                spansAt = resetAt;
            }

            marksAt = clock?.Elapsed.TotalMilliseconds ?? 0;
            if (IsFocusMode)
            {
                var brightStart = Math.Clamp(_bright.Start, from, to);
                var brightEnd = Math.Clamp(_bright.End, brightStart, to);
                if (from < brightStart) doc.GetRange(from, brightStart).CharacterFormat.ForegroundColor = c.Dim;
                if (brightEnd < to) doc.GetRange(brightEnd, to).CharacterFormat.ForegroundColor = c.Dim;
            }
        }
        finally
        {
            doc.ApplyDisplayUpdates();
            _applying = false;
        }
        var lineCount = PendingLines.LineCount(_text, from, to);
        if (clock is not null && (lineCount > LinesPerChunk || _sampling))
        {
            StartupLog.Step(
                $"Writer: restyled {lineCount} lines ({spanCount} spans) in {clock.Elapsed.TotalMilliseconds:F1} ms: " +
                $"reset {resetAt:F1}, spans {spansAt - resetAt:F1}, marks {marksAt - spansAt:F1}, display {clock.Elapsed.TotalMilliseconds - marksAt:F1}");
        }
        return lineCount;
    }

    private void Note(Stopwatch clock, int lines)
    {
        Timings.Add(clock.Elapsed.TotalMilliseconds, lines, _text.Length);
        Timed?.Invoke();
        _restyled = true;
    }

    public event Action<string>? Looked;

    private string _lastLook = "";
    private bool _restyled;

    public void ProbeLook()
    {
        var timer = _box.DispatcherQueue.CreateTimer();
        timer.Interval = TimeSpan.FromMilliseconds(300);
        timer.Tick += (_, _) =>
        {
            if (_text.Length > ProbedLength || _caretUpdateQueued || _backgroundQueued || Read() != _text) return;
            var look = DescribeLook();
            if (look == _lastLook) return;
            var style = look.Split(" roomAbove=")[0];
            if (style != _lastLook.Split(" roomAbove=")[0])
            {
                StartupLog.Step(_restyled || _lastLook.Length == 0
                    ? $"Writer look: {style}"
                    : $"Writer look changed without a restyle of ours: {style} (was {_lastLook.Split(" roomAbove=")[0]})");
                _restyled = false;
            }
            _lastLook = look;
            Looked?.Invoke(look);
        };
        timer.Start();
        _box.Unloaded += (_, _) => timer.Stop();
    }

    private const int ProbedLength = 5000;

    public string DescribeLook()
    {
        if (_text.Length > ProbedLength) return $"long text ({_text.Length:N0} characters), not probed";
        var doc = _box.Document;
        var caret = CurrentSelection().Start;
        var bright = IsFocusMode ? SentenceBounds.Around(_text, caret) : (Start: -1, End: -1);
        int dimmed = 0, dimInBright = 0, litOutside = 0;
        var pos = 0;
        while (pos < _text.Length)
        {
            var run = doc.GetRange(pos, pos);
            run.MoveEnd(TextRangeUnit.CharacterFormat, 1);
            var end = Math.Clamp(run.EndPosition, pos + 1, _text.Length);
            var isDim = run.CharacterFormat.ForegroundColor == _colors.Dim;
            for (var i = pos; i < end; i++)
            {
                if (_text[i] == '\n') continue;
                var inBright = i >= bright.Start && i < bright.End;
                if (isDim) dimmed++;
                if (isDim && inBright) dimInBright++;
                if (!isDim && IsFocusMode && !inBright) litOutside++;
            }
            pos = end;
        }
        var sizes = new SortedDictionary<int, float>();
        for (var start = 0; start < _text.Length;)
        {
            var lineEnd = _text.IndexOf('\n', start);
            if (lineEnd < 0) lineEnd = _text.Length;
            var level = 0;
            var i = start;
            while (i < lineEnd && _text[i] == '#') { level++; i++; }
            if (level > 0 && (i >= lineEnd || _text[i] != ' ')) level = 0;
            while (i < lineEnd && _text[i] is '#' or ' ') i++;
            if (i < lineEnd && !sizes.ContainsKey(level)) sizes[level] = doc.GetRange(i, i + 1).CharacterFormat.Size;
            start = lineEnd + 1;
        }
        var focus = IsFocusMode
            ? $"focus=on bright={bright.Start}-{bright.End} dimInBright={dimInBright} litOutside={litOutside}"
            : "focus=off";
        var sized = string.Join(" ", sizes.Select(s =>
            (s.Key == 0 ? "body" : $"h{s.Key}") + "=" + s.Value.ToString("F1", System.Globalization.CultureInfo.InvariantCulture)));
        var inv = System.Globalization.CultureInfo.InvariantCulture;
        var room = _typewriter.Room(_spacing?.LinePitch ?? 0) is { } r
            ? $" roomAbove={r.Above.ToString("F1", inv)} roomBelow={r.Below.ToString("F1", inv)}"
            : "";
        return $"{focus} dimmed={dimmed} sizes {sized}{room}";
    }
}
