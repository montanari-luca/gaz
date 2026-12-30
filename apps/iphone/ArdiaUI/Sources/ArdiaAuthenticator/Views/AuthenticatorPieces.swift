#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct AuthenticatorRow: View {
  let title: String
  var detail: String?
  let systemImage: String
  var tint = SettingsTint.blue
  @Environment(\.dynamicTypeSize) private var typeSize

  var body: some View {
    let layout = typeSize.isAccessibilitySize
      ? AnyLayout(VStackLayout(alignment: .leading, spacing: Spacing.tight))
      : AnyLayout(HStackLayout(spacing: Spacing.small))
    layout {
      SettingsIconTile(systemImage: systemImage, tint: tint, tonal: true)
      VStack(alignment: .leading, spacing: Spacing.micro) {
        Text(title)
          .textRole(.body)
          .foregroundStyle(SemanticColor.text.scheme.style)
        if let detail {
          Text(detail)
            .textRole(.tiny)
            .foregroundStyle(SemanticColor.supporting.scheme.style)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .multilineTextAlignment(.leading)
    .contentShape(.rect)
    .accessibilityElement(children: .combine)
  }
}

struct AuthenticatorIntro: View {
  let title: String
  let detail: String
  var systemImage = "lock.shield.fill"
  var tint = SettingsTint.green

  var body: some View {
    Section {
      VStack(spacing: Spacing.small) {
        SettingsIconTile(systemImage: systemImage, tint: tint, baseSide: 64)
        Text(title)
          .textRole(.heading)
          .accessibilityAddTraits(.isHeader)
        Text(detail)
          .textRole(.supporting)
          .foregroundStyle(SemanticColor.supporting.scheme.style)
      }
      .multilineTextAlignment(.center)
      .frame(maxWidth: .infinity)
      .listRowBackground(Color.clear)
    }
  }
}

struct ProblemText: View {
  let problem: AuthenticatorProblem?
  var biometry: AuthenticatorBiometry?

  var body: some View {
    if let problem {
      Text(AuthenticatorCopy.text(problem, biometry: biometry))
        .textRole(.supporting)
        .foregroundStyle(SemanticColor.destructive.scheme.style)
        .onAppear { AccessibilityNotification.Announcement(AuthenticatorCopy.text(problem, biometry: biometry)).post() }
        .id(problem)
    }
  }
}

struct SecretForm<Header: View, Extra: View>: View {
  let fields: [SecretField]
  let action: String
  var role: ButtonRole?
  var footer: String?
  var biometry: AuthenticatorBiometry?
  var isReady = true
  let submit: ([String]) async throws(AuthenticatorProblem) -> Void
  @ViewBuilder let header: Header
  @ViewBuilder let extra: Extra

  @State private var texts: [Int: String] = [:]
  @State private var work = AuthenticatorWork()
  @FocusState private var focus: Int?

  private var filled: [String] { fields.indices.map { texts[$0] ?? "" } }
  private var canSubmit: Bool { isReady && SecretFields.isComplete(filled) }

  var body: some View {
    Form {
      header
      Section {
        ForEach(Array(fields.enumerated()), id: \.offset) { at, field in
          input(field, at: at)
            .focused($focus, equals: at)
            .submitLabel(at == fields.count - 1 ? .go : .next)
            .onSubmit { at == fields.count - 1 ? send() : (focus = at + 1) }
            .frame(minHeight: HitTarget.minimum)
        }
      } footer: {
        VStack(alignment: .leading, spacing: Spacing.tight) {
          ProblemText(problem: work.problem, biometry: biometry)
          if let footer { Text(footer).textRole(.tiny) }
        }
      }
      Section {
        Button(action, role: role) { send() }
          .buttonStyle(.ardia(role == .destructive ? .destructive : .primary, fullWidth: true))
          .loading(work.isBusy)
          .disabled(!canSubmit)
          .listRowInsets(EdgeInsets())
          .listRowBackground(Color.clear)
      }
      extra
    }
    .scrollDismissesKeyboard(.interactively)
    .onAppear { focus = 0 }
  }

  @ViewBuilder private func input(_ field: SecretField, at: Int) -> some View {
    let text = Binding(get: { texts[at] ?? "" }, set: { texts[at] = $0 })
    if field.kind == .recoveryKey {
      TextField(field.title, text: text, axis: .vertical)
        .font(.system(.body, design: .monospaced))
        .textInputAutocapitalization(.characters)
        .autocorrectionDisabled()
        .privacySensitive()
    } else {
      SecureField(field.title, text: text)
    }
  }

  private func send() {
    guard canSubmit else { return }
    let filled = filled
    Task {
      let done = await work.run { () async throws(AuthenticatorProblem) in
        try await submit(try SecretFields.check(fields, filled))
      }
      if done { texts = [:] } else if work.problem != nil { focus = 0 }
    }
  }
}

extension SecretForm where Extra == EmptyView {
  init(
    fields: [SecretField], action: String, role: ButtonRole? = nil, footer: String? = nil, isReady: Bool = true,
    submit: @escaping ([String]) async throws(AuthenticatorProblem) -> Void, @ViewBuilder header: () -> Header
  ) {
    self.init(fields: fields, action: action, role: role, footer: footer, isReady: isReady, submit: submit, header: header, extra: { EmptyView() })
  }
}

struct SheetPage<Content: View>: View {
  let title: String
  var canClose = true
  @ViewBuilder let content: Content
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    NavigationStack {
      content
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          if canClose {
            ToolbarItem(placement: .topBarTrailing) { Button(role: .close) { dismiss() } }
          }
        }
    }
    .interactiveDismissDisabled(!canClose)
  }
}
#endif
