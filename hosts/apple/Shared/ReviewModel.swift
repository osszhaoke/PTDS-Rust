import Foundation
// Serial transport owner. UI sends explicit actions; no automatic confirm, retry or engine fallback.
final class ReviewModel {
    let transport: OCRTransport
    let queue = DispatchQueue(label:"ptds.synthetic.review.owner")
    private(set) var busy = false
    private(set) var preview: Object?
    private(set) var review: Object?
    private(set) var receipt: Object?
    private(set) var last: Object?
    var changed: ((Object?, String?) -> Void)?
    init() throws { transport = try OCRTransport() }
    func perform(_ work: @escaping () throws -> Object) {
        guard !busy else { changed?(nil,"BUSY"); return }; busy = true
        queue.async { [self] in
            do { let answer = try work(); DispatchQueue.main.async { self.accept(answer); self.busy = false; self.changed?(answer,nil) } }
            catch { let code = String(describing:error); DispatchQueue.main.async { self.review = nil; self.busy = false; self.changed?(nil,code) } }
        }
    }
    private func accept(_ value: Object) {
        last = value
        switch value["event"] as? String {
        case "PREVIEW": preview = value; review = nil; receipt = nil
        case "REVIEW": review = value["dto"] as? Object
        case "COMMITTED": receipt = value["receipt"] as? Object; review = nil
        case "CANCELLED": preview = nil; review = nil
        default: break
        }
    }
    func start(_ mode: String,_ space: String) { perform { try self.transport.start(mode:mode,space:space) } }
    func recognize(_ index: Int) { review = nil; preview = nil; perform { try self.transport.recognize(index) } }
    func edit(_ ordinal: String,_ field: String,_ value: String,_ reason: String) {
        review = nil
        perform { try self.transport.call(["op":"edit","ordinal":ordinal,"field":field,"value":value,"reason":reason]) }
    }
    func select(_ rows: [String]) { review = nil; perform { try self.transport.call(["op":"select","selected":rows]) } }
    func invalidateReview() { review = nil }
    func prepare() { perform { try self.transport.call(["op":"review"]) } }
    func confirm() {
        guard let dto = review, var response = dto["response"] as? Object else { changed?(nil,"REVIEW_REQUIRED"); return }
        response["decision"] = "CONFIRM"; review = nil
        perform { try self.transport.call(["op":"confirm","response":response]) }
    }
    func cancel() {
        review = nil; transport.interruptWorker()
        if !busy { perform { try self.transport.call(["op":"cancel"]) } }
    }
    func page() { perform { try self.transport.call(["op":"page","offset":"0"]) } }
    func source(_ id: String) { perform { try self.transport.call(["op":"source","source_id":id]) } }
    func lookup(_ id: String) { perform { try self.transport.call(["op":"request","request_id":id]) } }
    func close(_ completion: @escaping (Object?,String?)->Void) {
        transport.interruptWorker()
        queue.async { [self] in
            do { let t = try transport.close(); DispatchQueue.main.async { completion(t,nil) } }
            catch { let e = String(describing:error); DispatchQueue.main.async { completion(nil,e) } }
        }
    }
}
