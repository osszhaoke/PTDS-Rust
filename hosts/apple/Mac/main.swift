import AppKit
import Darwin
signal(SIGPIPE,SIG_IGN)
let args = CommandLine.arguments
func stop(_ okay:Bool) {
    NSApp.stop(nil)
    NSApp.postEvent(NSEvent.otherEvent(with:.applicationDefined,location:.zero,modifierFlags:[],timestamp:0,windowNumber:0,context:nil,subtype:0,data1:0,data2:0)!,atStart:false)
    exitStatus = okay ? 0:1
}
var exitStatus:Int32 = 1
var ui:ReviewWindow?
do {
    guard args.count == 3 || args.count == 5, ["create","open-existing"].contains(args[1]) else { throw HostFailure("USAGE: PTDSSyntheticReview create|open-existing ABSOLUTE_SYNTHETIC_SPACE [--engineering ABSOLUTE_NEW_EVIDENCE_DIR]") }
    var engineering:String?
    if args.count == 5 {
        guard args[3] == "--engineering", args[4].hasPrefix("/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Synthetic-Run-01/B1/"), !args[4].contains(".."), !FileManager.default.fileExists(atPath:args[4]) else { throw HostFailure("ENGINEERING_PATH") }
        try FileManager.default.createDirectory(atPath:args[4],withIntermediateDirectories:false); engineering = args[4]
    }
    let app = NSApplication.shared; app.setActivationPolicy(.regular); app.appearance = NSAppearance(named:.aqua)
    let model = try ReviewModel(); ui = ReviewWindow(model:model,engineering:engineering,reopen:args[1] == "open-existing")
    ui!.finished = stop; app.activate(ignoringOtherApps:true)
    model.start(args[1],args[2]); app.run()
} catch { FileHandle.standardError.write(Data((String(describing:error)+"\n").utf8)) }
exit(exitStatus)
