import AppKit
import SwiftUI
import BookshelfKit

struct RootView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.undoManager) private var undoManager
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        @Bindable var model = model
        content
            .sheet(isPresented: $model.isAddingBook) {
                AddBookSheet()
            }
            .tint(model.accent(for: colorScheme))
            .environment(\.journalAccent, model.journalAccent(for: colorScheme))
            .onAppear { model.undoManager = model.undoManager ?? undoManager }
            .onChange(of: undoManager) { _, manager in model.undoManager = model.undoManager ?? manager }
            .alert(
                model.problem?.title ?? "",
                isPresented: Binding(get: { model.problem != nil }, set: { if !$0 { model.problem = nil } }),
                presenting: model.problem
            ) { _ in
                Button("OK") {}
            } message: { problem in
                Text(problem.message)
            }
            .background(WindowAccessor { window in
                if let windowUndo = window.undoManager { model.undoManager = windowUndo }
                model.mainWindow = window
                window.titlebarSeparatorStyle = .none
                if let size = model.options.windowSize {
                    window.setContentSize(size)
                    window.center()
                }
            })
    }

    @ViewBuilder
    private var content: some View {
        switch model.phase {
        case .opening:
            ProgressView()
                .controlSize(.large)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .frame(minWidth: 600, minHeight: 480)
                .background(Palette.paper)
        case .failed(let message):
            StartupErrorView(message: message)
        case .welcome:
            ProfilesView()
        case .ready:
            switch model.page {
            case .profiles: ProfilesView()
            case .shelves: ShelfPage()
            case .book: BookScreen()
            case .reader: ReaderView()
            case .writer: WriterView()
            }
        }
    }
}

struct StartupErrorView: View {
    let message: String

    var body: some View {
        ContentUnavailableView {
            Label("Bookshelf Couldn't Start", systemImage: "exclamationmark.triangle")
        } description: {
            Text(message + "\n\nIf your journal file is damaged, daily backups are kept in the “backups” folder beside it.")
        }
        .frame(minWidth: 600, minHeight: 480)
    }
}

struct WindowAccessor: NSViewRepresentable {
    let configure: @MainActor (NSWindow) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = WindowReportingView()
        view.onWindow = configure
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}

    final class WindowReportingView: NSView {
        var onWindow: (@MainActor (NSWindow) -> Void)?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, let onWindow else { return }
            self.onWindow = nil
            Task { @MainActor in onWindow(window) }
        }
    }
}
