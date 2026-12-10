using Bookshelf.Core;
using Bookshelf.Ffi;

namespace Bookshelf;

internal static class AppFolders
{
#if BOOKSHELF_STABLE
    public static readonly Channel BuildChannel = Channel.Stable;
#else
    public static readonly Channel BuildChannel = Channel.Preview;
#endif

    public static readonly string AppName = ChannelNames.AppName(BuildChannel);

    public static readonly string AppId = ChannelNames.AppId(BuildChannel);

    public static string Version => typeof(AppFolders).Assembly.GetName().Version?.ToString(3) ?? "unknown";

    public static string Logs => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), AppName, "logs");
}

internal sealed record LaunchOptions
{
    public bool DemoJournal { get; init; }

    public bool DemoEmpty { get; init; }

    public string? DemoProfile { get; init; }

    public string? DemoFolder { get; init; }

    public bool DemoSaveFails { get; init; }

    public static LaunchOptions Parse(IReadOnlyList<string> args)
    {
        var options = new LaunchOptions();
        for (var i = 0; i < args.Count; i++)
        {
            switch (args[i])
            {
                case "--demo-journal":
                    options = options with { DemoJournal = true };
                    break;
                case "--demo-empty":
                    options = options with { DemoJournal = true, DemoEmpty = true };
                    break;
                case "--demo-profile" when i + 1 < args.Count:
                    options = options with { DemoJournal = true, DemoProfile = args[++i] };
                    break;
                case "--demo-journal-in" when i + 1 < args.Count:
                    options = options with { DemoJournal = true, DemoFolder = args[++i] };
                    break;
                case "--demo-save-fails":
                    options = options with { DemoJournal = true, DemoSaveFails = true };
                    break;
            }
        }
        return options;
    }
}
