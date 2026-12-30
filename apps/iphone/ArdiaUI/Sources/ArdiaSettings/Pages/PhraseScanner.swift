#if os(iOS)
import ArdiaShell
import AVFoundation
import VisionKit

enum PhraseScanner {
  static let longestCode = 1024

  static func state(reported: ScannerState) -> ScannerState {
    guard reported == .scanning || reported == .rejected else { return reported }
    switch AVCaptureDevice.authorizationStatus(for: .video) {
    case .denied, .restricted: return .denied
    default: return DataScannerViewController.isSupported ? reported : .unavailable
    }
  }
}
#endif
