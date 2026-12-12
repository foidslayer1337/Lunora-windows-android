import AVFoundation

// The native player handles ordinary HLS. With EQ enabled, process only clear
// AAC fragments, keeping at most two decoded blocks in the playback queue.
private struct Segment {
    let url: URL
    let start: Double
}

private struct Parts {
    let header: Data
    let segments: [Segment]

    static func read(_ url: URL) async throws -> Parts {
        let text = String(decoding:try await HTTP.get(url,max:1_000_000),as:UTF8.self)
        guard !text.contains("#EXT-X-KEY"), !text.contains("#EXT-X-BYTERANGE"),
              let map = text.captures("#EXT-X-MAP:URI=\"([^\"]+)\"").first,
              let head = URL(string:map, relativeTo:url)?.absoluteURL else { throw Issue.unavailable }
        var segments = [Segment]()
        var elapsed = 0.0, duration = 0.0
        for line in text.components(separatedBy:.newlines) {
            if line.hasPrefix("#EXTINF:") {
                duration = Double(line.dropFirst(8).prefix { $0 != "," }) ?? 0
            } else if duration > 0, !line.isEmpty, !line.hasPrefix("#"),
                      let link = URL(string:line,relativeTo:url)?.absoluteURL {
                segments.append(Segment(url:link,start:elapsed))
                elapsed += duration
                duration = 0
            }
        }
        guard !segments.isEmpty else { throw Issue.unavailable }
        return try await Parts(header:HTTP.get(head,max:128_000),segments:segments)
    }

    func decode(_ segment: Segment, skipping: Double) async throws -> AVAudioPCMBuffer {
        let body = try await HTTP.get(segment.url,max:1_000_000)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString+".mp4")
        try (header + body).write(to:file)
        defer { try? FileManager.default.removeItem(at:file) }
        let audio = try AVAudioFile(forReading:file)
        let rate = audio.processingFormat.sampleRate
        guard audio.length > 0, audio.length < Int64(rate*35) else { throw Issue.audio }
        if skipping > 0 { audio.framePosition = min(audio.length-1,Int64(skipping*rate)) }
        guard let pcm = AVAudioPCMBuffer(pcmFormat:audio.processingFormat,frameCapacity:AVAudioFrameCount(audio.length)) else { throw Issue.audio }
        try audio.read(into:pcm)
        guard pcm.frameLength > 0 else { throw Issue.audio }
        return pcm
    }
}

@MainActor
final class EqualizedAudio {
    let engine = AVAudioEngine()
    let node = AVAudioPlayerNode()
    let unit = AVAudioUnitEQ(numberOfBands:6)
    private var active = true
    private var pending = 0
    private var connected = false
    private var source: AVAudioFile?
    private var streaming: Task<Void,Never>?
    private(set) var listening = true
    var ended: () -> Void = {}
    var failed: () -> Void = {}
    var ready: () -> Void = {}

    init(_ values: [Float]) {
        engine.attach(node)
        engine.attach(unit)
        for (i,b) in unit.bands.enumerated() {
            b.filterType = .parametric
            b.frequency = Library.bands[i]
            b.bandwidth = 1.2
            b.bypass = false
        }
        update(values)
    }

    func update(_ values: [Float]) {
        for (i,b) in unit.bands.enumerated() { b.gain = values[i] }
        unit.globalGain = -max(0,values.max() ?? 0)*0.55
    }

    private func start(_ format: AVAudioFormat) throws {
        engine.connect(node,to:unit,format:format)
        engine.connect(unit,to:engine.mainMixerNode,format:format)
        try engine.start()
        connected = true
    }

    func open(_ url: URL, at: Double) throws {
        if url.isFileURL {
            let f = try AVAudioFile(forReading:url)
            source = f
            let offset = min(max(0,Int64(at*f.processingFormat.sampleRate)),max(0,f.length-1))
            guard f.length > 0, f.length-offset < Int64(UInt32.max) else { throw Issue.audio }
            try start(f.processingFormat)
            node.scheduleSegment(f,startingFrame:offset,frameCount:AVAudioFrameCount(f.length-offset),at:nil,
                                 completionCallbackType:.dataPlayedBack) { [weak self] _ in
                Task { @MainActor in if self?.active == true { self?.ended() } }
            }
            if listening { node.play() }
            ready()
            return
        }
        streaming = Task {
            do {
                let parts = try await Parts.read(url)
                let first = parts.segments.lastIndex { $0.start <= at } ?? 0
                for i in first..<parts.segments.count {
                    while pending >= 2 || !listening { try await Task.sleep(nanoseconds:120_000_000) }
                    try Task.checkCancellation()
                    let segment = parts.segments[i]
                    let buffer = try await parts.decode(segment,skipping:max(0,at-segment.start))
                    try Task.checkCancellation()
                    if !connected { try start(buffer.format) }
                    let last = i == parts.segments.count-1
                    pending += 1
                    node.scheduleBuffer(buffer,completionCallbackType:.dataPlayedBack) { [weak self] _ in
                        Task { @MainActor in
                            guard let self = self, self.active else { return }
                            self.pending -= 1
                            if last { self.ended() }
                        }
                    }
                    if listening && !node.isPlaying { node.play() }
                    if i == first { ready() }
                }
            } catch {
                if active && !Task.isCancelled { failed() }
            }
        }
    }

    var time: Double {
        guard let last = node.lastRenderTime, let value = node.playerTime(forNodeTime:last), value.sampleRate > 0 else { return 0 }
        return max(0,Double(value.sampleTime)/value.sampleRate)
    }

    func setPlaying(_ play: Bool) {
        listening = play
        guard connected else { return }
        if play {
            do {
                if !engine.isRunning { try engine.start() }
                node.play()
            } catch { failed() }
        } else { node.pause() }
    }

    func stop() {
        active = false
        streaming?.cancel()
        streaming = nil
        node.stop()
        engine.stop()
    }
}
