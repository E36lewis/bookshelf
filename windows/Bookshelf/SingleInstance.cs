using System.Runtime.InteropServices;
using Microsoft.Windows.AppLifecycle;

namespace Bookshelf;

internal static class SingleInstance
{
    public static event Action? Activated;

    public static bool HandOverToRunningApp()
    {
        AppInstance main;
        try
        {
            main = AppInstance.FindOrRegisterForKey(AppFolders.AppId);
        }
        catch (Exception e)
        {
            StartupLog.Step($"Couldn't check for another Bookshelf: {e.Message}");
            return false;
        }
        if (main.IsCurrent)
        {
            main.Activated += (_, _) => Activated?.Invoke();
            return false;
        }

        StartupLog.Step($"Bookshelf is already open (process {main.ProcessId}): bringing it forward");
        AllowSetForegroundWindow(main.ProcessId);
        var activation = AppInstance.GetCurrent().GetActivatedEventArgs();
        var done = new ManualResetEventSlim();
        _ = Task.Run(async () =>
        {
            try
            {
                await main.RedirectActivationToAsync(activation);
            }
            catch (Exception e)
            {
                StartupLog.Step($"Couldn't hand over: {e.Message}");
            }
            finally
            {
                done.Set();
            }
        });
        done.Wait(TimeSpan.FromSeconds(10));
        return true;
    }

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AllowSetForegroundWindow(uint processId);
}
