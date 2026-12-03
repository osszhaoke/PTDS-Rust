import Foundation

/// A capture ID is assigned once to a received event in the paired session. An
/// IPC redelivery must retain it. The time is host receipt time with its offset.
struct SomaReading: Encodable {
    let format = "PTDS-SOMA-REALTIME/1"
    let device: String
    let capture: String
    let received_at: String
    let packet_kind = "realtime"
    let quality: String
    let unit: String
    let value: Int?

    init?(device: String, capture: String, received: String,
          reported: Double?, unit: String, quality: String) {
        guard unit == "percent" else { return nil }
        if let reported {
            guard quality == "raw", (1...100).contains(reported), let exact = Int(exactly: reported) else { return nil }
            value = exact
        } else {
            guard quality == "zeroUnclassified" || quality == "outsideNominalRange" else { return nil }
            value = nil
        }
        self.device = device
        self.capture = capture
        self.received_at = received
        self.quality = quality
        self.unit = unit
    }
}

#if canImport(SomaLoopSDK)
import SomaLoopSDK

/// The owner of the selected SDK client supplies the paired device and capture
/// envelope. The realtime stream and the return from measure() can describe the
/// same packet; only the realtime event stream enters the Store.
struct SomaSDKInput {
    let client: SomaLoopClient

    func scan() async throws { await client.stopScan(); try await client.scan() }
    func pair(_ choice: DiscoveredDevice) async throws { await client.stopScan(); try await client.connect(choice) }
    func disconnect() async throws { try await client.disconnect() }

    func project(_ packet: DecodedPacket, device: String, capture: String, received: String) -> SomaReading? {
        guard packet.kind == .realtime, let reading = packet.measurementValues?.spo2 else { return nil }
        return SomaReading(device: device, capture: capture, received: received,
                           reported: reading.value, unit: reading.unit, quality: reading.quality)
    }
}
#endif
