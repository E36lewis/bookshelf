import AppKit
import SwiftUI

extension View {
    func toolbarHidesInFullScreen() -> some View {
        modifier(FullScreenToolbarHiding())
    }
}

private struct FullScreenToolbarHiding: ViewModifier {
    func body(content: Content) -> some View {
        if #available(macOS 15.0, *) {
            content.windowToolbarFullScreenVisibility(.onHover)
        } else {
            content.background(FullScreenToolbar())
        }
    }
}

private struct FullScreenToolbar: NSViewRepresentable {
    func makeNSView(context: Context) -> Watcher { Watcher() }
    func updateNSView(_ nsView: Watcher, context: Context) {}

    static func dismantleNSView(_ nsView: Watcher, coordinator: ()) {
        nsView.stopWatching()
        Watcher.showToolbar()
    }

    final class Watcher: NSView {
        private var observers: [NSObjectProtocol] = []

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            stopWatching()
            guard let window else { return }
            let center = NotificationCenter.default
            observers = [
                center.addObserver(forName: NSWindow.didEnterFullScreenNotification, object: window, queue: .main) { [weak window] _ in
                    MainActor.assumeIsolated { if let window { Watcher.hideToolbar(in: window) } }
                },
                center.addObserver(forName: NSWindow.willExitFullScreenNotification, object: window, queue: .main) { _ in
                    MainActor.assumeIsolated { Watcher.showToolbar() }
                },
            ]
            if window.styleMask.contains(.fullScreen) { Self.hideToolbar(in: window) }
        }

        func stopWatching() {
            for observer in observers { NotificationCenter.default.removeObserver(observer) }
            observers = []
        }

        private static var before: NSApplication.PresentationOptions?

        static func hideToolbar(in window: NSWindow) {
            guard before == nil, window.styleMask.contains(.fullScreen) else { return }
            before = NSApp.presentationOptions
            NSApp.presentationOptions = [.fullScreen, .autoHideMenuBar, .autoHideToolbar]
        }

        static func showToolbar() {
            guard let before else { return }
            self.before = nil
            NSApp.presentationOptions = before
        }
    }
}
