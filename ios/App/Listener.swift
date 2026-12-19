import AVFoundation
@preconcurrency import Speech

/// Apple's speech recognition, on the iPhone itself where the language allows it.
struct Listener: Ears {
    static func allowed() async -> Bool {
        await withCheckedContinuation { c in SFSpeechRecognizer.requestAuthorization { c.resume(returning: $0 == .authorized) } }
    }

    func words(_ samples: [Int16]) async throws -> String {
        guard SFSpeechRecognizer.authorizationStatus() == .authorized,
              let recognizer = SFSpeechRecognizer() ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US")),
              recognizer.isAvailable,
              let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false),
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count * 2)),
              let out = buffer.floatChannelData?[0] else { throw Failure.other }
        // 8 to 16 kHz, the rate speech recognition is made for
        for (i, s) in samples.enumerated() {
            let next = i + 1 < samples.count ? samples[i + 1] : s
            out[i * 2] = Float(s) / 32768
            out[i * 2 + 1] = (Float(s) + Float(next)) / 65536
        }
        buffer.frameLength = buffer.frameCapacity

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = recognizer.supportsOnDeviceRecognition
        request.shouldReportPartialResults = false
        request.addsPunctuation = true
        request.append(buffer)
        request.endAudio()

        let once = Once()
        return try await withCheckedThrowingContinuation { (c: CheckedContinuation<String, Error>) in
            let task = recognizer.recognitionTask(with: request) { result, error in
                if let result, result.isFinal {
                    once.run { c.resume(returning: result.bestTranscription.formattedString) }
                } else if let error = error as NSError? {
                    // 1110: no speech in it
                    once.run { c.resume(throwing: error.code == 1110 ? Failure.noWords : Failure.other) }
                }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 9) {
                once.run { task.cancel(); c.resume(throwing: Failure.other) }
            }
        }
    }
}

private final class Once: @unchecked Sendable {
    private let lock = NSLock()
    private var done = false
    func run(_ f: () -> Void) {
        if lock.withLock({ defer { done = true }; return !done }) { f() }
    }
}
