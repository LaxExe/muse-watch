// phone <sim port> <service port> <mode>: ok, ask (not allowed yet), badkey, flaky (every 4th request gets no network)
import Foundation
import WireKit

setvbuf(stdout, nil, _IOLBF, 0)
let t0 = Date()
let args = CommandLine.arguments, service = args[2], mode = args[3]
let allowed = try String(contentsOfFile: "host.txt", encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines)

@MainActor final class Host: RPCHost {
    let state = RPCState(storage: KeyValueStore(root: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)))
    let notificationsAvailable = false
    var n = 0
    func grants(_ p: String) -> [String: Bool] { mode == "ask" ? [:] : ["http:" + allowed: true] }
    func ask(_ p: String, _ cap: String, write: Bool) { print("ASK", p, cap) }
    func osAllowed(_ c: String) -> Bool { true }
    func showText(_ p: String) -> Bool { false }
    func http(_ call: HTTPCall, package: String) async throws -> (code: Int, body: Data) {
        n += 1
        let t1 = Date()
        if mode == "flaky", n % 4 == 0 { throw RPCStatus.unavailable }
        var r = URLRequest(url: URL(string: "http://127.0.0.1:\(service)\(call.url.path)?\(call.url.query ?? "")")!, timeoutInterval: 6)
        r.httpMethod = call.method
        if !call.body.isEmpty { r.httpBody = call.body }
        r.setValue("Bearer " + (mode == "badkey" ? "nope" : String(repeating: "k", count: 32)), forHTTPHeaderField: "Authorization")
        let (d, a) = try await URLSession.shared.data(for: r)
        let code = (a as! HTTPURLResponse).statusCode
        if args.count > 4 { print(String(format: "%.2f (%.2f)", Date().timeIntervalSince(t0), Date().timeIntervalSince(t1)), terminator: " ") }
        print(call.method, call.url.path + "?" + (call.url.query ?? ""), call.body.count, "->", code)
        return (code, d)
    }
    func calendar(fromDay: Int, days: Int) async throws -> [CalendarEvent] { [] }
    func location() async throws -> LocationFix { throw RPCStatus.unavailable }
    func weather() async throws -> (now: WeatherNow, hours: WeatherHours?, days: [WeatherDay]) { throw RPCStatus.unavailable }
    func notifications(limit: Int) async throws -> [PhoneNotification] { [] }
    func battery() async throws -> (level: Int, charging: Bool) { (50, false) }
    func notify(_ p: String, _ a: PhoneAlert) async throws {}
    func reminders() async throws -> [PhoneReminder] { [] }
    func completeReminder(_ id: String) async throws {}
    func reminderLists() async throws -> [PhoneReminderList] { [] }
    func saveJob(_ p: String, _ j: RefreshJob) {}
    func deleteJob(_ p: String, _ id: Int) {}
}

let host = Host(), watch = SimChannel(port: UInt16(args[1])!)
while true {
    guard let m = try? await watch.recv(timeout: .seconds(30)) else { continue }
    // one at a time, in order, as RPCListener does
    for r in await answer(m, package: "muse-watch", host: host) ?? [] { try? await watch.send(r) }
}
