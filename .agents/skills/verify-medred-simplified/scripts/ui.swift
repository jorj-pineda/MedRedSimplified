// Drives one process through macOS accessibility, without the mouse and without taking the focus.
// `verify.sh` compiles and calls it. Run `verify.sh ui` to see the commands.
import Cocoa

func fail(_ message: String) -> Never {
  FileHandle.standardError.write(Data("ui: \(message)\n".utf8))
  exit(1)
}

func read(_ element: AXUIElement, _ attribute: String) -> CFTypeRef? {
  var value: CFTypeRef?
  AXUIElementCopyAttributeValue(element, attribute as CFString, &value)
  return value
}

struct Node {
  let element: AXUIElement
  let depth: Int
  let role: String
  let name: String
  let value: String
  let isEnabled: Bool

  init(_ element: AXUIElement, depth: Int) {
    self.element = element
    self.depth = depth
    role = read(element, kAXRoleAttribute) as? String ?? "?"
    let title = read(element, kAXTitleAttribute) as? String ?? ""
    let description = read(element, kAXDescriptionAttribute) as? String ?? ""
    let raw = read(element, kAXValueAttribute)
    value = raw as? String ?? (raw as? NSNumber)?.stringValue ?? ""
    // The buttons in the title bar have no name, only a kind such as AXCloseButton.
    let kind = role == "AXButton" ? read(element, kAXSubroleAttribute) as? String ?? "" : ""
    name = [title, description, kind].first { !$0.isEmpty } ?? (role == "AXStaticText" ? value : "")
    isEnabled = read(element, kAXEnabledAttribute) as? Bool ?? true
  }

  var line: String {
    var text = String(repeating: "  ", count: depth) + role
    if !name.isEmpty { text += " \"\(name)\"" }
    if !value.isEmpty && value != name && role != "AXHeading" { text += " value=\"\(value)\"" }
    if !isEnabled { text += " disabled" }
    return text
  }
}

func nodes(under root: AXUIElement, depth: Int = 0) -> [Node] {
  let node = Node(root, depth: depth)
  // The file picker lists the user's own folders there, and they must not end up in the evidence.
  if node.role == "AXOutline" && node.name == "sidebar" { return [node] }
  let children = read(root, kAXChildrenAttribute) as? [AXUIElement] ?? []
  return [node] + children.flatMap { nodes(under: $0, depth: depth + 1) }
}

let arguments = Array(CommandLine.arguments.dropFirst())
guard arguments.count >= 2, let pid = pid_t(arguments[0]) else { fail("usage: ui <pid> <command>") }
let app = AXUIElementCreateApplication(pid)
let command = arguments[1]
let rest = Array(arguments.dropFirst(2))

func argument(_ index: Int, _ what: String) -> String {
  guard rest.indices.contains(index) else { fail("\(command) needs \(what)") }
  return rest[index]
}

func windows() -> [AXUIElement] { read(app, kAXWindowsAttribute) as? [AXUIElement] ?? [] }
func inWindows() -> [Node] { windows().flatMap { nodes(under: $0) } }

func wait<T>(_ what: String, _ find: () -> T?) -> T {
  let deadline = Date().addingTimeInterval(15)
  repeat {
    if let found = find() { return found }
    usleep(200_000)
  } while Date() < deadline
  fail("timed out after 15 s: \(what)")
}

func perform(_ node: Node, _ action: String) {
  let result = AXUIElementPerformAction(node.element, action as CFString)
  // A press that opens a modal panel can answer late, and it still worked.
  guard result == .success || result == .cannotComplete else {
    fail("\(action) on \"\(node.name)\" failed: \(result.rawValue)")
  }
}

func windowNumber() -> CGWindowID? {
  let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
  return all.first {
    $0[kCGWindowOwnerPID as String] as? pid_t == pid
      && $0[kCGWindowName as String] as? String == "MedRed Simplified"
  }?[kCGWindowNumber as String] as? CGWindowID
}

switch command {
case "check":
  let session = CGSessionCopyCurrentDictionary() as? [String: Any] ?? [:]
  guard AXIsProcessTrusted() else { fail("no Accessibility permission for the app that runs this shell") }
  guard CGPreflightScreenCaptureAccess() else { fail("no Screen Recording permission for the app that runs this shell") }
  guard session["CGSSessionScreenIsLocked"] == nil else { fail("the screen is locked") }
  guard windowNumber() != nil else { fail("no window named MedRed Simplified") }
case "tree":
  print(inWindows().map(\.line).joined(separator: "\n"))
case "press":
  let name = argument(0, "a name")
  let number = rest.count > 1 ? Int(rest[1]) ?? 1 : 1
  let roles = ["AXButton", "AXCheckBox", "AXDisclosureTriangle"]
  let node = wait("a control named \"\(name)\", number \(number)") {
    inWindows().filter { roles.contains($0.role) && $0.name == name }.dropFirst(number - 1).first
  }
  perform(node, kAXPressAction)
case "wait":
  let text = argument(0, "a text")
  _ = wait("\"\(text)\"") { inWindows().first { $0.name.contains(text) || $0.value.contains(text) } }
case "gone":
  let text = argument(0, "a text")
  _ = wait("\"\(text)\" to go away") {
    let all = inWindows()
    return !all.isEmpty && !all.contains { $0.name.contains(text) || $0.value.contains(text) } ? true : nil
  }
case "pick":
  let file = argument(0, "a file name")
  // Only the folder with the invented documents may be open.
  let row = wait("\(file) in the folder papers of the file picker") { () -> AXUIElement? in
    let all = inWindows()
    guard all.contains(where: { $0.name == "Where:" && $0.value == "papers" }) else { return nil }
    return all.filter { $0.role == "AXRow" }.first { row in
      nodes(under: row.element).contains { $0.role == "AXTextField" && $0.value == file }
    }?.element
  }
  AXUIElementSetAttributeValue(row, kAXSelectedAttribute as CFString, kCFBooleanTrue)
  let open = wait("the button Open") {
    inWindows().first { $0.role == "AXButton" && $0.name == "Open" && $0.isEnabled }
  }
  perform(open, kAXPressAction)
case "key":
  let codes: [String: CGKeyCode] = ["+": 24, "-": 27, "0": 29, "q": 12, "escape": 53]
  let parts = argument(0, "a key, such as escape or cmd,+").split(separator: ",").map(String.init)
  guard let last = parts.last, let code = codes[last] else { fail("known keys: \(codes.keys.sorted())") }
  for down in [true, false] {
    let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
    event.flags = parts.first == "cmd" ? .maskCommand : []
    event.postToPid(pid)
    usleep(50_000)
  }
case "menu":
  let name = argument(0, "a menu item")
  guard let bar = read(app, kAXMenuBarAttribute) else { fail("no menu bar") }
  guard let item = nodes(under: bar as! AXUIElement).first(where: { $0.role == "AXMenuItem" && $0.name == name })
  else { fail("no menu item \"\(name)\"") }
  perform(item, kAXPressAction)
case "window-number":
  guard let number = windowNumber() else { fail("no window named MedRed Simplified") }
  print(number)
default:
  fail("unknown command \(command)")
}
