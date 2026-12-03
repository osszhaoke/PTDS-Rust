import AppKit
import ImageIO

final class ReviewCanvas: NSStackView {
    override func draw(_ dirtyRect:NSRect) { NSColor.windowBackgroundColor.setFill(); dirtyRect.fill(); super.draw(dirtyRect) }
}

final class ReviewWindow: NSObject, NSWindowDelegate, NSTextFieldDelegate {
    let model: ReviewModel
    let window: NSWindow
    let picker = NSPopUpButton(), status = NSTextField(wrappingLabelWithString:"正在打开合成空间…")
    let image = NSImageView(), region = NSImageView(), details = NSTextView()
    let rowLabels = [NSTextField(wrappingLabelWithString:""),NSTextField(wrappingLabelWithString:"")]
    let values = [NSTextField(),NSTextField()], units = [NSTextField(),NSTextField()]
    let metrics = [NSPopUpButton(),NSPopUpButton()]
    let included = [NSButton(checkboxWithTitle:"保存第 1 项",target:nil,action:nil),NSButton(checkboxWithTitle:"保存第 2 项",target:nil,action:nil)]
    let reason = NSTextField(string:""), sourceID = NSTextField(), requestID = NSTextField()
    var actions = [NSButton](), confirmButton: NSButton!
    var currentImage: CGImage?
    var engineering: String?
    var reopen = false, step = 0, closing = false
    var events = [Object]()
    var engineeringReceipt: Object?
    var finished: ((Bool)->Void)?
    init(model: ReviewModel, engineering: String?, reopen: Bool) {
        self.model = model; self.engineering = engineering; self.reopen = reopen
        window = NSWindow(contentRect:NSRect(x:0,y:0,width:1200,height:850),styleMask:[.titled,.closable,.miniaturizable,.resizable],backing:.buffered,defer:false)
        super.init(); window.title = "PTDS · 合成报告核对"; window.delegate = self
        window.minSize = NSSize(width:1150,height:800)
        let root = ReviewCanvas(); root.orientation = .vertical; root.spacing = 12; root.edgeInsets = NSEdgeInsets(top:18,left:20,bottom:18,right:20)
        window.contentView = root
        let heading = NSTextField(labelWithString:"合成报告 · 本地核对与保存"); heading.font = .systemFont(ofSize:22,weight:.semibold)
        root.addArrangedSubview(heading)
        let subtitle = NSTextField(wrappingLabelWithString:"仅限从零生成的固定样本。识别结果是候选；逐项核对后才能保存。没有医疗判读。")
        root.addArrangedSubview(subtitle)
        picker.addItems(withTitles:model.transport.images.map { ($0["id"] as? String) ?? "" })
        let top = NSStackView(views:[picker,button("打开并识别",#selector(openImage)),button("取消当前识别／核对",#selector(cancel)),button("读回已保存记录",#selector(page)),button("正常退出",#selector(quit))]); top.spacing = 8
        root.addArrangedSubview(top)
        let body = NSStackView(); body.orientation = .horizontal; body.alignment = .top; body.spacing = 18; root.addArrangedSubview(body)
        let left = NSStackView(); left.orientation = .vertical; left.spacing = 6; body.addArrangedSubview(left)
        left.addArrangedSubview(NSTextField(labelWithString:"完整原图（合成）")); image.imageScaling = .scaleProportionallyUpOrDown
        image.widthAnchor.constraint(equalToConstant:440).isActive = true; image.heightAnchor.constraint(equalToConstant:490).isActive = true; left.addArrangedSubview(image)
        left.addArrangedSubview(NSTextField(labelWithString:"所选字段原图区域 · 点击“定位”切换")); region.imageScaling = .scaleProportionallyUpOrDown
        region.widthAnchor.constraint(equalToConstant:440).isActive = true; region.heightAnchor.constraint(equalToConstant:75).isActive = true; left.addArrangedSubview(region)
        let right = NSStackView(); right.orientation = .vertical; right.alignment = .leading; right.spacing = 10; body.addArrangedSubview(right)
        right.widthAnchor.constraint(greaterThanOrEqualToConstant:650).isActive = true
        for i in 0..<2 {
            right.addArrangedSubview(rowLabels[i]); rowLabels[i].preferredMaxLayoutWidth = 640
            metrics[i].addItems(withTitles:["工序时长","材料长度"]); values[i].placeholderString = "核对后的数值"; units[i].placeholderString = "单位"
            values[i].widthAnchor.constraint(equalToConstant:110).isActive = true; units[i].widthAnchor.constraint(equalToConstant:65).isActive = true
            let locate = button("定位",#selector(locate)); locate.tag = i
            let apply = button("核对／应用更正",#selector(applyRow)); apply.tag = i
            included[i].state = .on; included[i].target = self; included[i].action = #selector(draftChanged); metrics[i].target = self; metrics[i].action = #selector(draftChanged); values[i].delegate = self; units[i].delegate = self
            let row = NSStackView(views:[included[i],metrics[i],values[i],units[i],locate,apply]); row.spacing = 6; right.addArrangedSubview(row)
        }
        reason.placeholderString = "核对依据／更正原因（必填）"; reason.widthAnchor.constraint(equalToConstant:640).isActive = true; right.addArrangedSubview(reason)
        confirmButton = button("明确确认并保存",#selector(confirm)); confirmButton.isEnabled = false
        let save = NSStackView(views:[button("应用选中／排除集合",#selector(selectRows)),button("生成本次确认",#selector(review)),confirmButton]); save.spacing = 8; right.addArrangedSubview(save)
        right.addArrangedSubview(NSTextField(wrappingLabelWithString:"排除的字段不保存为观测，但完整原件、原识别和更正链仍保留。修改后需重新生成确认。"))
        sourceID.placeholderString = "来源 ID（保存或读回后自动填入）"; requestID.placeholderString = "原请求 ID（结果未知时先查询）"
        let trace = NSStackView(views:[sourceID,button("查看原件与更正",#selector(source))]); trace.spacing = 6; right.addArrangedSubview(trace)
        let receipt = NSStackView(views:[requestID,button("回查原请求",#selector(lookup))]); receipt.spacing = 6; right.addArrangedSubview(receipt)
        sourceID.widthAnchor.constraint(equalToConstant:480).isActive = true; requestID.widthAnchor.constraint(equalToConstant:480).isActive = true
        details.isEditable = false; details.isRichText = false; details.font = .monospacedSystemFont(ofSize:12,weight:.regular)
        let scroll = NSScrollView(); scroll.hasVerticalScroller = true; scroll.documentView = details; scroll.widthAnchor.constraint(equalToConstant:650).isActive = true; scroll.heightAnchor.constraint(equalToConstant:245).isActive = true
        details.autoresizingMask = [.width]; details.textContainer?.widthTracksTextView = true; right.addArrangedSubview(scroll)
        status.preferredMaxLayoutWidth = 1130; root.addArrangedSubview(status)
        model.changed = { [weak self] value,error in self?.receive(value,error) }
        window.center(); window.makeKeyAndOrderFront(nil)
    }
    private func button(_ title:String,_ action:Selector)->NSButton { let b = NSButton(title:title,target:self,action:action); actions.append(b); return b }
    func controlTextDidChange(_ notification:Notification) { draftChanged() }
    @objc func draftChanged() { model.invalidateReview(); confirmButton.isEnabled = false; status.stringValue = "修改尚未应用：请应用更正／选中集合，再生成新的确认。" }
    private func begin(_ message:String) { status.stringValue = message; for b in actions { b.isEnabled = false }; actions.filter { $0.action == #selector(cancel) || $0.action == #selector(quit) }.forEach { $0.isEnabled = true }; confirmButton?.isEnabled = false }
    @objc func openImage() {
        do { let (_,cg) = try model.transport.decode(model.transport.images[picker.indexOfSelectedItem]); currentImage = cg; image.image = NSImage(cgImage:cg,size:.zero); region.image = nil }
        catch { status.stringValue = "拒绝打开：\(error)"; return }
        begin("正在本机识别。可取消；尚未保存任何观测。"); model.recognize(picker.indexOfSelectedItem)
    }
    @objc func locate(_ sender:NSButton) {
        guard let candidate = model.preview?["candidate"] as? Object, let rows = candidate["rows"] as? [Object], rows.indices.contains(sender.tag), let loc = rows[sender.tag]["location"] as? Object,
              let r = loc["rect"] as? [String], r.count == 4, let cg = currentImage else { return }
        let n = r.compactMap(Double.init); guard n.count == 4, let crop = cg.cropping(to:CGRect(x:n[0],y:n[1],width:n[2]-n[0],height:n[3]-n[1])) else { return }; region.image = NSImage(cgImage:crop,size:.zero)
    }
    @objc func applyRow(_ sender:NSButton) {
        let i = sender.tag; guard !reason.stringValue.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty else { status.stringValue = "请填写核对依据或更正原因。"; return }
        guard [0,1].contains(metrics[i].indexOfSelectedItem) else { status.stringValue = "项目尚未映射：请明确选择项目，再核对数值和单位。"; return }
        let metric = metrics[i].indexOfSelectedItem == 0 ? "EXAMPLE.DURATION" : "EXAMPLE.LENGTH"
        let value = values[i].stringValue, unit = units[i].stringValue, why = reason.stringValue
        begin("正在更新候选；旧确认将失效。")
        model.perform {
            _ = try self.model.transport.call(["op":"edit","ordinal":String(i+1),"field":"metric_id","value":metric,"reason":why])
            _ = try self.model.transport.call(["op":"edit","ordinal":String(i+1),"field":"unit","value":unit,"reason":why])
            return try self.model.transport.call(["op":"edit","ordinal":String(i+1),"field":"value","value":value,"reason":why])
        }
    }
    @objc func selectRows() { begin("正在应用选中集合。"); model.select((0..<2).filter { included[$0].state == .on }.map { String($0+1) }) }
    @objc func review() { begin("正在生成新的确认。"); model.prepare() }
    @objc func confirm() { begin("正在提交。若响应中断，请查询原请求，不要另建请求重试。"); model.confirm() }
    @objc func cancel() { model.cancel(); status.stringValue = "正在取消；等待资源终态，取消不会删除已提交记录。" }
    @objc func page() { begin("正在受审计读取已保存记录。"); model.page() }
    @objc func source() { begin("正在受审计读取来源。"); model.source(sourceID.stringValue) }
    @objc func lookup() { begin("正在受审计回查原请求。"); model.lookup(requestID.stringValue) }
    @objc func quit() {
        guard !closing else { return }; closing = true; begin("正在结束识别、关闭数据库并释放占用。")
        model.close { [self] terminal,error in
            do {
                if let dir = engineering {
                    let result:Object = ["events":events,"core_terminal":terminal ?? [:],"resources":model.transport.resources,"error":error ?? "", "evidence":"ENGINEERING","human":"NOT_RUN"]
                    try data(result).write(to:URL(fileURLWithPath:dir+"/window-result.json"),options:.withoutOverwriting)
                }
            } catch { finished?(false); return }
            finished?(error == nil)
        }
    }
    func windowShouldClose(_ sender:NSWindow)->Bool { quit(); return false }
    func receive(_ value:Object?,_ error:String?) {
        for b in actions { b.isEnabled = true }; confirmButton.isEnabled = model.review != nil
        if let error = error {
            status.stringValue = "未完成：\(error)。未显示保存成功时，先回查原请求。"
            if engineering != nil { events.append(["error":error]); quit() }; return
        }
        guard let value = value else { return }
        let event = value["event"] as? String ?? "READY"
        events.append(["event":event,"pid":value["pid"] ?? "","receipt":value["receipt"] ?? [:],"request":value["request"] ?? [:]])
        status.stringValue = ["PREVIEW":"候选已生成：逐项查看原图，填写原因并应用核对。","REVIEW":"请核对下方选中集合与数值，再点击“明确确认并保存”。","COMMITTED":"保存成功：原回执已返回。可查看来源和更正链。","PAGE":"已读回正式记录。","SOURCE":"已读回原件、识别版本、更正链与保存回执。","REQUEST_STATUS":"已回查原请求。","READY":"空间已打开。请选择固定合成报告。","CANCELLED":"候选已取消。已提交记录保持原状。"][event] ?? event
        if let candidate = value["candidate"] as? Object, let rows = candidate["rows"] as? [Object], let base = candidate["base_rows"] as? [Object] {
            let selected = value["selected"] as? [String] ?? []
            for i in 0..<min(2,rows.count) {
                let row = rows[i]; values[i].stringValue = row["value"] as? String ?? ""; units[i].stringValue = row["unit"] as? String ?? ""
                let metric = row["metric_id"] as? String; metrics[i].selectItem(at:metric == "EXAMPLE.LENGTH" ? 1 : metric == "EXAMPLE.DURATION" ? 0 : -1)
                included[i].state = selected.contains(String(i+1)) ? .on:.off
                rowLabels[i].stringValue = "原识别：\(base[i]["metric_id"] ?? "未知")  \(base[i]["value"] ?? "")  \(base[i]["unit"] ?? "")  · 当前 \(row["value_state"] ?? "未核对")"
            }
            requestID.stringValue = value["request_id"] as? String ?? ""; locate({ let b = NSButton(); b.tag = 0; return b }())
        }
        if let dto = value["dto"] as? Object {
            let selected = dto["selected"] as? [String] ?? [], excluded = dto["excluded"] as? [String] ?? []
            let rows = ((dto["candidate"] as? Object)?["rows"] as? [Object] ?? []).filter { selected.contains($0["ordinal"] as? String ?? "") }
            details.string = "本次保存 \(selected.joined(separator:", "))；排除 \(excluded.joined(separator:", "))\n完整原件与识别、更正链均保留。确认有效期 60 秒。\n" + rows.map { "\($0["metric_id"] ?? "")：\($0["value"] ?? "") \($0["unit"] ?? "")" }.joined(separator:"\n")
        } else if event == "SOURCE", let metadata = value["metadata"] as? Object {
            if let encoded = value["original_base64"] as? String, let b = Data(base64Encoded:encoded), let s = CGImageSourceCreateWithData(b as CFData,nil), let cg = CGImageSourceCreateImageAtIndex(s,0,nil) { currentImage = cg; image.image = NSImage(cgImage:cg,size:.zero) }
            let commits = metadata["commits"] as? [Object] ?? []
            var lines = ["来源与更正记录（已审计）", "完整原件已保留；以下为历史内容。"]
            for commit in commits {
                let confirmation = commit["confirmation"] as? Object ?? [:], c = confirmation["candidate"] as? Object ?? [:], extraction = c["extraction"] as? Object ?? [:]
                lines.append("识别版本：\(extraction["engine"] ?? "") \(extraction["engine_version"] ?? "")")
                for r in c["base_rows"] as? [Object] ?? [] { lines.append("原识别：\(r["metric_id"] ?? "")  \(r["value"] ?? "") \(r["unit"] ?? "")") }
                for r in c["rows"] as? [Object] ?? [] { lines.append("保存内容：\(r["metric_id"] ?? "")  \(r["value"] ?? "") \(r["unit"] ?? "")") }
                for e in c["edits"] as? [Object] ?? [] {
                    let before = e["before"] as? Object ?? [:], after = e["after"] as? Object ?? [:], field = e["field"] as? String ?? ""
                    lines.append("更正第 \(e["ordinal"] ?? "") 项 \(field)：\(before[field] ?? "") → \(after[field] ?? "")；原因：\(e["reason"] ?? "")")
                }
                let r = commit["receipt"] as? Object ?? [:]; lines.append("保存回执：\(r["status"] ?? "")  \(r["request_id"] ?? "")"); requestID.stringValue = r["request_id"] as? String ?? ""
            }
            details.string = lines.joined(separator:"\n")
        } else if event != "PREVIEW" { details.string = pretty(value) }
        if let receipt = value["receipt"] as? Object { sourceID.stringValue = receipt["source_id"] as? String ?? ""; requestID.stringValue = receipt["request_id"] as? String ?? "" }
        if event == "PAGE", let rows = value["rows"] as? [Object], let first = rows.first { sourceID.stringValue = first["source_id"] as? String ?? "" }
        if engineering != nil { DispatchQueue.main.asyncAfter(deadline:.now()+0.2) { self.engineeringStep(value) } }
    }
    private func pretty(_ value:Any)->String { guard let d = try? JSONSerialization.data(withJSONObject:value,options:[.prettyPrinted,.sortedKeys]), let s = String(data:d,encoding:.utf8) else { return "无法显示" }; return s }
    func screenshot(_ name:String) throws {
        guard let dir = engineering, let view = window.contentView, let rep = view.bitmapImageRepForCachingDisplay(in:view.bounds) else { throw HostFailure("WINDOW_CAPTURE") }
        window.displayIfNeeded(); view.displayIfNeeded(); view.cacheDisplay(in:view.bounds,to:rep)
        guard let png = rep.representation(using:.png,properties:[:]) else { throw HostFailure("WINDOW_CAPTURE") }
        try png.write(to:URL(fileURLWithPath:dir+"/"+name+".png"),options:.withoutOverwriting)
    }
    // Explicit author-only synthetic UI exercise. Calls the same controls; never records HUMAN acceptance.
    private func requireCommitted(_ value:Object) throws {
        guard value["event"] as? String == "REQUEST_STATUS",
              let request = value["request"] as? Object,
              request["state"] as? String == "COMMITTED",
              request["request_id"] as? String == requestID.stringValue,
              let receipt = request["receipt"] as? Object,
              let expected = engineeringReceipt,
              NSDictionary(dictionary:receipt).isEqual(to:expected)
        else { throw HostFailure("REQUEST_NOT_ORIGINAL_COMMITTED_RECEIPT") }
    }
    private func engineeringStep(_ value:Object) {
        let event = value["event"] as? String ?? "READY"
        do {
            if reopen {
                if step == 0 { step = 1; page() }
                else if step == 1 { guard event == "PAGE", !sourceID.stringValue.isEmpty else { throw HostFailure("REOPEN_MISSING_ROWS") }; step = 2; source() }
                else if step == 2 {
                    guard event == "SOURCE", let metadata = value["metadata"] as? Object,
                          let commits = metadata["commits"] as? [Object], let receipt = commits.first?["receipt"] as? Object
                    else { throw HostFailure("REOPEN_SOURCE") }
                    engineeringReceipt = receipt; try screenshot("reopened-source"); step = 3; lookup()
                }
                else if step == 3 { try requireCommitted(value); quit() }
                return
            }
            switch step {
            case 0: step = 1; openImage()
            case 1: guard event == "PREVIEW" else { throw HostFailure("NO_PREVIEW") }; values[0].stringValue = "1500"; reason.stringValue = "ENGINEERING：合成核对，更正数值并保留原识别"; step = 2; let b = NSButton(); b.tag = 0; applyRow(b)
            case 2: step = 3; let b = NSButton(); b.tag = 1; applyRow(b)
            case 3: step = 4; selectRows()
            case 4: step = 5; review()
            case 5: guard event == "REVIEW" else { throw HostFailure("NO_REVIEW") }; try screenshot("fresh-review"); step = 6; confirmButton.performClick(nil)
            case 6: guard event == "COMMITTED", let receipt = value["receipt"] as? Object else { throw HostFailure("NO_COMMIT") }; engineeringReceipt = receipt; step = 7; lookup()
            case 7: try requireCommitted(value); step = 8; page()
            case 8: guard event == "PAGE" else { throw HostFailure("NO_PAGE") }; step = 9; source()
            case 9: guard event == "SOURCE" else { throw HostFailure("NO_SOURCE") }; try screenshot("saved-source"); step = 10; lookup()
            case 10: try requireCommitted(value); quit()
            default: throw HostFailure("ENGINEERING_STATE")
            }
        } catch { events.append(["error":String(describing:error)]); status.stringValue = String(describing:error); quit() }
    }
}
