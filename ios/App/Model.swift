import Foundation
import Security
import SwiftUI
#if os(iOS)
import UIKit
#endif

@MainActor final class Model: ObservableObject {
    enum Watch: Equatable { case searching, connected, bluetoothOff, denied, noFirmware }

    @Published var watch = Watch.searching
    @Published var signedIn = Secrets.get("gmail") != nil
    @Published var speech = false
    @Published var status = ""
    @Published var busy = false

    private let link = WatchLink()
    private let gmail = Gmail(setup: {
        let d = UserDefaults.standard
        return .init(address: d.string(forKey: "gmail") ?? Model.gmail, password: Secrets.get("gmail") ?? "",
                     muse: d.string(forKey: "muse") ?? Model.muse, fullReplies: d.bool(forKey: "full"))
    })

    nonisolated static let muse = "your-agent@muse.ai"
    nonisolated static let gmail = "you@gmail.com"

    init() {
        Task { await stayConnected() }
    }

    func allowSpeech() async { speech = await Listener.allowed() }

    // MARK: the watch

    private func stayConnected() async {
        while true {
            do {
                try await link.connect(known: UserDefaults.standard.string(forKey: "watch").flatMap(UUID.init))
                try await talk()
                link.disconnect()
            } catch {
                link.disconnect()
                switch error {
                case LinkError.off: watch = .bluetoothOff
                case LinkError.denied: watch = .denied
                case is WireError: watch = .noFirmware
                default: watch = .searching
                }
            }
            try? await Task.sleep(for: .seconds(watch == .noFirmware ? 20 : 2))
        }
    }

    /// From connected to disconnected.
    private func talk() async throws {
        guard let id = link.id?.uuidString else { throw LinkError.noWatch }
        let cached = Secrets.get("watch-" + id)
        let session: KSession, secret: String
        do {
            (session, secret) = try await KSession.open(link: link, secretHex: cached)
        } catch where cached != nil && error is WireError {
            // a factory reset gives the watch a new key
            (session, secret) = try await KSession.open(link: link)
        }
        Secrets.set("watch-" + id, secret)
        UserDefaults.standard.set(id, forKey: "watch")
        watch = .connected
        let relay = Relay(channel: session, ears: Listener(), post: gmail,
                          seen: { new in
                              if let new { UserDefaults.standard.set(new, forKey: "seen") }
                              return UserDefaults.standard.string(forKey: "seen")
                          },
                          tell: { h in Task { @MainActor in self.show(h) } },
                          awake: { on in Task { @MainActor in self.stayAwake(on) } })
        let work = Task { await relay.run() }
        await link.dropped()
        work.cancel()
        watch = .searching
    }

    private func show(_ h: Happening) {
        switch h {
        case .listening: status = "Listening…"
        case .sending(let t): status = "Sending: \(t)"
        case .sent(let t): status = "Sent: \(t)"
        case .failed(let f): show(f)
        }
    }

    private func show(_ f: Failure) {
        switch f {
        case .noWords: status = "No words heard"
        case .signIn: status = "Sign in to Gmail again"
        case .offline: status = "No internet"
        case .other: status = speech ? "Not sent" : "Not sent. Is speech recognition allowed?"
        }
        signedIn = Secrets.get("gmail") != nil && f != .signIn
    }

    // MARK: background time

    #if os(iOS)
    private var background = UIBackgroundTaskIdentifier.invalid
    private var jobs = 0
    private func stayAwake(_ on: Bool) {
        jobs = max(0, jobs + (on ? 1 : -1))
        if on, background == .invalid {
            background = UIApplication.shared.beginBackgroundTask { [weak self] in self?.rest() }
        } else if jobs == 0 {
            rest()
        }
    }

    private func rest() {
        guard background != .invalid else { return }
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }
    #else
    private func stayAwake(_ on: Bool) {}
    #endif

    // MARK: Gmail

    /// Keeps the app password only if Gmail takes it.
    func signIn(_ password: String) async {
        busy = true
        defer { busy = false }
        Secrets.set("gmail", password)
        do {
            try await gmail.check()
            signedIn = true
            status = ""
        } catch {
            Secrets.set("gmail", nil)
            signedIn = false
            switch error as? Failure {
            case .signIn: status = "Gmail did not accept that. Check the address and the app password."
            case .offline: status = "No internet"
            default: status = "Could not reach Gmail. Try again."
            }
        }
    }

    func signOut() {
        Secrets.set("gmail", nil)
        signedIn = false
    }

    /// Sends a typed request, to try everything but the watch.
    func send(_ text: String) async {
        busy = true
        defer { busy = false }
        do {
            try await gmail.send(text)
            status = "Sent: \(text)"
        } catch { show(error as? Failure ?? .other) }
    }
}

/// The Gmail app password and the watch's key, in the Keychain of this iPhone only.
enum Secrets {
    private static func query(_ name: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "muse-watch", kSecAttrAccount as String: name]
    }

    static func get(_ name: String) -> String? {
        var out: AnyObject?
        let q = query(name).merging([kSecReturnData as String: true]) { $1 }
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return nil }
        return String(data: d, encoding: .utf8)
    }

    static func set(_ name: String, _ value: String?) {
        SecItemDelete(query(name) as CFDictionary)
        guard let value else { return }
        // readable while the iPhone is locked in a pocket
        SecItemAdd(query(name).merging([kSecValueData as String: Data(value.utf8),
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]) { $1 } as CFDictionary, nil)
    }
}
