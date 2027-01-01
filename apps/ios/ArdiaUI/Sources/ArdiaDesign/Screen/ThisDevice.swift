#if canImport(UIKit)
import UIKit
#endif

public enum ThisDevice {
  #if canImport(UIKit)
  public static let isPad = UIDevice.current.userInterfaceIdiom == .pad
  #else
  public static let isPad = false
  #endif

  public static let symbol = isPad ? "ipad" : "iphone"
}
