nonisolated public enum AllSetTips {
  public static func tips(archive: ArchiveInterval, onPad: Bool = false) -> [String] {
    [
      "Tap + to search.",
      onPad ? "Open the sidebar to see your tabs." : "Flick a tab up to close it.",
      "Swipe a page to go back.",
      archive.tip,
    ]
  }
}
