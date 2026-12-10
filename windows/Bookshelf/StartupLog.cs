using System.Diagnostics;

namespace Bookshelf;

internal static class StartupLog
{
    private static readonly Stopwatch Clock = Stopwatch.StartNew();
    private static readonly object Lock = new();
    private static string? _file;
    private static bool _opened;

    public static void Step(string what)
    {
        lock (Lock)
        {
            try
            {
                if (!_opened)
                {
                    _opened = true;
                    _file = Open();
                }
                if (_file is not null)
                {
                    File.AppendAllText(_file, $"{Clock.ElapsedMilliseconds,6} ms  {what}\r\n");
                }
            }
            catch
            {
            }
        }
    }

    private static string? Open()
    {
        foreach (var folder in new[] { AppFolders.Logs, Path.GetTempPath() })
        {
            try
            {
                Directory.CreateDirectory(folder);
                var file = Path.Combine(folder, "startup.log");
                if (File.Exists(file) && new FileInfo(file).Length > 256 * 1024) File.Delete(file);
                File.AppendAllText(file, $"\r\n=== {DateTime.Now:yyyy-MM-dd HH:mm:ss}\r\n");
                return file;
            }
            catch
            {
            }
        }
        return null;
    }
}
