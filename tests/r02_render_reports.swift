// SYN-REPORT/1: local registered font, fixed synthetic template. No OCR or truth access.
import AppKit
import CoreText
import ImageIO
import UniformTypeIdentifiers

let args = CommandLine.arguments
precondition(args.count == 5, "font specs.json template.json output-directory")
let fm = FileManager.default
let fontURL = URL(fileURLWithPath: args[1])
var fontError: Unmanaged<CFError>?
precondition(CTFontManagerRegisterFontsForURL(fontURL as CFURL, .process, &fontError))
let fontName = "NotoSansCJKsc-Regular"
precondition(NSFont(name: fontName, size: 36) != nil)
let specs = try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: args[2]))) as! [[String: Any]]
let template = try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: args[3]))) as! [String: Any]
let output = URL(fileURLWithPath: args[4], isDirectory: true)
try fm.createDirectory(at: output, withIntermediateDirectories: true)
for spec in specs {
    let id = spec["id"] as! String
    precondition(id.range(of: "^[A-Z0-9-]+$", options: .regularExpression) != nil)
    let render = spec["render"] as! [String: Any]
    let rotation = Int(render["orientation_degrees"] as! String)!
    let recipe = render["noise_recipe"] as! String
    let perturb = (template["recipes"] as! [String: [String: Int]])[recipe]!
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1200, pixelsHigh: 1600, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    let context = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.saveGraphicsState(); NSGraphicsContext.current = context
    NSColor.white.setFill(); NSRect(x: 0, y: 0, width: 1200, height: 1600).fill()
    let shade = CGFloat(perturb["gray"]!) / 255
    func text(_ s: String, _ x: Int, _ y: Int, _ size: Int) {
        let attrs: [NSAttributedString.Key: Any] = [.font: NSFont(name: fontName, size: CGFloat(size))!, .foregroundColor: NSColor(white: shade, alpha: 1)]
        (s as NSString).draw(at: NSPoint(x: x, y: 1600-y-size-12), withAttributes: attrs)
    }
    text(spec["title"] as! String, 100, 180, 38)
    text("SYNTHETIC / " + id, 100, 260, 25)
    let columns = spec["columns"] as! [String]
    for i in 0..<3 { text(columns[i], [120,650,960][i], 370, 34) }
    for (r, row) in (spec["rows"] as! [[String: String]]).enumerated() {
        for col in 0..<3 {text(row[columns[col]]!, [120,650,960][col] + perturb["dx"]!, [480,640][r] + perturb["dy"]!, perturb["size"]!)}
    }
    text("观测时间：", 100, 850, 28)
    text(spec["observed_time"] as? String ?? "", 350, 850, 32)
    text("仅为从零构造的合成测试，不含真实资料。", 100, 1000, 25)
    if let note=spec["note"] as? String {
        let letters=Array(note);for start in stride(from:0,to:letters.count,by:40) {text(String(letters[start..<min(start+40,letters.count)]),100,1100+start/40*40,20)}
    }
    NSColor(white: 0.65, alpha: 1).setStroke()
    let grid=NSBezierPath();grid.lineWidth=1
    for x in [85,610,930,1120] {grid.move(to:NSPoint(x:x,y:1600-345));grid.line(to:NSPoint(x:x,y:1600-750))}
    for y in [345,440,590,750] {grid.move(to:NSPoint(x:85,y:1600-y));grid.line(to:NSPoint(x:1120,y:1600-y))};grid.stroke()
    // Fixed LCG marks; independent of text values. The seed is a frozen recipe field.
    var seed=UInt64(perturb["seed"]!)
    NSColor(white: 0.7, alpha: 1).setFill()
    for _ in 0..<perturb["dots"]! {seed=(1664525 &* seed &+ 1013904223)&0xffffffff;let x=Int(seed%1200);seed=(1664525 &* seed &+ 1013904223)&0xffffffff;let y=Int(seed%1600);NSRect(x:x,y:y,width:2,height:2).fill()}
    context.flushGraphics();NSGraphicsContext.restoreGraphicsState()
    let upright=rep.cgImage!
    let w=(rotation==90 || rotation==270) ? 1600 : 1200
    let h=(rotation==90 || rotation==270) ? 1200 : 1600
    let cg=CGContext(data:nil,width:w,height:h,bitsPerComponent:8,bytesPerRow:w*4,space:CGColorSpaceCreateDeviceRGB(),bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue)!
    cg.translateBy(x:CGFloat(w)/2,y:CGFloat(h)/2);cg.rotate(by:-CGFloat(rotation)*CGFloat.pi/180)
    cg.draw(upright,in:CGRect(x:-600,y:-800,width:1200,height:1600))
    let dest=output.appendingPathComponent(id+".png")
    precondition(!fm.fileExists(atPath:dest.path),"create-new")
    let sink=CGImageDestinationCreateWithURL(dest as CFURL,UTType.png.identifier as CFString,1,nil)!
    CGImageDestinationAddImage(sink,cg.makeImage()!,nil);precondition(CGImageDestinationFinalize(sink))
    print(id)
}
