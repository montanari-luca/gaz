#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct AddAccountSheet: View {
  let source: any AuthenticatorSource
  let scan: () -> Void
  let done: () -> Void
  @State private var draft = AuthenticatorDraft()
  @State private var work = AuthenticatorWork()

  private var isReady: Bool { !draft.key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

  var body: some View {
    SheetPage(title: String(localized: "Add Account")) {
      Form {
        Section {
          TextField(String(localized: "Setup key"), text: $draft.key, axis: .vertical)
            .font(.system(.body, design: .monospaced))
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .privacySensitive()
          Button(String(localized: "Scan QR Code Instead"), systemImage: "qrcode.viewfinder", action: scan)
            .buttonStyle(.ardiaRow)
            .foregroundStyle(SemanticColor.accent.scheme.style)
            .frame(minHeight: HitTarget.minimum)
        } footer: {
          Text("Type the setup key from the site’s two-factor page. It’s often under “Can’t scan the code?”.").textRole(.tiny)
        }
        Section {
          AccountFields(issuer: $draft.issuer, name: $draft.name)
          SiteField(site: $draft.site)
        } footer: {
          Text("Gaz offers this code on the website you list here.").textRole(.tiny)
        }
        Section {
          Button(String(localized: "Add Account"), action: add)
            .buttonStyle(.ardia(.primary, fullWidth: true))
            .loading(work.isBusy)
            .disabled(!isReady)
            .listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
        } footer: {
          ProblemText(problem: work.problem)
        }
      }
      .scrollDismissesKeyboard(.interactively)
      .onChange(of: draft) { source.touch() }
    }
  }

  private func add() {
    Task {
      let added = await work.run { () async throws(AuthenticatorProblem) in _ = try await source.add(draft) }
      if added { done() }
    }
  }
}

struct EditAccountSheet: View {
  let source: any AuthenticatorSource
  let done: () -> Void
  @State private var account: AuthenticatorAccount
  @State private var site = ""
  @State private var work = AuthenticatorWork()

  init(source: any AuthenticatorSource, account: AuthenticatorAccount, done: @escaping () -> Void) {
    self.source = source
    self.done = done
    _account = State(initialValue: account)
  }

  var body: some View {
    SheetPage(title: String(localized: "Edit Account")) {
      Form {
        Section { AccountFields(issuer: $account.issuer, name: $account.name) }
        Section {
          ForEach(account.sites, id: \.self) { Text($0).textRole(.body) }
            .onDelete { account.sites.remove(atOffsets: $0) }
          SiteField(site: $site)
        } header: {
          Text("Websites")
        } footer: {
          Text("Gaz offers this code on the websites you list here.").textRole(.tiny)
        }
        Section {
          Button(String(localized: "Save"), action: save)
            .buttonStyle(.ardia(.primary, fullWidth: true))
            .loading(work.isBusy)
            .listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
        } footer: {
          ProblemText(problem: work.problem)
        }
      }
      .scrollDismissesKeyboard(.interactively)
      .onChange(of: account) { source.touch() }
    }
  }

  private func save() {
    var edited = account
    let added = site.trimmingCharacters(in: .whitespacesAndNewlines)
    if !added.isEmpty { edited.sites.append(added) }
    Task {
      if await work.run({ () async throws(AuthenticatorProblem) in try await source.rename(edited) }) { done() }
    }
  }
}

private struct AccountFields: View {
  @Binding var issuer: String
  @Binding var name: String

  var body: some View {
    TextField(String(localized: "Name, like GitHub"), text: $issuer)
      .autocorrectionDisabled()
    TextField(String(localized: "Username or email"), text: $name)
      .textInputAutocapitalization(.never)
      .keyboardType(.emailAddress)
      .autocorrectionDisabled()
  }
}

private struct SiteField: View {
  @Binding var site: String

  var body: some View {
    TextField(String(localized: "Website, like github.com"), text: $site)
      .textInputAutocapitalization(.never)
      .keyboardType(.URL)
      .autocorrectionDisabled()
  }
}
#endif
