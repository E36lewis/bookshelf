import SwiftUI
import BookshelfKit

@main
struct BookshelfApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    var body: some Scene {
        Window(BuildChannel.appName(BuildChannel.current), id: SceneID.main) {
            RootView()
                .environment(appDelegate.model)
                .task { await appDelegate.model.start() }
        }
        .defaultSize(width: 1000, height: 760)
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands {
            BookshelfCommands(model: appDelegate.model)
        }

        Window("Bookshelf Help", id: SceneID.help) {
            HelpView()
                .environment(appDelegate.model)
        }
        .defaultSize(width: 960, height: 680)

        Settings {
            SettingsView()
                .environment(appDelegate.model)
        }
    }
}
