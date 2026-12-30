#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct CodesPage: View {
  let source: any AuthenticatorSource
  let origin: String?
  @Binding var sheet: AuthenticatorSheet?
  @State private var query = ""
  @State private var removing: AuthenticatorAccount?
  @State private var work = AuthenticatorWork()
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  private var here: [AuthenticatorAccount] {
    guard query.isEmpty, let origin, case .accounts(let matches) = source.offer(origin: origin) else { return [] }
    return matches.map(\.account)
  }

  var body: some View {
    let state = source.state
    let here = here
    let ids = Set(here.map(\.id))
    let rest = state.accounts.filter { !ids.contains($0.id) && $0.matches(query) }
    List {
      if let other = state.other {
        Section {
          Button { sheet = .combine } label: {
            AuthenticatorRow(
              title: String(localized: "Another Device Has Its Own Authenticator"), detail: AuthenticatorCopy.other(other), systemImage: "arrow.trianglehead.merge",
              tint: SettingsTint.orange)
          }
          .buttonStyle(.ardiaRow)
        }
      }
      if let origin, !here.isEmpty {
        Section(AuthenticatorSite.name(of: origin)) { rows(here) }
      }
      if !rest.isEmpty {
        Section {
          rows(rest)
        } header: {
          if !here.isEmpty { Text("Other Codes") }
        }
      }
      if state.unreadable > 0 {
        Section {
        } footer: {
          Text(AuthenticatorCopy.unreadable(state.unreadable)).textRole(.tiny)
        }
      }
    }
    .overlay {
      if state.accounts.isEmpty {
        empty
      } else if here.isEmpty, rest.isEmpty {
        ContentUnavailableView.search(text: query)
      }
    }
    .searchable(text: $query, prompt: Text("Search Codes"))
    .animation(reduceMotion ? nil : Motion.layout.animation, value: rest.map(\.id))
    .onScrollPhaseChange { _, _ in source.touch() }
    .onChange(of: query) { source.touch() }
    .toolbar {
      ToolbarItemGroup(placement: .topBarLeading) {
        Button(String(localized: "Lock"), systemImage: "lock") { source.lock() }
        NavigationLink {
          AuthenticatorSettings(source: source, showsCodes: false).navigationTitle(AuthenticatorCopy.title)
        } label: {
          Label(String(localized: "Authenticator Settings"), systemImage: "gearshape")
        }
      }
      ToolbarItem(placement: .topBarTrailing) {
        Menu(String(localized: "Add"), systemImage: "plus") {
          Button(String(localized: "Scan QR Code"), systemImage: "qrcode.viewfinder") { sheet = .scan }
          Button(String(localized: "Enter Setup Key"), systemImage: "keyboard") { sheet = .add }
          Button(String(localized: "Import from Another App"), systemImage: "square.and.arrow.down") { sheet = .importing }
        }
      }
    }
    .asks {
      $0.alert(
        removing.map { String(localized: "Remove “\($0.title)”?") } ?? "", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
        presenting: removing
      ) { account in
        Button(String(localized: "Cancel"), role: .cancel) {}
        Button(String(localized: "Remove"), role: .destructive) {
          Task { await work.run { () async throws(AuthenticatorProblem) in try await source.remove(account.id) } }
        }
      } message: { _ in
        Text(AuthenticatorCopy.removeDetail)
      }
    }
    .asks {
      $0.alert(
        String(localized: "Gaz Couldn’t Change That"), isPresented: Binding(get: { work.problem != nil }, set: { if !$0 { work.problem = nil } }),
        presenting: work.problem
      ) { _ in
        Button(String(localized: "OK")) {}
      } message: { problem in
        Text(AuthenticatorCopy.text(problem))
      }
    }
  }

  private var empty: some View {
    ContentUnavailableView {
      Label(String(localized: "No Codes Yet"), systemImage: "lock.shield")
    } description: {
      Text("Bring your codes from another app, or add an account with the QR code or key its site gives you.")
    } actions: {
      Button(String(localized: "Import from Another App")) { sheet = .importing }.buttonStyle(.ardia(.primary))
      Button(String(localized: "Scan QR Code")) { sheet = .scan }.buttonStyle(.ardia(.secondary))
      Button(String(localized: "Enter Setup Key")) { sheet = .add }.buttonStyle(.ardia(.borderless))
    }
  }

  private func rows(_ accounts: [AuthenticatorAccount]) -> some View {
    ForEach(accounts) { account in
      CodeRow(source: source, account: account)
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
          Button(String(localized: "Remove"), systemImage: "trash", role: .destructive) { removing = account }
          Button(String(localized: "Edit"), systemImage: "pencil") { sheet = .edit(account) }
        }
        .contextMenu {
          Button(String(localized: "Edit"), systemImage: "pencil") { sheet = .edit(account) }
          Button(String(localized: "Remove"), systemImage: "trash", role: .destructive) { removing = account }
        }
    }
  }
}

struct CodeRow: View {
  let source: any AuthenticatorSource
  let account: AuthenticatorAccount
  @State private var copied = 0
  @State private var showsCopied = false
  @Environment(\.haptics) private var haptics

  var body: some View {
    Button(action: copy) {
      HStack(spacing: Spacing.small) {
        VStack(alignment: .leading, spacing: Spacing.micro) {
          Text(account.title)
            .textRole(.label)
            .foregroundStyle(SemanticColor.text.scheme.style)
          if let detail = account.detail {
            Text(detail)
              .textRole(.tiny)
              .foregroundStyle(SemanticColor.supporting.scheme.style)
              .truncationMode(.middle)
          }
        }
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
        if showsCopied {
          Label(String(localized: "Copied"), systemImage: "checkmark")
            .textRole(.supporting)
            .foregroundStyle(SemanticColor.success.scheme.style)
        } else {
          CodeFace(source: source, id: account.id)
        }
      }
      .frame(minHeight: HitTarget.control)
      .contentShape(.rect)
    }
    .buttonStyle(.ardiaRow)
    .accessibilityHint(Text("Copies the code"))
    .task(id: copied) {
      guard copied > 0 else { return }
      showsCopied = true
      try? await Task.sleep(for: .seconds(1.5))
      if !Task.isCancelled { showsCopied = false }
    }
  }

  private func copy() {
    guard let code = source.code(account.id, at: .now) else { return }
    source.copy(code.text)
    source.touch()
    haptics?.play(.success)
    copied += 1
  }
}

private struct CodeFace: View {
  static let ending = 5

  let source: any AuthenticatorSource
  let id: String
  @ScaledMetric(relativeTo: .body) private var ring: CGFloat = 20

  var body: some View {
    TimelineView(.periodic(from: Date(timeIntervalSince1970: 0), by: 1)) { context in
      if let code = source.code(id, at: context.date) {
        let isEnding = code.remaining <= Self.ending
        HStack(spacing: Spacing.small) {
          Text(code.grouped)
            .textRole(.title)
            .monospacedDigit()
            .foregroundStyle((isEnding ? SemanticColor.destructive : .text).scheme.style)
            .privacySensitive()
            .fixedSize()
          Circle()
            .trim(from: 0, to: Double(code.remaining) / Double(max(code.period, 1)))
            .stroke(isEnding ? AnyShapeStyle(SemanticColor.destructive.color) : AnyShapeStyle(.tint), style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
            .rotationEffect(.degrees(-90))
            .frame(width: ring, height: ring)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(code.spoken))
        .accessibilityValue(Text("\(code.remaining) seconds left"))
      }
    }
  }
}
#endif
