import Foundation

/// One recording from the watch: 30 ms blocks of 8 kHz mono IMA ADPCM, each with its own start state
/// (PROTOCOL.md; the watch's side is cmf_wp2_app::adpcm).
public struct Recording {
    public static let blockSamples = 240
    static let blockBytes = 3 + blockSamples / 2
    public let id: UInt8
    private var blocks: [UInt16: Data] = [:]

    public init(id: UInt8) { self.id = id }

    public mutating func add(_ seq: UInt16, _ block: Data) {
        if block.count == Self.blockBytes { blocks[seq] = Data(block) }
    }

    /// The speech, a lost block as silence; nil when too much is lost to trust the words.
    public func samples(count: UInt16) -> [Int16]? {
        let have = (0..<count).filter { blocks[$0] != nil }.count
        guard count > 0, (Int(count) - have) * 10 <= Int(count) else { return nil }
        return (0..<count).flatMap { blocks[$0].flatMap(Self.decode) ?? [Int16](repeating: 0, count: Self.blockSamples) }
    }

    private static let steps: [Int] = [
        7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97,
        107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796,
        876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871,
        5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623,
        27086, 29794, 32767,
    ]
    private static let moves = [-1, -1, -1, -1, 2, 4, 6, 8]

    static func decode(_ block: Data) -> [Int16]? {
        let b = [UInt8](block)
        guard b.count > 3, b[2] <= 88 else { return nil }
        var value = Int(Int16(bitPattern: UInt16(b[0]) | UInt16(b[1]) << 8)), index = Int(b[2])
        var out: [Int16] = []
        out.reserveCapacity((b.count - 3) * 2)
        for byte in b[3...] {
            for code in [Int(byte & 15), Int(byte >> 4)] {
                let step = steps[index]
                var diff = step >> 3
                if code & 4 != 0 { diff += step }
                if code & 2 != 0 { diff += step >> 1 }
                if code & 1 != 0 { diff += step >> 2 }
                value = min(max(value + (code & 8 != 0 ? -diff : diff), -32768), 32767)
                index = min(max(index + moves[code & 7], 0), 88)
                out.append(Int16(value))
            }
        }
        return out
    }
}
