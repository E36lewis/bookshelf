using System.Text;
using Bookshelf.Ffi;

namespace Bookshelf.Core;

public sealed class CoreLog : Logger
{
    private readonly string _path;
    private readonly long _maxBytes;
    private readonly object _lock = new();

    public CoreLog(string folder, long maxBytes = 512 * 1024)
    {
        Directory.CreateDirectory(folder);
        _path = Path.Combine(folder, "core.log");
        _maxBytes = maxBytes;
    }

    public string FilePath => _path;

    public void Log(LogLevel level, string target, string message)
    {
        var line = $"{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss.fff zzz} {level.ToString().ToUpperInvariant()} {target}: {message}{Environment.NewLine}";
        lock (_lock)
        {
            try
            {
                var info = new FileInfo(_path);
                if (info.Exists && info.Length > _maxBytes)
                {
                    File.Move(_path, _path + ".1", overwrite: true);
                }
                File.AppendAllText(_path, line, Encoding.UTF8);
            }
            catch (IOException)
            {
            }
            catch (UnauthorizedAccessException)
            {
            }
        }
    }

    public static CoreLog Start(string folder)
    {
        var log = new CoreLog(folder);
        BookshelfFfiMethods.SetLogger(log);
        return log;
    }
}
