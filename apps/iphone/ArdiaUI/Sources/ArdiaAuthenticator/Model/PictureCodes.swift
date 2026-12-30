import CoreGraphics
import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import Vision

nonisolated enum PictureCodes {
  static let longestLink = 4096
  static let largestPicture = 32 * 1024 * 1024

  @concurrent static func read(_ picture: Data) async -> [String]? {
    guard picture.count <= largestPicture else { return nil }
    let request = VNDetectBarcodesRequest()
    request.symbologies = [.qr]
    guard (try? VNImageRequestHandler(data: picture).perform([request])) != nil else { return nil }
    return (request.results ?? []).compactMap(\.payloadStringValue).filter { $0.utf8.count <= longestLink }
  }

  static func draw(_ link: String) -> CGImage? {
    let filter = CIFilter.qrCodeGenerator()
    filter.message = Data(link.utf8)
    filter.correctionLevel = "M"
    guard let small = filter.outputImage else { return nil }
    let image = small.transformed(by: CGAffineTransform(scaleX: 8, y: 8))
    return CIContext().createCGImage(image, from: image.extent)
  }
}
