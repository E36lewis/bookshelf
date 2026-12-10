import AppKit
import SwiftUI
import UniformTypeIdentifiers
import BookshelfKit

struct BookFormFields: View {
    @Binding var form: BookForm
    @Binding var cover: CoverChange
    let coverPath: String?
    var edited: [BookField] = []

    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 24) {
                coverColumn
                VStack(alignment: .leading, spacing: 12) {
                    field(.title, $form.title)
                    field(.subtitle, $form.subtitle)
                    field(.author, $form.author)
                    HStack(alignment: .top, spacing: 14) {
                        field(.publisher, $form.publisher)
                        field(.publishedDate, $form.year)
                    }
                    HStack(alignment: .top, spacing: 14) {
                        field(.pageCount, $form.pages)
                        field(.isbn, $form.isbn)
                    }
                }
            }
            AboutField(label: label(.description), text: $form.about)
        }
    }

    private func label(_ field: BookField) -> String {
        model.words.formLabel(field, edited: edited.contains(field))
    }

    private func field(_ field: BookField, _ text: Binding<String>) -> some View {
        FormField(label: label(field), text: text, identifier: "form.\(model.words.label(field))")
    }

    private var coverColumn: some View {
        VStack(spacing: 8) {
            CoverView(path: shownCover, title: form.title.isEmpty ? " " : form.title, author: form.author, width: 112)
            Button("Choose Image…") { chooseImage() }
                .buttonStyle(PillButtonStyle())
                .help("Pick a JPEG, PNG, GIF or WebP image for the cover")
                .accessibilityIdentifier("form.chooseCover")
            Button("No Cover") { cover = .remove }
                .buttonStyle(.plain)
                .font(.system(size: 12))
                .foregroundStyle(Color.quietText)
                .disabled(shownCover == nil)
                .help("Show the plain cover instead")
                .accessibilityIdentifier("form.noCover")
        }
        .frame(width: 120)
    }

    private var shownCover: String? {
        switch cover {
        case .keep: coverPath
        case .remove, .fromBytes: nil
        case let .fromFile(path): path
        }
    }

    private func chooseImage() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.jpeg, .png, .gif, .webP]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.message = "Choose an image for the cover"
        panel.prompt = "Choose"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        cover = .fromFile(path: url.path)
    }
}

struct FormField: View {
    let label: String
    @Binding var text: String
    let identifier: String

    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(Color.quietText)
                .accessibilityHidden(true)
            TextField("", text: $text)
                .focused($focused)
                .fieldChrome(focused: focused)
                .accessibilityLabel(label)
                .accessibilityIdentifier(identifier)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct AboutField: View {
    let label: String
    @Binding var text: String

    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(Color.quietText)
                .accessibilityHidden(true)
            TextEditor(text: $text)
                .font(.system(size: 14))
                .foregroundStyle(Palette.ink)
                .scrollContentBackground(.hidden)
                .focused($focused)
                .padding(6)
                .frame(height: 96)
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(focused ? Palette.ink : Palette.field, lineWidth: 1))
                .accessibilityLabel(label)
                .accessibilityIdentifier("form.about")
        }
    }
}

struct FormButtons: View {
    let problem: String?
    let busy: Bool
    let canSave: Bool
    var saveTitle = "Save"
    var cancelTitle = "Cancel"
    let save: () -> Void
    let cancel: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            if let problem {
                Label(problem, systemImage: "exclamationmark.circle")
                    .font(.system(size: 13))
                    .foregroundStyle(Color.errorText)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("form.problem")
            }
            Spacer(minLength: 8)
            if busy {
                ProgressView()
                    .controlSize(.small)
                    .accessibilityLabel("Saving")
            }
            Button(cancelTitle, role: .cancel, action: cancel)
                .buttonStyle(PillButtonStyle())
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("form.cancel")
            Button(saveTitle, action: save)
                .buttonStyle(PillButtonStyle(kind: .primary))
                .keyboardShortcut(.defaultAction)
                .disabled(!canSave || busy)
                .accessibilityIdentifier("form.save")
        }
        .onChange(of: problem) { _, problem in
            if let problem { AccessibilityNotification.Announcement(problem).post() }
        }
    }
}

struct EditDetailsSheet: View {
    let book: BookInfo

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var form: BookForm
    @State private var cover = CoverChange.keep
    @State private var problem: String?
    @State private var saving = false

    init(book: BookInfo) {
        self.book = book
        _form = State(initialValue: BookForm(book: book))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .firstTextBaseline) {
                Text("Edit Details")
                    .font(Typeface.title(model.headingFont, size: 24))
                    .foregroundStyle(Palette.ink)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Text("Only changes your copy of this book")
                    .font(.system(size: 12))
                    .foregroundStyle(Color.quietText)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    BookFormFields(form: $form, cover: $cover, coverPath: book.coverPath, edited: book.editedFields)
                    Text(Wording.editNote)
                        .font(.system(size: 13))
                        .foregroundStyle(Color.quietText)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(4)
            }
            FormButtons(
                problem: problem, busy: saving, canSave: form.hasTitle,
                save: save, cancel: { dismiss() })
        }
        .padding(24)
        .frame(width: 640, height: 600)
        .background(Palette.paper)
        .accessibilityIdentifier("edit.sheet")
    }

    private func save() {
        guard !saving else { return }
        saving = true
        problem = nil
        let edit = form.edit(cover: cover)
        Task {
            defer { saving = false }
            do {
                try await model.saveDetails(edit, of: book)
                dismiss()
            } catch {
                problem = (error as? CoreError)?.userMessage ?? "Something went wrong."
            }
        }
    }
}
