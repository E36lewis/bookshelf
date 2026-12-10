namespace Bookshelf.Core.Editing;

public sealed record EditorState(string Text, int SelectionStart, int SelectionEnd);

public sealed class UndoHistory
{
    private readonly LinkedList<EditorState> _undo = new();
    private readonly Stack<EditorState> _redo = new();
    private DateTime _lastEdit = DateTime.MinValue;

    public static readonly TimeSpan Pause = TimeSpan.FromSeconds(1);
    public const int Limit = 200;

    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;

    public void Record(EditorState before, string inserted, DateTime now)
    {
        var newStep = _undo.Count == 0
            || now - _lastEdit >= Pause
            || inserted.Contains('\n')
            || inserted.Length > 1;
        if (newStep)
        {
            _undo.AddLast(before);
            if (_undo.Count > Limit) _undo.RemoveFirst();
        }
        _redo.Clear();
        _lastEdit = now;
    }

    public void RecordStep(EditorState before)
    {
        _undo.AddLast(before);
        if (_undo.Count > Limit) _undo.RemoveFirst();
        _redo.Clear();
        _lastEdit = DateTime.MinValue;
    }

    public EditorState? Undo(EditorState current)
    {
        if (_undo.Last is not { } last) return null;
        _undo.RemoveLast();
        _redo.Push(current);
        _lastEdit = DateTime.MinValue;
        return last.Value;
    }

    public EditorState? Redo(EditorState current)
    {
        if (_redo.Count == 0) return null;
        _undo.AddLast(current);
        _lastEdit = DateTime.MinValue;
        return _redo.Pop();
    }

    public void Clear()
    {
        _undo.Clear();
        _redo.Clear();
        _lastEdit = DateTime.MinValue;
    }
}
