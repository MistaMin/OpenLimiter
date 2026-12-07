import Cocoa
// Hides exactly one process, by PID, for as long as the test runs. Used for the isolated test
// instance only: never pass the PID of a DAW the user has open. Prints "hidden" or "not hidden".
// usage: hide_pid <pid> <seconds>
let pid = pid_t(CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "") ?? 0
let seconds = Double(CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : "") ?? 3600
guard pid > 0 else { print("bad pid"); exit(2) }
let deadline = Date().addingTimeInterval(seconds)
var hidden = false
var seen = false
while Date() < deadline {
    if let app = NSRunningApplication(processIdentifier: pid) {
        seen = true
        if app.isHidden { hidden = true } else { _ = app.hide() }
    } else if seen {
        break  // the test instance has quit (not before it has registered: startup is slow)
    }
    RunLoop.current.run(until: Date().addingTimeInterval(0.05))
}
print(hidden ? "hidden" : "not hidden")
