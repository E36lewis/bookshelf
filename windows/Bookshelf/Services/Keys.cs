using Bookshelf.Core;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using Windows.UI.Core;

namespace Bookshelf.Services;

internal static class Keys
{
    private static readonly List<(VirtualKey Key, VirtualKeyModifiers Modifiers, Action Action)> Global = [];

    public static void Add(UIElement owner, string title, Action action, bool exceptWhileTyping = false)
    {
        foreach (var (key, modifiers) in Combos(title)) Add(owner, key, modifiers, action, exceptWhileTyping);
    }

    public static KeyboardAccelerator Add(
        UIElement owner, VirtualKey key, VirtualKeyModifiers modifiers, Action action, bool exceptWhileTyping = false)
    {
        var accelerator = new KeyboardAccelerator { Key = key, Modifiers = modifiers };
        accelerator.Invoked += (_, args) =>
        {
            if (exceptWhileTyping && IsTyping(owner.XamlRoot)) return;
            if (DialogHost.IsOpen) return;
            args.Handled = true;
            action();
        };
        owner.KeyboardAccelerators.Add(accelerator);
        return accelerator;
    }

    public static void AddGlobal(string title, Action action)
    {
        foreach (var (key, modifiers) in Combos(title)) Global.Add((key, modifiers, action));
    }

    public static void AddGlobal(VirtualKey key, VirtualKeyModifiers modifiers, Action action) =>
        Global.Add((key, modifiers, action));

    public static void Attach(UIElement root) => root.PreviewKeyDown += (_, e) =>
    {
        if (DialogHost.IsOpen) return;
        var modifiers = Modifiers();
        foreach (var (key, mods, action) in Global)
        {
            if (key != e.Key || mods != modifiers) continue;
            e.Handled = true;
            action();
            return;
        }
    };

    public static VirtualKeyModifiers Modifiers()
    {
        var modifiers = VirtualKeyModifiers.None;
        if (IsDown(VirtualKey.Control)) modifiers |= VirtualKeyModifiers.Control;
        if (IsDown(VirtualKey.Shift)) modifiers |= VirtualKeyModifiers.Shift;
        if (IsDown(VirtualKey.Menu)) modifiers |= VirtualKeyModifiers.Menu;
        return modifiers;
    }

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    public static bool Is(string title, VirtualKey key, VirtualKeyModifiers modifiers)
    {
        if (!Looked.TryGetValue(title, out var combos)) Looked[title] = combos = Combos(title);
        return combos.Contains((key, modifiers));
    }

    private static readonly Dictionary<string, List<(VirtualKey Key, VirtualKeyModifiers Modifiers)>> Looked = [];

    private static List<(VirtualKey Key, VirtualKeyModifiers Modifiers)> Combos(string title)
    {
        var combos = new List<(VirtualKey Key, VirtualKeyModifiers Modifiers)>();
        foreach (var combo in ShortcutKeys.FindAll(title))
        {
            if (ShortcutKeys.VirtualKey(combo.Key) is not { } key) continue;
            var modifiers = VirtualKeyModifiers.None;
            if (combo.Control) modifiers |= VirtualKeyModifiers.Control;
            if (combo.Shift || key.ImpliedShift) modifiers |= VirtualKeyModifiers.Shift;
            combos.Add(((VirtualKey)key.Code, modifiers));
        }
        if (combos.Count == 0) StartupLog.Step($"No Windows shortcut for “{title}” in the core's table");
        return combos;
    }

    public static bool IsTyping(XamlRoot? root) =>
        root is not null && FocusManager.GetFocusedElement(root) is TextBox or RichEditBox or PasswordBox;
}
