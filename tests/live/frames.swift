import AVFoundation

// Reads the counter of window.swift from every frame of a recording. Fails if
// the covering red window is visible, and prints how many frames show a new
// count: `frames=N distinct=N backward=N`.
let asset = AVURLAsset(url: URL(fileURLWithPath: CommandLine.arguments[1]))
let scale = Double(CommandLine.arguments[2])!
let done = DispatchSemaphore(value: 0)
Task {
    do { try await check() } catch { print(error); exit(1) }
    done.signal()
}
done.wait()

func check() async throws {
    let track = try await asset.loadTracks(withMediaType: .video)[0]
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
        track: track,
        outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    reader.add(output)
    reader.startReading()
    var counts: [Int] = []
    while let sample = output.copyNextSampleBuffer() {
        guard let image = CMSampleBufferGetImageBuffer(sample) else { continue }
        CVPixelBufferLockBaseAddress(image, .readOnly)
        let base = CVPixelBufferGetBaseAddress(image)!.assumingMemoryBound(to: UInt8.self)
        let (width, height) = (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image))
        let stride = CVPixelBufferGetBytesPerRow(image)
        for y in Swift.stride(from: 0, to: height, by: 4) {
            for x in Swift.stride(from: 0, to: width, by: 4) {
                let p = base + y * stride + x * 4
                if p[2] > 180 && p[1] < 80 && p[0] < 80 {
                    print("another window is visible at \(x),\(y) in frame \(counts.count)")
                    exit(1)
                }
            }
        }
        var count = 0
        for n in 0..<10 {
            let x = Int((30 + Double(n) * 28) * scale)
            let y = height - Int(30 * scale)
            if base[y * stride + x * 4 + 1] > 128 { count |= 1 << n }
        }
        CVPixelBufferUnlockBaseAddress(image, .readOnly)
        counts.append(count)
    }
    let pairs = zip(counts, counts.dropFirst())
    let distinct = 1 + pairs.filter { $0 != $1 }.count
    // The counter wraps at 1024.
    let backward = pairs.filter { ($1 - $0 + 1024) % 1024 > 512 }.count
    print("frames=\(counts.count) distinct=\(distinct) backward=\(backward)")
}
