using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;

namespace Bookshelf;

public partial class App : Application
{
    internal static LaunchOptions Options { get; set; } = new();

    private MainWindow? _window;

    public App()
    {
        UnhandledException += (_, e) => ReportCrash(e.Exception);
        StartupLog.Step("Loading App.xaml");
        InitializeComponent();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        StartupLog.Step("Creating the main window");
        _window = new MainWindow(Options);
        var window = _window;
        SingleInstance.Activated += () => window.DispatcherQueue.TryEnqueue(window.BringToFront);
        StartupLog.Step("Showing the main window");
        _window.Activate();
        StartupLog.Step("Main window shown");
    }

    internal static void ReportCrash(object? error)
    {
        var details = error?.ToString() ?? "unknown error";
        var where = "";
        try
        {
            var dir = AppFolders.Logs;
            Directory.CreateDirectory(dir);
            var log = Path.Combine(dir, "crash.log");
            File.AppendAllText(log, $"--- {DateTime.Now:yyyy-MM-dd HH:mm:ss}\n{details}\n\n");
            where = $"\n\nDetails were saved to:\n{log}";
        }
        catch
        {
        }
        var first = details.Split('\n')[0].Trim();
        StartupLog.Step($"Crashed: {first}");
        MessageBox(IntPtr.Zero, $"Bookshelf hit a problem and has to close.\n\n{first}{where}", "Bookshelf", 0x10);
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int MessageBox(IntPtr owner, string text, string caption, uint type);
}
