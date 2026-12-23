import Foundation
import UIKit

/// Takes a frame out of a video with a libmpv core of its own, for a title that
/// has no other picture. The decoding is `pstr_frame.c`, shared with Android.
final class MpvFrameGrabber: AndroidFrameGrabber {
    /// The desktop's: see `pstr_player::frame`.
    private static let quality: CGFloat = 0.88

    func grab(handle: UInt64, at: [Double]) throws -> Data? {
        var frame = pstr_frame()
        let found = pstr_frame_grab("pstr://\(handle)", { mpv in
            guard let mpv else { return 0 }
            return registerStreamProtocol(OpaquePointer(mpv)) ? 1 : 0
        }, at, at.count, &frame)
        guard found >= 0 else {
            throw BridgeError.Failure(reason: "the video could not be read for a picture")
        }
        guard found == 1, let pixels = frame.pixels else { return nil }
        defer { pstr_frame_free(&frame) }
        let width = Int(frame.width), height = Int(frame.height)
        let context = CGContext(
            data: pixels, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        )
        return context?.makeImage().flatMap { UIImage(cgImage: $0).jpegData(compressionQuality: Self.quality) }
    }
}
