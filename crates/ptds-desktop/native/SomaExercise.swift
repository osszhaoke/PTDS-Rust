import Foundation

/// The Mac engineering bundle includes this fictional producer only. It has
/// neither Bluetooth access nor a vendor runtime and never opens a database.
@main
struct SomaExercise {
    static func main() throws {
        let args = CommandLine.arguments
        guard args.count == 7, args[5].count == 32, args[5].allSatisfy({ $0.isHexDigit }), UInt64(args[6]) != nil, ["band-a","band-b"].contains(args[1]),
              ["valid","invalid"].contains(args[2]), UUID(uuidString: args[3]) != nil ||
              (args[3].count == 32 && args[3].allSatisfy({ $0.isHexDigit })) else { exit(2) }
        let controls = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        let mode = (try? String(contentsOf: controls.appendingPathComponent(args[1] + ".mode"), encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "live"
        guard ["live", "cached", "invalid","slow"].contains(mode) else { exit(2) }
        let previous = controls.appendingPathComponent([args[1], args[5], args[6], "packet"].joined(separator: "."))
        if mode == "cached" {
            let bytes = (try? Data(contentsOf: previous)) ?? Data("PTDS-SOMA-STALE/1".utf8)
            FileHandle.standardOutput.write(bytes)
            return
        }
        if mode == "slow" { Thread.sleep(forTimeInterval: 6) }
        let valid = args[2] == "valid" && mode != "invalid"
        guard let sample = SomaReading(device: args[1], capture: args[3], received: args[4],
                                       reported: valid ? (args[1] == "band-a" ? 97 : 98) : nil,
                                       unit: "percent", quality: valid ? "raw" : "zeroUnclassified") else { exit(3) }
        let bytes = try JSONEncoder().encode(sample)
        if valid { try bytes.write(to: previous, options: .atomic) }
        FileHandle.standardOutput.write(bytes)
    }
}
