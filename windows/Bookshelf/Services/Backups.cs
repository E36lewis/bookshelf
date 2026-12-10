using Bookshelf.Core;
using Bookshelf.Ffi;
using Microsoft.UI.Dispatching;

namespace Bookshelf.Services;

internal static class Backups
{
    private static DispatcherQueueTimer? _timer;

    public static void Start(JournalService journal, DispatcherQueue queue)
    {
        _ = BackUpAsync(journal);
        _timer?.Stop();
        _timer = queue.CreateTimer();
        _timer.Interval = TimeSpan.FromHours(1);
        _timer.IsRepeating = true;
        _timer.Tick += (_, _) => _ = BackUpAsync(journal);
        _timer.Start();
    }

    private static async Task BackUpAsync(JournalService journal)
    {
        try
        {
            if (await journal.BackUpNowAsync() is { } made) StartupLog.Step($"Backup made: {Path.GetFileName(made)}");
        }
        catch (CoreException e)
        {
            StartupLog.Step($"Daily backup failed: {e.UserMessage()}");
        }
    }
}
