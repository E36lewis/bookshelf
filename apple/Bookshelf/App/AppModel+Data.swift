import Foundation
import BookshelfKit

extension AppModel {
    struct BackupInfo {
        var status: BackupStatus
        var shownFolder: String
    }

    func backupInfo() async throws -> BackupInfo? {
        guard let worker else { return nil }
        let status = try await backupFolder.whileAccessing { try await worker.backupStatus() }
        let shown = await JournalWorker.displayed(status.folder, home: HomeFolder.path)
        return BackupInfo(status: status, shownFolder: shown)
    }

    func setBackupFolder(_ folder: URL?) async throws {
        guard let worker else { return }
        guard let folder else {
            try await worker.setBackupFolder(nil)
            backupFolder.forget()
            await backUpNow()
            return
        }
        let accessing = folder.startAccessingSecurityScopedResource()
        defer { if accessing { folder.stopAccessingSecurityScopedResource() } }
        try await worker.setBackupFolder(folder)
        do {
            try backupFolder.remember(folder)
        } catch {
            try? await worker.setBackupFolder(nil)
            backupFolder.forget()
            throw error
        }
        _ = try await worker.backUpNow()
    }

    func export(to folder: URL) async throws -> ExportResult {
        guard let worker, let profile else { throw CoreError.NotFound(message: "No profile is open.") }
        let accessing = folder.startAccessingSecurityScopedResource()
        defer { if accessing { folder.stopAccessingSecurityScopedResource() } }
        return try await worker.exportMarkdown(for: profile.id, into: folder)
    }

    func accentForeground(for dark: Bool) -> String {
        guard let palettes else { return "#ffffff" }
        return dark ? palettes.dark.fg : palettes.light.fg
    }
}
