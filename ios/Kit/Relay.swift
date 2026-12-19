import Foundation

/// Why a request did not reach Muse. The raw value is the code the watch shows (PROTOCOL.md).
public enum Failure: UInt8, Error {
    case noWords = 1, signIn, offline, other
}

public protocol Ears: Sendable {
    /// The words in 8 kHz speech.
    func words(_ samples: [Int16]) async throws -> String
}

public struct Letter: Equatable, Sendable {
    public let id: String
    public let text: String
    public init(id: String, text: String) { (self.id, self.text) = (id, text) }
}

public protocol Post: Sendable {
    func send(_ text: String) async throws
    /// Muse's newest full answer, if the user lets the app read them.
    func latest() async throws -> Letter?
}

public enum Happening: Sendable {
    case listening, sending(String), sent(String), failed(Failure)
}

/// The iPhone's half of PROTOCOL.md: speech in, an email to Muse out, the outcome back to the watch.
public actor Relay {
    private let channel: Channel, ears: Ears, post: Post
    private let seen: @Sendable (String?) -> String?
    private let tell: @Sendable (Happening) -> Void
    private let awake: @Sendable (Bool) -> Void

    private var recording: Recording?
    /// The request being worked on or done, and what the watch was told about it.
    private var last: (id: UInt8, answer: Data?, cancelled: Bool)?
    private var letter: Letter?
    private var line: Task<Void, Error>?

    /// - seen: stores the id of the letter that was opened (nil only reads it).
    /// - awake: true while work must go on in the background.
    public init(channel: Channel, ears: Ears, post: Post, seen: @escaping @Sendable (String?) -> String?,
                tell: @escaping @Sendable (Happening) -> Void = { _ in },
                awake: @escaping @Sendable (Bool) -> Void = { _ in }) {
        (self.channel, self.ears, self.post) = (channel, ears, post)
        (self.seen, self.tell, self.awake) = (seen, tell, awake)
    }

    /// Until cancelled.
    public func run() async {
        while !Task.isCancelled {
            if let m = try? await channel.recv(timeout: .seconds(30)) { handle([UInt8](m)) }
        }
    }

    func handle(_ m: [UInt8]) {
        guard m.count >= 2, m[0] == UInt8(ascii: "M") else { return }
        switch (m[1], m.count) {
        case (UInt8(ascii: "s"), 3):
            recording = Recording(id: m[2])
            last = nil
            tell(.listening)
        case (UInt8(ascii: "a"), 6...) where recording?.id == m[2]:
            recording?.add(UInt16(m[3]) | UInt16(m[4]) << 8, Data(m[5...]))
        case (UInt8(ascii: "e"), 5):
            finish(m[2], UInt16(m[3]) | UInt16(m[4]) << 8)
        case (UInt8(ascii: "c"), 3):
            if recording?.id == m[2] { recording = nil }
            if last?.id == m[2] { last?.cancelled = true }
        case (UInt8(ascii: "r"), 2):
            Task { await deliver() }
        case (UInt8(ascii: "v"), 3):
            if let letter, Self.mid(letter) == m[2] { _ = seen(letter.id) }
        default: break
        }
    }

    private func finish(_ id: UInt8, _ count: UInt16) {
        if let last, last.id == id {
            // the same request again: never a second email
            if let answer = last.answer { Task { try? await say([answer]) } }
            return
        }
        let samples = recording?.id == id ? recording?.samples(count: count) : nil
        recording = nil
        last = (id, nil, false)
        awake(true)
        Task {
            let answer: Data
            do {
                guard let samples else { throw Failure.other }
                let text = try await ears.words(samples).trimmingCharacters(in: .whitespacesAndNewlines)
                guard !text.isEmpty else { throw Failure.noWords }
                // the watch gave up meanwhile and said so: an email now would surprise the user
                guard last?.id == id, last?.cancelled == false else { throw CancellationError() }
                tell(.sending(text))
                try await post.send(text)
                tell(.sent(text))
                answer = Data([UInt8(ascii: "M"), UInt8(ascii: "k"), id])
            } catch is CancellationError {
                return awake(false)
            } catch {
                let why = error as? Failure ?? .other
                tell(.failed(why))
                answer = Data([UInt8(ascii: "M"), UInt8(ascii: "f"), id, why.rawValue])
            }
            if last?.id == id { last?.answer = answer }
            try? await say([answer])
            awake(false)
        }
    }

    private func deliver() async {
        awake(true)
        defer { awake(false) }
        guard let new = try? await post.latest() else { return }
        letter = new
        try? await say(Self.pages(new, unread: seen(nil) != new.id))
    }

    /// One batch at a time: replies from the watch carry no request id.
    private func say(_ messages: [Data]) async throws {
        let before = line
        let mine = Task {
            _ = await before?.result
            for m in messages { try await channel.send(m) }
        }
        line = mine
        try await mine.value
    }

    static func mid(_ l: Letter) -> UInt8 { UInt8(crc32(Data(l.id.utf8)) & 0xFF) }

    static func pages(_ l: Letter, unread: Bool) -> [Data] {
        let text = Data(forWatch(l.text).utf8), mid = mid(l)
        guard !text.isEmpty else { return [] }
        var head = Data([UInt8(ascii: "M"), UInt8(ascii: "n"), mid, unread ? 1 : 0])
        head.le(UInt16(text.count))
        return [head] + stride(from: 0, to: text.count, by: 123).map { at in
            var m = Data([UInt8(ascii: "M"), UInt8(ascii: "t"), mid])
            m.le(UInt16(at))
            return m + text[at..<min(at + 123, text.count)]
        }
    }

    /// What the watch's font can show, at most 4096 bytes, without the quoted mail under a reply.
    static func forWatch(_ raw: String) -> String {
        var lines: [String] = []
        for line in raw.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n") {
            let t = line.trimmingCharacters(in: .whitespaces)
            if t.hasPrefix("________") || t.hasPrefix("-----Original Message") || (t.hasPrefix("On ") && t.hasSuffix("wrote:")) { break }
            lines.append(line)
        }
        let swaps: [Character: String] = ["\u{2013}": "-", "\u{2014}": "-", "\u{2012}": "-", "\u{2011}": "-", "\u{2212}": "-",
                                          "\u{2018}": "'", "\u{00A0}": " ", "\u{202F}": " ", "\t": " "]
        var out = ""
        for c in lines.joined(separator: "\n") {
            if let s = swaps[c] { out += s; continue }
            let known = { (s: String) in s.unicodeScalars.allSatisfy { v in
                v == "\n" || (0x20...0x7E).contains(v.value) || (0xA1...0xFF).contains(v.value) || "\u{2019}\u{201C}\u{201D}\u{2022}\u{2026}".unicodeScalars.contains(v)
            } }
            let one = String(c).precomposedStringWithCanonicalMapping
            if known(one) { out += one; continue }
            let plain = one.folding(options: .diacriticInsensitive, locale: nil)
            if known(plain) { out += plain } // anything else (emoji) is left out
        }
        out = out.trimmingCharacters(in: .whitespacesAndNewlines)
        let more = "... (more in Gmail)"
        if out.utf8.count > 4096 {
            while out.utf8.count > 4096 - more.utf8.count { out.removeLast() }
            out += more
        }
        return out
    }
}
