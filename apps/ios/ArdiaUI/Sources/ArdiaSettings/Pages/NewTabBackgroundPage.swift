#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct NewTabBackgroundPage: View {
  let services: any SettingsServices
  @Environment(AppModel.self) private var model
  @Environment(\.spaceDirectory) private var spaces
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.colorScheme) private var scheme
  @State private var choice = BackgroundChoice.shared

  private var space: String? { model.backgroundSpace(in: spaces) }

  private var sharesPhone: Bool { space != nil && (spaces?.spaces.count ?? 0) > 1 }

  var body: some View {
    let chosen = NewTabBackgrounds.chosen(in: services.text(.newTabBackgrounds), space: space)
    let suggestion = choice.suggestion(space: space, shown: model.spaceLook, in: services)
    Form {
      Section {
        Button { pick(nil) } label: {
          HStack(spacing: Spacing.small) {
            SpaceGradient(look: model.spaceLook, incognito: false, dark: scheme == .dark)
              .frame(width: 30, height: 30 / BackgroundThumbnail.ratio)
              .clipShape(.rect(cornerRadius: Radius.badge, style: .continuous))
            Text("None")
              .foregroundStyle(SemanticColor.text.scheme.style)
            Spacer(minLength: Spacing.small)
            if chosen == nil {
              Image(systemName: "checkmark")
                .fontWeight(.semibold)
                .foregroundStyle(.tint)
                .accessibilityHidden(true)
            }
          }
          .contentShape(.rect)
        }
        .accessibilityAddTraits(chosen == nil ? .isSelected : [])
      } footer: {
        if sharesPhone, let name = spaces?.currentSpace?.name {
          Text("For \(name). Each Space keeps its own background.").textRole(.tiny)
        }
      }
      gallery(String(localized: "Animated"), .animated, chosen: chosen)
      gallery(String(localized: "Static"), .still, chosen: chosen)
    }
    .sensoryFeedback(.selection, trigger: chosen)
    .safeAreaInset(edge: .bottom) {
      if let suggestion {
        card(suggestion)
          .transition(.opacity)
      }
    }
    .animation(reduceMotion ? Motion.fade : Motion.layout.animation, value: suggestion)
    .settingsChrome(SettingsPage.newTabBackground.title)
  }

  private func gallery(_ title: String, _ kind: NewTabBackground.Kind, chosen: NewTabBackground?) -> some View {
    Section(title) {
      LazyVGrid(columns: [GridItem(.adaptive(minimum: 92, maximum: 150), spacing: Spacing.small, alignment: .top)], spacing: Spacing.page) {
        ForEach(NewTabBackgrounds.all.filter { $0.kind == kind }) { background in
          BackgroundTile(background: background, isSelected: background == chosen) { pick(background) }
        }
      }
      .padding(.vertical, Spacing.small)
    }
  }

  private func pick(_ background: NewTabBackground?) {
    choice.choose(background, space: space, in: services)
  }

  private func card(_ suggestion: BackgroundSuggestion) -> some View {
    VStack(alignment: .leading, spacing: Spacing.small) {
      switch suggestion {
      case .match(let background, let theme):
        VStack(alignment: .leading, spacing: Spacing.hairline) {
          Text("Match your theme to \(background.name)?").textRole(.body)
          if let note { Text(note).textRole(.caption).foregroundStyle(SemanticColor.supporting.scheme.style) }
        }
        HStack(spacing: Spacing.small) {
          Button("Keep Mine") { choice.keepMine() }
            .buttonStyle(.ardia(.secondary, fullWidth: true))
          Button("Match Theme") { choice.match(background, theme: theme, in: services) }
            .buttonStyle(.ardia(.primary, fullWidth: true))
        }
      case .undo(let match):
        HStack(spacing: Spacing.small) {
          Text("Your theme matches \(match.background.name).").textRole(.body)
          Spacer(minLength: Spacing.small)
          Button("Undo") { choice.undo(match, in: services) }
            .buttonStyle(.ardia(.secondary))
        }
      }
    }
    .padding(Spacing.page)
    .frame(maxWidth: 480)
    .background(SemanticColor.panel.color, in: .rect(cornerRadius: Radius.panel, style: .continuous))
    .shadow(color: .black.opacity(0.18), radius: 16, y: 4)
    .padding(.horizontal, Spacing.page)
    .padding(.bottom, Spacing.tight)
  }

  private var note: String? {
    let leavesMac = services.offers.sync && services.themeLocked
    return switch (sharesPhone, leavesMac) {
    case (true, true): String(localized: "This changes the theme in every Space and turns off Match My Mac.")
    case (true, false): String(localized: "This changes the theme in every Space.")
    case (false, true): String(localized: "This turns off Match My Mac.")
    case (false, false): nil
    }
  }
}

private struct BackgroundTile: View {
  let background: NewTabBackground
  let isSelected: Bool
  let action: () -> Void
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    let inner = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
    let outer = RoundedRectangle(cornerRadius: Radius.control + Spacing.hairline, style: .continuous)
    Button(action: action) {
      VStack(spacing: Spacing.hairline) {
        BackgroundThumbnail(background)
          .aspectRatio(BackgroundThumbnail.ratio, contentMode: .fit)
          .clipShape(inner)
          .padding(Spacing.hairline)
          .overlay { outer.strokeBorder(.tint, lineWidth: 2.5).opacity(isSelected ? 1 : 0) }
          .animation(Motion.snap.animation(reduceMotion: reduceMotion), value: isSelected)
        Text(background.name)
          .textRole(.caption)
          .foregroundStyle((isSelected ? SemanticColor.text : .supporting).scheme.style)
          .multilineTextAlignment(.center)
      }
      .frame(maxWidth: .infinity)
      .contentShape(.rect)
    }
    .buttonStyle(.ardiaFilled)
    .accessibilityLabel(Text(background.name))
    .accessibilityAddTraits(isSelected ? .isSelected : [])
  }
}
#endif
