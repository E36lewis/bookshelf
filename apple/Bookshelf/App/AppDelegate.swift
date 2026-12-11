import AppKit
import BookshelfKit

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model = AppModel()

    func applicationWillFinishLaunching(_ notification: Notification) {
        Appearance.apply(.system, override: model.options.appearance)
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        Task {
            try? await Task.sleep(for: .milliseconds(500))
            showMainWindowIfNeeded()
        }
        watchFullScreenKey()
    }

    private func watchFullScreenKey() {
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            MainActor.assumeIsolated {
                guard let combo = self?.model.keys[MenuShortcuts.fullScreen], combo.matches(event),
                      let window = event.window ?? NSApp.keyWindow, window.canBecomeMain
                else { return event }
                window.toggleFullScreen(nil)
                return nil
            }
        }
    }

    private func showMainWindowIfNeeded() {
        guard !NSApp.windows.contains(where: { $0.isVisible && $0.canBecomeMain }),
              let menu = NSApp.windowsMenu,
              let index = menu.items.firstIndex(where: { $0.title == BuildChannel.appName(BuildChannel.current) })
        else { return }
        menu.performActionForItem(at: index)
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        Task { await model.refreshIfChanged() }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    func applicationWillResignActive(_ notification: Notification) {
        guard let writer = model.writer else { return }
        Task { await writer.save() }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard model.writer != nil else { return .terminateNow }
        Task {
            let quit = await model.finishWritingBeforeQuit()
            sender.reply(toApplicationShouldTerminate: quit)
            if !quit { showMainWindowIfNeeded() }
        }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        model.closeJournal()
    }
}
