import Foundation
import Network

/// One encrypted line-by-line conversation with a mail server.
public protocol Talk: Sendable {
    func write(_ data: Data) async throws
    /// The next line, without its CRLF.
    func line() async throws -> String
    func bytes(_ count: Int) async throws -> Data
    func close()
}

/// Mail through Gmail with an app password: SMTP to send, IMAP to read Muse's full answers.
public struct Gmail: Post {
    public struct Setup: Sendable, Equatable {
        public var address: String, password: String, muse: String, fullReplies: Bool
        public init(address: String, password: String, muse: String, fullReplies: Bool) {
            self.address = address.trimmingCharacters(in: .whitespacesAndNewlines)
            // Google shows it in groups of four
            self.password = String(password.filter { !$0.isWhitespace })
            self.muse = muse.trimmingCharacters(in: .whitespacesAndNewlines)
            self.fullReplies = fullReplies
        }
    }

    public static let subject = "Watch"
    public static let smtp = "smtp.gmail.com", smtpPort: UInt16 = 465
    public static let imap = "imap.gmail.com", imapPort: UInt16 = 993

    private let setup: @Sendable () -> Setup
    private let dial: @Sendable (String, UInt16) async throws -> Talk

    public init(setup: @escaping @Sendable () -> Setup,
                dial: @escaping @Sendable (String, UInt16) async throws -> Talk = { try await TLSTalk.dial($0, $1) }) {
        (self.setup, self.dial) = (setup, dial)
    }

    // MARK: send

    /// Signs in and leaves again, to check the password.
    public func check() async throws {
        let t = try await hello(setup())
        defer { t.close() }
        try await t.write(Data("QUIT\r\n".utf8))
    }

    /// Never tried twice: after the text is out, a lost answer may still mean it was sent.
    public func send(_ text: String) async throws {
        let s = setup()
        guard Self.plain(s.muse) else { throw Failure.other }
        let t = try await hello(s)
        defer { t.close() }
        _ = try await say(t, "MAIL FROM:<\(s.address)>", expect: 250)
        _ = try await say(t, "RCPT TO:<\(s.muse)>", expect: 250)
        _ = try await say(t, "DATA", expect: 354)
        try await t.write(Self.message(text, from: s.address, to: s.muse))
        guard try await reply(t) == 250 else { throw Failure.other }
        try? await t.write(Data("QUIT\r\n".utf8))
    }

    private func hello(_ s: Setup) async throws -> Talk {
        guard Self.plain(s.address), !s.password.isEmpty else { throw Failure.signIn }
        let t = try await dial(Self.smtp, Self.smtpPort)
        do {
            guard try await reply(t) == 220 else { throw Failure.other }
            _ = try await say(t, "EHLO muse-watch", expect: 250)
            let login = Data("\0\(s.address)\0\(s.password)".utf8).base64EncodedString()
            try await t.write(Data("AUTH PLAIN \(login)\r\n".utf8))
            let code = try await reply(t)
            guard code == 235 else { throw (530...535).contains(code) ? Failure.signIn : Failure.other }
            return t
        } catch {
            t.close()
            throw error
        }
    }

    private func say(_ t: Talk, _ command: String, expect: Int) async throws {
        try await t.write(Data((command + "\r\n").utf8))
        guard try await reply(t) == expect else { throw Failure.other }
    }

    /// The code of an SMTP reply; `250-` lines go on, `250 ` ends it.
    private func reply(_ t: Talk) async throws -> Int {
        while true {
            let l = try await t.line()
            guard l.count >= 3, let code = Int(l.prefix(3)) else { throw Failure.other }
            if l.dropFirst(3).first != "-" { return code }
        }
    }

    /// An address that cannot smuggle in another command or header.
    static func plain(_ a: String) -> Bool {
        a.range(of: #"^[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+$"#, options: .regularExpression) != nil
    }

    static func message(_ text: String, from: String, to: String) -> Data {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "EEE, dd MMM yyyy HH:mm:ss Z"
        // base64: no line too long, none that is a lone dot
        let body = Data(text.utf8).base64EncodedString(options: [.lineLength76Characters, .endLineWithCarriageReturn, .endLineWithLineFeed])
        return Data(["From: <\(from)>", "To: <\(to)>", "Subject: \(subject)", "Date: \(f.string(from: Date()))",
                     "Message-ID: <\(UUID().uuidString)@muse-watch>", "MIME-Version: 1.0",
                     "Content-Type: text/plain; charset=utf-8", "Content-Transfer-Encoding: base64", "", body, ".", ""]
            .joined(separator: "\r\n").utf8)
    }

    // MARK: read

    public func latest() async throws -> Letter? {
        let s = setup()
        guard s.fullReplies else { return nil }
        guard Self.plain(s.address), Self.plain(s.muse), !s.password.isEmpty else { throw Failure.signIn }
        let domain = s.muse.split(separator: "@")[1].lowercased()
        let t = try await dial(Self.imap, Self.imapPort)
        defer { t.close() }
        _ = try await t.line()
        let quoted = s.password.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
        guard try await ask(t, "a1", "LOGIN \"\(s.address)\" \"\(quoted)\"").ok else { throw Failure.signIn }
        // EXAMINE: looks without changing anything, not even "read"
        guard try await ask(t, "a2", "EXAMINE INBOX").ok else { throw Failure.other }
        let found = try await ask(t, "a3", "UID SEARCH FROM \"\(domain)\" SUBJECT \"Watch reply\"")
        guard found.ok else { throw Failure.other }
        let ids = found.lines.filter { $0.hasPrefix("* SEARCH") }.flatMap { $0.split(separator: " ").compactMap { Int($0) } }
        // the search matches parts of words: the sender is checked again here
        for id in ids.sorted(by: >).prefix(3) {
            let got = try await ask(t, "f\(id)", "UID FETCH \(id) BODY.PEEK[]<0.200000>")
            guard got.ok, let raw = got.literal else { continue }
            let mail = Mail(raw)
            if mail.sender.hasSuffix("@" + domain) { return Letter(id: "\(id)", text: mail.text) }
        }
        return nil
    }

    private func ask(_ t: Talk, _ tag: String, _ command: String) async throws -> (ok: Bool, lines: [String], literal: Data?) {
        try await t.write(Data("\(tag) \(command)\r\n".utf8))
        var lines: [String] = [], literal: Data?
        while true {
            let l = try await t.line()
            if l.hasPrefix(tag + " ") { return (l.hasPrefix(tag + " OK"), lines, literal) }
            lines.append(l)
            if l.hasSuffix("}"), let open = l.lastIndex(of: "{"), let n = Int(l[l.index(after: open)...].dropLast()) {
                guard n <= 250_000 else { throw Failure.other }
                literal = try await t.bytes(n)
            }
        }
    }
}

/// As much of a received email as the watch needs: who sent it and its text.
struct Mail {
    let sender: String, text: String

    init(_ raw: Data) {
        // one character per byte, so that offsets and encodings stay right until the charset is known
        let s = String(decoding: raw.map { UInt16($0) }, as: UTF16.self).replacingOccurrences(of: "\r\n", with: "\n")
        let (head, _) = Self.split(s)
        let from = head["from"] ?? ""
        if let a = from.lastIndex(of: "<"), let b = from[a...].firstIndex(of: ">") {
            sender = from[from.index(after: a)..<b].lowercased()
        } else {
            sender = from.trimmingCharacters(in: .whitespaces).lowercased()
        }
        let parts = Self.parts(s, depth: 0)
        text = parts.first { !$0.html }?.text ?? parts.first.map { Self.strip($0.text) } ?? ""
    }

    private static func split(_ s: String) -> ([String: String], String) {
        guard let gap = s.range(of: "\n\n") else { return ([:], s) }
        var head: [String: String] = [:]
        let unfolded = s[..<gap.lowerBound].replacingOccurrences(of: "\n[ \t]+", with: " ", options: .regularExpression)
        for l in unfolded.components(separatedBy: "\n") {
            guard let c = l.firstIndex(of: ":") else { continue }
            let name = l[..<c].lowercased()
            if head[name] == nil { head[name] = l[l.index(after: c)...].trimmingCharacters(in: .whitespaces) }
        }
        return (head, String(s[gap.upperBound...]))
    }

    private static func value(_ name: String, in header: String) -> String? {
        guard let r = header.range(of: "\(name)=(\"[^\"]*\"|[^;\\s]+)", options: [.regularExpression, .caseInsensitive]) else { return nil }
        return header[r].dropFirst(name.count + 1).trimmingCharacters(in: CharacterSet(charactersIn: "\""))
    }

    private static func parts(_ s: String, depth: Int) -> [(html: Bool, text: String)] {
        let (head, body) = split(s.hasPrefix("\n") ? "X: \n" + s : s)
        let type = head["content-type"] ?? "text/plain", kind = type.lowercased()
        if kind.hasPrefix("multipart/"), depth < 6, let mark = value("boundary", in: type) {
            return ("\n" + body).components(separatedBy: "\n--" + mark).dropFirst().filter { !$0.hasPrefix("--") }
                .flatMap { parts(String($0.drop { $0 != "\n" }.dropFirst()), depth: depth + 1) }
        }
        guard kind.hasPrefix("text/plain") || kind.hasPrefix("text/html"),
              !(head["content-disposition"] ?? "").lowercased().hasPrefix("attachment") else { return [] }
        let bytes: Data
        switch (head["content-transfer-encoding"] ?? "").lowercased() {
        case "base64": bytes = Data(base64Encoded: body, options: .ignoreUnknownCharacters) ?? Data()
        case "quoted-printable": bytes = unquote(body)
        default: bytes = Data(body.utf16.map { UInt8(truncatingIfNeeded: $0) })
        }
        let charset = (value("charset", in: type) ?? "utf-8").lowercased()
        let latin = charset.hasPrefix("iso-8859") || charset.hasPrefix("windows-125")
        let text = latin ? String(data: bytes, encoding: .windowsCP1252) : nil
        return [(kind.hasPrefix("text/html"), text ?? String(decoding: bytes, as: UTF8.self))]
    }

    private static func unquote(_ s: String) -> Data {
        let b = s.utf16.map { UInt8(truncatingIfNeeded: $0) }
        var out = Data(), i = 0
        while i < b.count {
            if b[i] == UInt8(ascii: "="), i + 1 < b.count {
                if b[i + 1] == 10 { i += 2; continue }
                if i + 2 < b.count, let v = UInt8(String(decoding: b[i + 1...i + 2], as: UTF8.self), radix: 16) {
                    out.append(v); i += 3; continue
                }
            }
            out.append(b[i]); i += 1
        }
        return out
    }

    private static func strip(_ html: String) -> String {
        var s = html.replacingOccurrences(of: "\r", with: "").replacingOccurrences(of: "\n", with: " ")
        for (find, put) in [("(?s)<(style|script|head)[ >].*?</\\1>", ""), ("<li[^>]*>", "\n- "), ("<br[^>]*>|</(div|tr|h[1-6])>", "\n"),
                            ("</(p|ul|ol)>", "\n\n"), ("<[^>]+>", ""), ("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"),
                            ("&quot;", "\""), ("&#39;|&apos;|&rsquo;", "'"), ("&amp;", "&"), (" *\n *", "\n"), ("\n{3,}", "\n\n"), (" {2,}", " ")] {
            s = s.replacingOccurrences(of: find, with: put, options: [.regularExpression, .caseInsensitive])
        }
        return s.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

/// TLS over the Network framework, certificates checked by the system.
public final class TLSTalk: Talk, @unchecked Sendable {
    private let conn: NWConnection
    private var buffer = Data()
    private let timer: DispatchWorkItem

    /// The whole conversation must fit in the 20 s the watch waits.
    public static func dial(_ host: String, _ port: UInt16, seconds: Double = 10) async throws -> TLSTalk {
        let t = TLSTalk(host, port, seconds)
        do { try await t.open() } catch { t.close(); throw error }
        return t
    }

    private init(_ host: String, _ port: UInt16, _ seconds: Double) {
        let c = NWConnection(host: .init(host), port: .init(rawValue: port)!, using: .tls)
        conn = c
        timer = DispatchWorkItem { c.cancel() }
        DispatchQueue.global().asyncAfter(deadline: .now() + seconds, execute: timer)
    }

    private func open() async throws {
        let once = NSLock()
        nonisolated(unsafe) var done = false
        try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
            let end = { @Sendable (r: Result<Void, Error>) in
                if once.withLock({ defer { done = true }; return !done }) { c.resume(with: r) }
            }
            conn.stateUpdateHandler = { s in
                switch s {
                case .ready: end(.success(()))
                case .waiting, .failed: end(.failure(Failure.offline)) // no way to the server now
                case .cancelled: end(.failure(Failure.other))
                default: break
                }
            }
            conn.start(queue: .global())
        }
    }

    public func write(_ data: Data) async throws {
        try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
            conn.send(content: data, completion: .contentProcessed { $0 == nil ? c.resume() : c.resume(throwing: Failure.other) })
        }
    }

    private func more() async throws {
        let d: Data = try await withCheckedThrowingContinuation { c in
            conn.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, _, _ in
                if let data, !data.isEmpty { c.resume(returning: data) } else { c.resume(throwing: Failure.other) }
            }
        }
        buffer.append(d)
        guard buffer.count < 1_000_000 else { throw Failure.other }
    }

    public func line() async throws -> String {
        while true {
            if let nl = buffer.firstIndex(of: 10) {
                let l = buffer[buffer.startIndex..<nl]
                buffer = Data(buffer[(nl + 1)...])
                return String(decoding: l.last == 13 ? l.dropLast() : l, as: UTF8.self)
            }
            try await more()
        }
    }

    public func bytes(_ count: Int) async throws -> Data {
        while buffer.count < count { try await more() }
        defer { buffer = Data(buffer.dropFirst(count)) }
        return Data(buffer.prefix(count))
    }

    public func close() {
        timer.cancel()
        conn.cancel()
    }
}
