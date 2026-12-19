// The real watch app in the simulator (`../sim --tcp 7711`) talking to the iPhone's relay, with made-up ears and
// post: no email is sent. Prints what the iPhone would do.
import Foundation
import MuseKit

setvbuf(stdout, nil, _IOLBF, 0)
struct ToneEars: Ears {
    func words(_ s: [Int16]) async throws -> String {
        let turns = zip(s, s.dropFirst()).filter { ($0 < 0) != ($1 < 0) }.count
        return "heard \(s.count / 8) ms at \(turns * 8000 / 2 / max(s.count, 1)) Hz"
    }
}
struct PrintPost: Post {
    func send(_ t: String) async throws { print("EMAIL", t) }
    func latest() async throws -> Letter? { Letter(id: "demo", text: "Dentist \u{2014} Tuesday\n\n- 9:00 AM \u{1F600}\n- 2:30 PM\n\n" + String(repeating: "A long answer from Muse. ", count: 60) + "THE END") }
}
let relay = Relay(channel: SimChannel(port: 7711), ears: ToneEars(), post: PrintPost(),
                  seen: { if let s = $0 { print("OPENED", s) }; return nil }, tell: { print($0) })
await relay.run()
