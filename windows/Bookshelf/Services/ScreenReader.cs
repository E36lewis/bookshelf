using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace Bookshelf.Services;

internal static class ScreenReader
{
    public static void LiveRegionChanged(UIElement element) =>
        FrameworkElementAutomationPeer.CreatePeerForElement(element)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);

    public static void Open(InfoBar bar)
    {
        bar.IsOpen = false;
        FrameworkElementAutomationPeer.CreatePeerForElement(bar);
        bar.IsOpen = true;
    }
}
