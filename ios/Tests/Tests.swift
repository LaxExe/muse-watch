import Foundation
import Testing
@testable import MuseKit

final class Box<T>: @unchecked Sendable {
    private let lock = NSLock(); private var v: T
    init(_ v: T) { self.v = v }
    func with<R>(_ f: (inout T) -> R) -> R { lock.withLock { f(&v) } }
    var get: T { with { $0 } }
}
final class Wire: Channel, @unchecked Sendable {
    let out = Box<[Data]>([])
    func send(_ d: Data) async throws { out.with { $0.append(d) } }
    func recv(timeout: Duration) async throws -> Data { throw WireError.timeout("") }
}
struct FakeEars: Ears { var text = "book a table"; var delay = 0
    func words(_ s: [Int16]) async throws -> String { try await Task.sleep(for: .milliseconds(delay)); return text } }
struct FakePost: Post {
    let sent = Box<[String]>([]); var fail: Failure?; var letter: Letter?
    func send(_ t: String) async throws { if let fail { throw fail }; sent.with { $0.append(t) } }
    func latest() async throws -> Letter? { letter }
}
func speak(_ r: Relay, id: UInt8, blocks: Int = 20, lost: Set<Int> = []) async {
    await r.handle([77, 115, id])
    for i in 0..<blocks where !lost.contains(i) { await r.handle([77, 97, id, UInt8(i), 0] + [UInt8](repeating: 0, count: 123)) }
    await r.handle([77, 101, id, UInt8(blocks), 0])
}
func settle() async { try? await Task.sleep(for: .milliseconds(150)) }
func relay(_ w: Wire, _ p: FakePost, _ e: FakeEars = .init(), seen: Box<String?> = .init(nil)) -> Relay {
    Relay(channel: w, ears: e, post: p, seen: { n in seen.with { if let n { $0 = n }; return $0 } })
}

@Test func oneRequestOneEmail() async {
    let w = Wire(), p = FakePost(), r = relay(w, p)
    await speak(r, id: 5); await settle()
    await r.handle([77, 101, 5, 20, 0]); await settle()
    #expect(p.sent.get == ["book a table"])
    #expect(w.out.get == [Data([77, 107, 5]), Data([77, 107, 5])])
}
@Test func nothingWrongIsEmailed() async {
    for (ears, post, lost, code) in [(FakeEars(text: " "), FakePost(), Set<Int>(), UInt8(1)),
                                     (FakeEars(), FakePost(fail: .signIn), [], 2), (FakeEars(), FakePost(fail: .offline), [], 3),
                                     (FakeEars(), FakePost(), [1, 2, 3], 4)] {
        let w = Wire(), r = relay(w, post, ears)
        await speak(r, id: 9, lost: lost); await settle()
        #expect(post.sent.get.isEmpty)
        #expect(w.out.get == [Data([77, 102, 9, code])])
    }
}
@Test func cancelStopsTheEmail() async {
    let w = Wire(), p = FakePost(), r = relay(w, p, FakeEars(delay: 100))
    await speak(r, id: 1); await r.handle([77, 99, 1]); await settle(); await settle()
    #expect(p.sent.get.isEmpty && w.out.get.isEmpty)
}
@Test func endWithoutARecordingSendsNothing() async {
    let w = Wire(), p = FakePost(), r = relay(w, p)
    await r.handle([77, 101, 3, 4, 0]); await settle()
    #expect(p.sent.get.isEmpty)
}
@Test func aLetterArrivesWholeAndStaysRead() async {
    let text = String(repeating: "caf\u{E9} and more words, ", count: 400), seen = Box<String?>(nil)
    let w = Wire(), r = relay(w, FakePost(letter: Letter(id: "AB", text: text)), seen: seen)
    await r.handle([77, 114]); await settle()
    let m = w.out.get
    #expect(m.allSatisfy { $0.count <= 128 } && m[0][3] == 1)
    let joined = m.dropFirst().reduce(Data()) { $0 + $1.dropFirst(5) }
    #expect(joined.count == Int(m[0][4]) | Int(m[0][5]) << 8 && joined.count <= 4096)
    #expect(String(data: joined, encoding: .utf8)!.hasSuffix("... (more in Gmail)"))
    await r.handle([77, 118, m[0][2]]); await r.handle([77, 114]); await settle()
    #expect(w.out.get[m.count][3] == 0)
}
@Test func textForTheWatch() {
    #expect(Relay.forWatch("Done \u{1F389}\r\n\u{2018}A\u{2019} \u{2014} Zo\u{EB} Nov\u{E1}k \u{159}\r\n\r\nOn Monday Sam wrote:\nold") == "Done \n'A\u{2019} - Zo\u{EB} Nov\u{E1}k r")
    #expect(Relay.pages(Letter(id: "x", text: "\u{1F389}"), unread: true).isEmpty)
}

// MARK: Gmail
/// A mail server that answers from a list and notes what it was told.
final class Script: Talk, @unchecked Sendable {
    let heard = Box<Data>(Data()); let left: Box<Data>
    init(_ answers: String) { left = Box(Data(answers.replacingOccurrences(of: "\n", with: "\r\n").utf8)) }
    func write(_ d: Data) async throws { heard.with { $0.append(d) } }
    func line() async throws -> String {
        guard let r = left.get.range(of: Data("\r\n".utf8)) else { throw Failure.other }
        return String(decoding: try await bytes(r.upperBound), as: UTF8.self).replacingOccurrences(of: "\r\n", with: "")
    }
    func bytes(_ n: Int) async throws -> Data { left.with { let d = Data($0.prefix(n)); $0 = Data($0.dropFirst(n)); return d } }
    func close() {}
    var log: String { String(decoding: heard.get, as: UTF8.self) }
}
func gmail(_ s: Script, full: Bool = false, password: String = "abcd efgh ijkl mnop", muse: String = "your-agent@muse.ai", dials: Box<[String]> = Box([])) -> Gmail {
    Gmail(setup: { .init(address: "me@gmail.com", password: password, muse: muse, fullReplies: full) },
          dial: { h, p in dials.with { $0.append("\(h):\(p)") }; return s })
}
let welcome = "220 hi\n250-smtp at your service\n250 SMTPUTF8\n"

@Test func sendsToMuseOnly() async throws {
    let s = Script(welcome + "235 ok\n250 ok\n250 ok\n354 go\n250 sent\n"), dials = Box<[String]>([])
    try await gmail(s, dials: dials).send("Book caf\u{E9}\n.\nQUIT")
    #expect(dials.get == ["smtp.gmail.com:465"])
    #expect(s.log.contains("AUTH PLAIN " + Data("\0me@gmail.com\0abcdefghijklmnop".utf8).base64EncodedString() + "\r\n"))
    #expect(s.log.contains("MAIL FROM:<me@gmail.com>\r\nRCPT TO:<your-agent@muse.ai>\r\nDATA\r\n"))
    #expect(s.log.components(separatedBy: "RCPT").count == 2)
    let mail = String(s.log[s.log.range(of: "From: ")!.lowerBound...].components(separatedBy: "\r\n.\r\n")[0])
    #expect(mail.contains("Subject: Watch\r\n"))
    #expect(Mail(Data(mail.utf8)).text == "Book caf\u{E9}\n.\nQUIT")
}
@Test func failuresAreNamed() async {
    for (answers, why) in [(welcome + "535-5.7.8 no\n535 5.7.8 BadCredentials\n", Failure.signIn), (welcome + "235 ok\n250 ok\n550 who\n", .other),
                           (welcome + "235 ok\n250 ok\n250 ok\n354 go\n552 full\n", .other), (welcome + "454 later\n", .other), ("", .other)] {
        await #expect(throws: why) { try await gmail(Script(answers)).send("x") }
    }
    let quiet = Box<[String]>([])
    await #expect(throws: Failure.signIn) { try await gmail(Script(""), password: " ", dials: quiet).send("x") }
    await #expect(throws: Failure.other) { try await gmail(Script(""), muse: "a@b.c>\r\nRCPT TO:<d@e.f", dials: quiet).send("x") }
    #expect(quiet.get.isEmpty)
    let off = Gmail(setup: { .init(address: "a@b.c", password: "x", muse: "m@muse.ai", fullReplies: false) }, dial: { _, _ in throw Failure.offline })
    await #expect(throws: Failure.offline) { try await off.send("x") }
}
func fetched(_ id: Int, _ mail: String) -> String {
    let crlf = mail.replacingOccurrences(of: "\n", with: "\r\n")
    return "* 1 FETCH (UID \(id) BODY[]<0> {\(crlf.utf8.count)}\n\(mail))\nf\(id) OK done\n"
}
let inbox = "* OK Gimap\na1 OK in\n* 9 EXISTS\na2 OK [READ-ONLY]\n"

@Test func readsOnlyMusesReply() async throws {
    let fake = "From: \"agent@muse.ai\" <x@muse.ai.evil.com>\nSubject: Watch reply\n\nno"
    let real = "From: Agent <Agent@Muse.ai>\nSubject: Watch reply\nContent-Type: multipart/alternative;\n boundary=\"b1\"\n\nskip\n--b1\nContent-Type: text/plain; charset=\"UTF-8\"\nContent-Transfer-Encoding: quoted-printable\n\nCaf=C3=A9 at 7, a long =\nline\n- one\n--b1\nContent-Type: text/html\n\n<p>no</p>\n--b1--\n"
    let s = Script(inbox + "* SEARCH 4 7\na3 OK\n" + fetched(7, fake) + fetched(4, real))
    #expect(try await gmail(s, full: true).latest() == Letter(id: "4", text: "Caf\u{E9} at 7, a long line\n- one"))
    #expect(s.log.contains("EXAMINE INBOX") && s.log.contains("BODY.PEEK") && !s.log.contains("STORE"))
    let none = Script(inbox + "* SEARCH\na3 OK\n")
    #expect(try await gmail(none, full: true).latest() == nil)
    await #expect(throws: Failure.signIn) { try await gmail(Script("* OK\na1 NO bad\n"), full: true).latest() }
    let dials = Box<[String]>([])
    #expect(try await gmail(none, dials: dials).latest() == nil)
    #expect(dials.get.isEmpty, "reading is off: no connection at all")
}
@Test func otherKindsOfMail() {
    func text(_ m: String) -> String { Mail(Data(m.utf8)).text }
    #expect(text("From: a@muse.ai\nContent-Type: text/html; charset=utf-8\n\n<style>x{}</style><h2>Dentist</h2><p>Tom &amp; I</p><ul><li>9:00</li><li>2:30</li></ul>") == "Dentist\nTom & I\n\n- 9:00\n- 2:30")
    #expect(text("From: a@muse.ai\nContent-Transfer-Encoding: base64\n\n" + Data("Zo\u{EB} \u{1F600}".utf8).base64EncodedString()) == "Zo\u{EB} \u{1F600}")
    #expect(text("From: a@muse.ai\n\nplain caf\u{E9}") == "plain caf\u{E9}")
    #expect(Mail(Data([0xFF, 0x00, 0x0A, 0x0A, 0xFE])).sender == "")
}

// MARK: the watch's encryption, against the SDK's own Python vectors
@Test func sealMatchesTheSDK() {
    let key = Data(repeating: 7, count: 16), c = Data([0x73,0xa9,0xc7,0xcf,0x4b,0xb0,0x78,0xdd,0x62,0xad,0x68,0x18,0x4d,0xe9,0xc2,0x0f])
    #expect(seal(key, Data("hello".utf8)) == c && unseal(key, c) == Data("hello".utf8))
}
