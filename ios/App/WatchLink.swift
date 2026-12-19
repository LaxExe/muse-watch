// Bluetooth to the watch, on the connection the iPhone already holds for Nothing X.
// Based on BLELink.swift of fmctools/companion (MIT, Kit/Wire/LICENSE.txt).
import CoreBluetooth
import Foundation

enum LinkError: Error { case off, denied, noWatch, notAWatch, dropped }

final class WatchLink: NSObject, Link, @unchecked Sendable {
    private static let service = CBUUID(string: "FFF0")
    private static let needed = [Uuid.cmdWrite, Uuid.cmdNotify, Uuid.shellWrite, Uuid.shellNotify]
    private static let notifies = [Uuid.cmdNotify, Uuid.shellNotify]

    private var central: CBCentralManager!
    private var watch: CBPeripheral?
    private var chars: [String: CBCharacteristic] = [:]
    private var pendingServices = 0
    private var step: CheckedContinuation<Void, Error>?
    private var dropWaiters: [CheckedContinuation<Void, Never>] = []
    private var up = false
    private let lock = NSLock()
    private var handler: (@Sendable (String, Data) -> Void)?

    @MainActor var id: UUID? { watch?.identifier }

    override init() {
        super.init()
        var options: [String: Any] = [:]
        #if os(iOS)
        // iOS may end the app in the background and start it again for the watch
        options[CBCentralManagerOptionRestoreIdentifierKey] = "muse-watch"
        #endif
        central = CBCentralManager(delegate: self, queue: .main, options: options)
    }

    /// Waits, for hours if it must, until the watch is there. `known`: the watch of last time.
    @MainActor func connect(known: UUID?) async throws {
        while central.state != .poweredOn { try await wait() }
        // `known` comes back from iOS even when it is out of reach: the connect then waits for it
        guard let p = central.retrieveConnectedPeripherals(withServices: [Self.service]).first
            ?? known.flatMap({ central.retrievePeripherals(withIdentifiers: [$0]).first }) else { throw LinkError.noWatch }
        watch = p
        chars = [:]
        p.delegate = self
        central.connect(p)
        try await wait()
        up = true
    }

    /// Returns when the connection is gone.
    @MainActor func dropped() async {
        if up { await withCheckedContinuation { dropWaiters.append($0) } }
    }

    @MainActor func disconnect() {
        if let watch { central.cancelPeripheralConnection(watch) }
        ended()
    }

    func onNotify(_ handler: @escaping @Sendable (String, Data) -> Void) { lock.withLock { self.handler = handler } }

    @MainActor func write(_ uuid: String, _ data: Data) async throws {
        try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
            guard up, let watch, let ch = chars[uuid], step == nil else { return c.resume(throwing: LinkError.dropped) }
            if data.count > watch.maximumWriteValueLength(for: .withoutResponse) || !ch.properties.contains(.writeWithoutResponse) {
                step = c
                watch.writeValue(data, for: ch, type: .withResponse)
            } else {
                watch.writeValue(data, for: ch, type: .withoutResponse)
                c.resume()
            }
        }
    }

    @MainActor private func wait() async throws {
        try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
            step?.resume(throwing: LinkError.dropped)
            step = c
        }
    }

    private func finish(_ error: Error? = nil) {
        let s = step
        step = nil
        if let error { s?.resume(throwing: error) } else { s?.resume() }
    }

    private func ended() {
        up = false
        finish(LinkError.dropped)
        dropWaiters.forEach { $0.resume() }
        dropWaiters = []
    }
}

// every callback comes on the main queue
extension WatchLink: CBCentralManagerDelegate, CBPeripheralDelegate {
    #if os(iOS)
    func centralManager(_ c: CBCentralManager, willRestoreState dict: [String: Any]) {}
    #endif

    func centralManagerDidUpdateState(_ c: CBCentralManager) {
        switch c.state {
        case .poweredOn: finish()
        case .unauthorized, .unsupported: ended2(LinkError.denied)
        default: ended2(LinkError.off)
        }
    }

    private func ended2(_ e: Error) {
        finish(e)
        ended()
    }

    func centralManager(_ c: CBCentralManager, didConnect p: CBPeripheral) { p.discoverServices(nil) }
    func centralManager(_ c: CBCentralManager, didFailToConnect p: CBPeripheral, error: Error?) { finish(LinkError.noWatch) }
    func centralManager(_ c: CBCentralManager, didDisconnectPeripheral p: CBPeripheral, error: Error?) { ended() }

    func peripheral(_ p: CBPeripheral, didDiscoverServices error: Error?) {
        let services = p.services ?? []
        guard error == nil, !services.isEmpty else { return finish(LinkError.notAWatch) }
        pendingServices = services.count
        services.forEach { p.discoverCharacteristics(nil, for: $0) }
    }

    func peripheral(_ p: CBPeripheral, didDiscoverCharacteristicsFor s: CBService, error: Error?) {
        for c in s.characteristics ?? [] {
            if let name = Self.needed.first(where: { CBUUID(string: $0) == c.uuid }) { chars[name] = c }
        }
        pendingServices -= 1
        guard pendingServices == 0 else { return }
        guard chars.count == Self.needed.count else { return finish(LinkError.notAWatch) }
        Self.notifies.compactMap { chars[$0] }.forEach { p.setNotifyValue(true, for: $0) }
    }

    func peripheral(_ p: CBPeripheral, didUpdateNotificationStateFor c: CBCharacteristic, error: Error?) {
        if error != nil { return finish(LinkError.notAWatch) }
        if !up, Self.notifies.compactMap({ chars[$0] }).allSatisfy(\.isNotifying) { finish() }
    }

    func peripheral(_ p: CBPeripheral, didUpdateValueFor c: CBCharacteristic, error: Error?) {
        guard let value = c.value, let name = Self.needed.first(where: { CBUUID(string: $0) == c.uuid }) else { return }
        lock.withLock { handler }?(name, value)
    }

    func peripheral(_ p: CBPeripheral, didWriteValueFor c: CBCharacteristic, error: Error?) { finish(error) }
}
