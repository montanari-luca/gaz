#if os(iOS)
  import ArdiaDesign
  import SwiftUI

  public struct CodeFillView: View {
    @Bindable private var model: CodeFillModel

    public init(model: CodeFillModel) {
      self.model = model
    }

    public var body: some View {
      NavigationStack {
        Group {
          switch model.step {
          case .opening: LoadingIndicator(.spinner, tint: SemanticColor.supporting.color).frame(maxWidth: .infinity, maxHeight: .infinity)
          case .missing:
            ContentUnavailableView(
              String(localized: "No Codes in Gaz Yet"), systemImage: "lock.shield", description: Text("Open Gaz and set up the authenticator first."))
          case .unreadable:
            ContentUnavailableView(
              String(localized: "Gaz Can’t Read Your Codes"), systemImage: "exclamationmark.lock", description: Text("Open the authenticator in Gaz to see what’s wrong."))
          case .locked: CodeFillLock(model: model)
          case .choosing: CodeFillList(model: model)
          }
        }
        .background { Color(.systemGroupedBackground).ignoresSafeArea() }
        .navigationTitle(String(localized: "Authenticator"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .cancellationAction) { Button(role: .cancel) { model.cancel() } }
        }
      }
      .task { await model.start() }
      .onDisappear { model.leave() }
    }
  }

  private struct CodeFillLock: View {
    let model: CodeFillModel
    @State private var password = ""
    @FocusState private var isTyping: Bool

    var body: some View {
      Form {
        Section {
          VStack(spacing: Spacing.small) {
            SettingsIconTile(systemImage: "lock.fill", tint: SettingsTint.green, baseSide: 64)
            Text("Authenticator Is Locked")
              .textRole(.heading)
              .accessibilityAddTraits(.isHeader)
          }
          .frame(maxWidth: .infinity)
          .listRowBackground(Color.clear)
        }
        Section {
          SecureField(String(localized: "Authenticator password"), text: $password)
            .focused($isTyping)
            .submitLabel(.go)
            .onSubmit(unlock)
            .frame(minHeight: HitTarget.minimum)
        } footer: {
          if let text = model.problem?.text {
            Text(text)
              .textRole(.supporting)
              .foregroundStyle(SemanticColor.destructive.scheme.style)
              .onAppear { AccessibilityNotification.Announcement(text).post() }
          }
        }
        Section {
          Button(String(localized: "Unlock"), action: unlock)
            .buttonStyle(.ardia(.primary, fullWidth: true))
            .loading(model.isBusy)
            .disabled(password.isEmpty)
            .listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
        }
        if let biometry = model.biometry {
          Section {
            Button { Task { await model.unlockWithDevice() } } label: {
              Label(String(localized: "Unlock with \(biometry.name)"), systemImage: biometry.systemImage)
                .textRole(.body)
                .frame(maxWidth: .infinity, minHeight: HitTarget.minimum, alignment: .leading)
            }
            .buttonStyle(.ardiaRow)
            .disabled(model.isBusy)
          }
        }
      }
      .onAppear { isTyping = model.biometry == nil }
    }

    private func unlock() {
      guard !password.isEmpty else { return }
      let typed = password
      Task {
        await model.unlock(password: typed)
        password = ""
        isTyping = true
      }
    }
  }

  private struct CodeFillList: View {
    @Bindable var model: CodeFillModel

    var body: some View {
      List {
        if let site = model.site, !model.here.isEmpty {
          Section(site) { rows(model.here) }
        }
        if !model.others.isEmpty {
          Section {
            rows(model.others)
          } header: {
            if !model.here.isEmpty { Text("Other Codes") }
          }
        }
      }
      .overlay {
        if model.isEmpty {
          ContentUnavailableView(String(localized: "No Codes Yet"), systemImage: "lock.shield", description: Text("Add your accounts in Gaz’s authenticator."))
        } else if model.here.isEmpty, model.others.isEmpty {
          ContentUnavailableView.search(text: model.query)
        }
      }
      .searchable(text: $model.query, prompt: Text("Search Codes"))
      .disabled(model.isBusy)
      .asks {
        $0.alert(
          model.unsure.map { String(localized: "Fill the “\($0.title)” Code on \(model.site ?? "")?") } ?? "",
          isPresented: Binding(get: { model.unsure != nil }, set: { _ in }), presenting: model.unsure
        ) { account in
          Button(String(localized: "Cancel"), role: .cancel) { Task { await model.answer(account, fills: false) } }
          Button(String(localized: "Fill Code")) { Task { await model.answer(account, fills: true) } }
        } message: { _ in
          Text("This code isn’t saved for that site. Continue only if you trust it.")
        }
      }
    }

    private func rows(_ accounts: [CodeFillAccount]) -> some View {
      ForEach(accounts) { account in
        Button { Task { await model.choose(account) } } label: { CodeFillRow(model: model, account: account) }
          .buttonStyle(.ardiaRow)
          .accessibilityHint(Text("Fills in the code"))
      }
    }
  }

  private struct CodeFillRow: View {
    let model: CodeFillModel
    let account: CodeFillAccount

    var body: some View {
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
        TimelineView(.periodic(from: Date(timeIntervalSince1970: 0), by: 1)) { context in
          if let code = model.code(account.id, at: context.date) {
            Text(code.grouped)
              .textRole(.title)
              .monospacedDigit()
              .foregroundStyle(SemanticColor.text.scheme.style)
              .privacySensitive()
              .fixedSize()
              .accessibilityHidden(true)
          }
        }
      }
      .frame(minHeight: HitTarget.control)
      .contentShape(.rect)
    }
  }
#endif
