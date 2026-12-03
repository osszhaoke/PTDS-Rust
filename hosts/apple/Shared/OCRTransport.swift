import Foundation
import CryptoKit
import ImageIO
import Darwin

typealias Object = [String: Any]
struct HostFailure: Error, CustomStringConvertible {
    let description: String
    init(_ code: String) { description = code }
}
func sha(_ data: Data) -> String { SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() }
func object(_ data: Data) throws -> Object {
    guard let result = try JSONSerialization.jsonObject(with: data) as? Object else { throw HostFailure("INVALID_OBJECT") }
    return result
}
func data(_ value: Object) throws -> Data { try JSONSerialization.data(withJSONObject: value, options: [.sortedKeys]) }
func text(_ o: Object, _ key: String) throws -> String {
    guard let s = o[key] as? String else { throw HostFailure("MISSING_" + key) }; return s
}
// Only one queue owns each pipe. Cancellation is an atomic flag; it never closes a live FD from another thread.
final class FramedChild {
    let process = Process()
    let input = Pipe(), output = Pipe()
    private let state = NSLock()
    private var cancelled = false
    private var inputClosed = false
    private let ownsGroup: Bool
    private(set) var terminal: Object?
    init(executable: String, arguments: [String], cwd: String, environment: [String: String], ownsGroup: Bool) throws {
        self.ownsGroup = ownsGroup
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments; process.environment = environment
        process.currentDirectoryURL = URL(fileURLWithPath: cwd)
        process.standardInput = input; process.standardOutput = output
        process.standardError = FileHandle.nullDevice // No raw model text in application logs.
        try process.run()
        for fd in [input.fileHandleForWriting.fileDescriptor, output.fileHandleForReading.fileDescriptor] {
            let flags = fcntl(fd, F_GETFL)
            guard flags >= 0, fcntl(fd, F_SETFL, flags | O_NONBLOCK) >= 0 else {
                process.terminate(); throw HostFailure("PIPE_SETUP")
            }
        }
    }
    func cancel() { state.lock(); cancelled = true; state.unlock() }
    func check() throws { state.lock(); let c = cancelled; state.unlock(); if c { throw HostFailure("CANCELLED") } }
    private func exact(_ count: Int, deadline: Date) throws -> Data {
        var bytes = [UInt8](repeating: 0, count: count); var offset = 0
        while offset < count {
            try check(); guard Date() < deadline else { throw HostFailure("PIPE_TIMEOUT") }
            let n = bytes.withUnsafeMutableBytes { ptr in Darwin.read(output.fileHandleForReading.fileDescriptor, ptr.baseAddress!.advanced(by: offset), count-offset) }
            if n == 0 { throw HostFailure("PIPE_EOF") }
            if n < 0 { guard errno == EAGAIN || errno == EINTR else { throw HostFailure("PIPE_READ") }; Thread.sleep(forTimeInterval: 0.005) }
            else { offset += n }
        }
        return Data(bytes)
    }
    func receive(timeout: TimeInterval = 10) throws -> Object {
        let end = Date().addingTimeInterval(timeout), head = try exact(4, deadline: end)
        let length = head.reduce(0) { ($0 << 8) | Int($1) }
        guard length > 0, length <= 24*1024*1024 else { throw HostFailure("FRAME_LIMIT") }
        return try object(exact(length, deadline: end))
    }
    func send(_ value: Object) throws {
        let body = try data(value)
        guard !body.isEmpty, body.count <= 10*1024*1024, !inputClosed else { throw HostFailure("FRAME_LIMIT") }
        let n = UInt32(body.count); var frame = Data([UInt8(n >> 24), UInt8((n >> 16) & 255), UInt8((n >> 8) & 255), UInt8(n & 255)])
        frame.append(body); var offset = 0; let end = Date().addingTimeInterval(5)
        while offset < frame.count {
            try check(); guard Date() < end else { throw HostFailure("DELIVERY_UNKNOWN") }
            let result = frame.withUnsafeBytes { Darwin.write(input.fileHandleForWriting.fileDescriptor, $0.baseAddress!.advanced(by: offset), frame.count-offset) }
            if result <= 0 { guard result < 0 && (errno == EAGAIN || errno == EINTR) else { throw HostFailure("DELIVERY_UNKNOWN") }; Thread.sleep(forTimeInterval: 0.005) }
            else { offset += result }
        }
    }
    func request(_ value: Object) throws -> Object {
        try send(value); let answer = try receive()
        if answer["event"] as? String == "ERROR" { throw HostFailure(try text(answer, "code")) }; return answer
    }
    private func groupAbsent() -> Bool {
        if !ownsGroup { return !process.isRunning }
        return kill(-process.processIdentifier, 0) == -1 && errno == ESRCH
    }
    // Bounded TERM/KILL, only the directly created process and its self-owned group.
    // Process termination and group absence are separate facts; forced cleanup never counts as normal.
    func finish(normal: Bool) throws -> Object {
        if let t = terminal { return t }
        if !inputClosed { try? input.fileHandleForWriting.close(); inputClosed = true }
        var actions = [String]()
        func wait(_ seconds: Double) {
            let end = Date().addingTimeInterval(seconds)
            while Date() < end && (process.isRunning || !groupAbsent()) { Thread.sleep(forTimeInterval: 0.01) }
        }
        let parentDeadline = Date().addingTimeInterval(normal ? 8 : 0.1)
        while process.isRunning && Date() < parentDeadline { Thread.sleep(forTimeInterval:0.01) }
        if process.isRunning || !groupAbsent() {
            // Worker sets its own group before imports. Never signal the parent's inherited group.
            if ownsGroup && (getpgid(process.processIdentifier) == process.processIdentifier || !process.isRunning) {
                _ = kill(-process.processIdentifier, SIGTERM)
            } else if process.isRunning { process.terminate() }
            actions.append("TERM"); wait(0.25)
        }
        if process.isRunning || !groupAbsent() {
            if ownsGroup && (getpgid(process.processIdentifier) == process.processIdentifier || !process.isRunning) { _ = kill(-process.processIdentifier, SIGKILL) }
            else if process.isRunning { _ = kill(process.processIdentifier, SIGKILL) }
            actions.append("KILL"); wait(3)
        }
        let ended = !process.isRunning, absent = groupAbsent()
        let t: Object = ["pid": String(process.processIdentifier), "parent_exited": ended, "group_absent": absent,
                         "exit_code": ended ? String(process.terminationStatus) : "UNKNOWN", "actions": actions,
                         "normal": normal && ended && absent && actions.isEmpty && process.terminationStatus == 0]
        terminal = t; try? output.fileHandleForReading.close()
        guard ended && absent else { throw HostFailure("RESOURCE_TERMINAL_UNKNOWN") }; return t
    }
}

final class OCRTransport {
    static let root = "/PTDS_LOCAL_HOME/Downloads/000-PTDS-Rust.04"
    let selected: Object
    let images: [Object]
    private(set) var core: FramedChild?
    private let workerLock = NSLock()
    private var worker: FramedChild?
    private var cancelled = false
    private(set) var resources = [Object]()
    init() throws {
        let config = try Data(contentsOf: URL(fileURLWithPath: Self.root + "/adapters/ocr/selected-engine.json"))
        guard sha(config) == "fc6f3b8aa44ee38375af0e8001f76f78604b63f987e07f8485ca8f162c5b32cb" else { throw HostFailure("SELECTION_IDENTITY_CHANGED") }
        selected = try object(config)
        guard selected["engine"] as? String == "PADDLEOCR", selected["status"] as? String == "B1_TEMPORARY_ENGINE", let list = selected["images"] as? [Object], list.count == 40 else { throw HostFailure("ENGINE_NOT_ADMITTED") }
        images = list
    }
    func start(mode: String, space: String) throws -> Object {
        guard core == nil, ["create", "open-existing"].contains(mode) else { throw HostFailure("HOST_STATE") }
        let p = try FramedChild(executable: Self.root + "/target/r02/debug/ptds", arguments: ["ocr-host", mode, space], cwd: Self.root, environment: ["PATH":"/usr/bin:/bin", "LANG":"en_US.UTF-8"], ownsGroup: false)
        core = p
        let ready = try p.receive()
        guard ready["protocol"] as? String == "HOST/1", ready["channel"] as? String == "LOCAL_HOST_UI" else { throw HostFailure("PROTOCOL_VERSION") }
        _ = try p.request(["op":"hello", "protocol":"HOST/1"]); return ready
    }
    func call(_ value: Object) throws -> Object { guard let p = core else { throw HostFailure("HOST_CLOSED") }; return try p.request(value) }
    func interruptWorker() {
        workerLock.lock(); cancelled = true; worker?.cancel(); workerLock.unlock()
    }
    private func isCancelled() -> Bool { workerLock.lock(); defer { workerLock.unlock() }; return cancelled }
    func verifyEngine() throws {
        guard let files = selected["immutable_files"] as? [Object] else { throw HostFailure("ENGINE_BINDING") }
        for f in files { let b = try Data(contentsOf: URL(fileURLWithPath: text(f, "path"))); if sha(b) != (try text(f, "sha256")) { throw HostFailure("ENGINE_IDENTITY_CHANGED") } }
        let inventory = try Data(contentsOf: URL(fileURLWithPath: text(selected, "installed_inventory")))
        guard sha(inventory) == (try text(selected, "installed_inventory_sha256")), let entries = try JSONSerialization.jsonObject(with: inventory) as? [Object] else { throw HostFailure("DEPENDENCY_BINDING") }
        for f in entries {
            if isCancelled() { throw HostFailure("CANCELLED") }
            if sha(try Data(contentsOf: URL(fileURLWithPath: text(f, "path")))) != (try text(f, "sha256")) { throw HostFailure("DEPENDENCY_IDENTITY_CHANGED") }
        }
    }
    func decode(_ image: Object) throws -> (Data, CGImage) {
        let path = try text(image, "path")
        guard path.hasPrefix("/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Synthetic-Run-01/B0/corpus/"), image["page_count"] as? String == "1" else { throw HostFailure("MULTIPAGE_NOT_SUPPORTED") }
        let b = try Data(contentsOf: URL(fileURLWithPath: path))
        guard b.count <= 10*1024*1024, sha(b) == (try text(image,"sha256")), let s = CGImageSourceCreateWithData(b as CFData, nil), CGImageSourceGetCount(s) == 1,
              let props = CGImageSourceCopyPropertiesAtIndex(s,0,nil) as? Object,
              let w = props[kCGImagePropertyPixelWidth as String] as? Int, let h = props[kCGImagePropertyPixelHeight as String] as? Int,
              w > 0, h > 0, w <= 4_000_000/h, let cg = CGImageSourceCreateImageAtIndex(s,0,[kCGImageSourceShouldCacheImmediately:true] as CFDictionary), cg.width == w, cg.height == h else { throw HostFailure("IMAGE_NOT_ADMITTED") }
        return (b,cg)
    }
    func recognize(_ index: Int) throws -> Object {
        workerLock.lock(); cancelled = false; workerLock.unlock()
        let image = images[index], (b,cg) = try decode(image)
        let pending = try call(["op":"begin","image_id":text(image,"id"),"decoded_dimensions":[String(cg.width),String(cg.height)]])
        do {
            try verifyEngine(); if isCancelled() { throw HostFailure("CANCELLED") }
            guard let env = selected["environment"] as? [String:String] else { throw HostFailure("ENGINE_ENV") }
            let p = try FramedChild(executable: "/usr/bin/sandbox-exec", arguments: ["-f",text(selected,"sandbox"),text(selected,"python"),"-B",text(selected,"worker"),text(selected,"worker_config")], cwd: text(selected,"cwd"), environment: env, ownsGroup: true)
            workerLock.lock(); worker = p; if cancelled { p.cancel() }; workerLock.unlock()
            var clean = false
            defer { workerLock.lock(); worker = nil; workerLock.unlock(); if !clean { if let t = try? p.finish(normal:false) { resources.append(t) } } }
            let ready = try p.receive(timeout:45); guard ready["event"] as? String == "READY" else { throw HostFailure("WORKER_PROTOCOL") }
            try p.send(["request_id":text(pending,"job_id"),"png_base64":b.base64EncodedString(),"sha256":text(image,"sha256"),"rotation":text(image,"rotation"),"page_count":"1"])
            let result = try p.receive(timeout:45)
            let term = try p.finish(normal:true); resources.append(term); clean = true
            guard term["normal"] as? Bool == true, !isCancelled() else { throw HostFailure("WORKER_CANCELLED_OR_ABNORMAL") }
            try verifyEngine()
            return try call(["op":"result","job_id":text(pending,"job_id"),"worker_result":result])
        } catch { _ = try? call(["op":"cancel"]); throw error }
    }
    func close() throws -> Object {
        interruptWorker()
        guard let p = core else { return ["event":"ALREADY_CLOSED"] }
        var normal = false
        do { try p.send(["op":"quit"]); let end = try p.receive(); normal = end["event"] as? String == "EXIT_READY" } catch { normal = false }
        let term = try p.finish(normal:normal); resources.append(term); core = nil
        guard term["normal"] as? Bool == true else { throw HostFailure("HOST_EXIT_ABNORMAL") }; return term
    }
}
