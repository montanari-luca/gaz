import ArdiaDesign
import ArdiaSystem
import SwiftUI
import WidgetKit

struct SearchControl: ControlWidget {
  var body: some ControlWidgetConfiguration {
    StaticControlConfiguration(kind: AppIdentity.current.identifier("control.search")) {
      ControlWidgetButton(action: SearchControlIntent()) {
        Label("Search", systemImage: "magnifyingglass")
      }
    }
    .displayName("Search")
    .description("Start a search in Gaz.")
  }
}

struct VoiceSearchControl: ControlWidget {
  var body: some ControlWidgetConfiguration {
    StaticControlConfiguration(kind: AppIdentity.current.identifier("control.voice")) {
      ControlWidgetButton(action: VoiceSearchControlIntent()) {
        Label("Voice Search", systemImage: "mic.fill")
      }
    }
    .displayName("Voice Search")
    .description("Search Gaz with your voice.")
  }
}

struct IncognitoTabControl: ControlWidget {
  var body: some ControlWidgetConfiguration {
    StaticControlConfiguration(kind: AppIdentity.current.identifier("control.incognito")) {
      ControlWidgetButton(action: IncognitoControlIntent()) {
        Label("Incognito Tab", image: ArdiaSymbol.eyes)
      }
    }
    .displayName("New Incognito Tab")
    .description("Open a private tab in Gaz.")
  }
}

struct OpenWebsiteControl: ControlWidget {
  var body: some ControlWidgetConfiguration {
    AppIntentControlConfiguration(kind: AppIdentity.current.identifier("control.website"), intent: OpenWebsiteControlIntent.self) { configuration in
      ControlWidgetButton(action: configuration) {
        Label(configuration.host ?? String(localized: "Open Website"), systemImage: "globe")
      }
    }
    .displayName("Open Website")
    .description("Open a website you choose in Gaz.")
    .promptsForUserConfiguration()
  }
}
