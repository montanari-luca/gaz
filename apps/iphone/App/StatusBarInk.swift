import ArdiaDesign
import ArdiaShell
import SwiftUI
import UIKit

private struct StatusBarInk: ViewModifier {
  let model: AppModel

  private var style: UIStatusBarStyle {
    guard let picture = model.newTabPicture?.look?.background, !model.shell.isPresenting, !model.shell.isOnboarding else { return .default }
    return picture.isDark ? .lightContent : .darkContent
  }

  func body(content: Content) -> some View {
    content.onChange(of: style, initial: true) { _, style in
      UIApplication.shared.setValue(style.rawValue, forKey: "statusBarStyle")
    }
  }
}

extension View {
  func statusBarInk(following model: AppModel) -> some View {
    modifier(StatusBarInk(model: model))
  }
}
