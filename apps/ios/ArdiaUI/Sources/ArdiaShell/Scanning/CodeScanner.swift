#if os(iOS)
import SwiftUI
import Vision
import VisionKit

public struct CodeScanner: UIViewControllerRepresentable {
  let longest: Int
  let onCode: (String) -> Void

  public init(longest: Int, onCode: @escaping (String) -> Void) {
    self.longest = longest
    self.onCode = onCode
  }

  public static var isAvailable: Bool { DataScannerViewController.isSupported && DataScannerViewController.isAvailable }

  public func makeUIViewController(context: Context) -> DataScannerViewController {
    let scanner = DataScannerViewController(
      recognizedDataTypes: [.barcode(symbologies: [.qr])],
      qualityLevel: .balanced,
      recognizesMultipleItems: false,
      isHighFrameRateTrackingEnabled: false,
      isHighlightingEnabled: false
    )
    scanner.delegate = context.coordinator
    try? scanner.startScanning()
    return scanner
  }

  public func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {
    context.coordinator.onCode = onCode
  }

  public static func dismantleUIViewController(_ scanner: DataScannerViewController, coordinator: Coordinator) {
    scanner.stopScanning()
  }

  public func makeCoordinator() -> Coordinator { Coordinator(longest: longest, onCode: onCode) }

  public final class Coordinator: NSObject, DataScannerViewControllerDelegate {
    let longest: Int
    var onCode: (String) -> Void
    private var lastCode: String?

    init(longest: Int, onCode: @escaping (String) -> Void) {
      self.longest = longest
      self.onCode = onCode
    }

    public func dataScanner(_ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem], allItems: [RecognizedItem]) {
      for item in addedItems {
        guard case .barcode(let barcode) = item, let text = barcode.payloadStringValue, text.utf8.count <= longest, text != lastCode else { continue }
        lastCode = text
        onCode(text)
        return
      }
    }
  }
}

nonisolated public struct FinderCorners: Shape {
  public init() {}

  public func path(in rect: CGRect) -> Path {
    let arm = rect.width * 0.18
    var path = Path()
    for (corner, dx, dy) in [(CGPoint(x: rect.minX, y: rect.minY), 1.0, 1.0), (CGPoint(x: rect.maxX, y: rect.minY), -1.0, 1.0), (CGPoint(x: rect.minX, y: rect.maxY), 1.0, -1.0), (CGPoint(x: rect.maxX, y: rect.maxY), -1.0, -1.0)] {
      path.move(to: CGPoint(x: corner.x, y: corner.y + dy * arm))
      path.addLine(to: corner)
      path.addLine(to: CGPoint(x: corner.x + dx * arm, y: corner.y))
    }
    return path.strokedPath(StrokeStyle(lineWidth: 3, lineCap: .round, lineJoin: .round))
  }
}
#endif
