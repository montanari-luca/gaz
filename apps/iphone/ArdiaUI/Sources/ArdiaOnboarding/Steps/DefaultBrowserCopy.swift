nonisolated public enum DefaultBrowserCopy {
  public static let title = "Make Gaz your default browser"
  public static let subtitle = "Open links from other apps in Gaz."
  public static let steps = ["Open Gaz in Settings", "Tap Default Browser App", "Select Gaz"]
  public static let action = "Open Gaz in Settings"
  public static let later = "Maybe Later"

  public static func numbered(_ steps: [String] = steps) -> [String] {
    steps.enumerated().map { index, step in "\(index + 1). \(step)" }
  }
}
