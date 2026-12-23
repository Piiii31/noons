// form.swift: a window with one of each thing, which says what it heard. With the word "front" it
// comes to the front, and what is typed goes into its diary.
import AppKit

final class Form: NSObject, NSApplicationDelegate, NSTableViewDataSource, NSTableViewDelegate, NSComboBoxDelegate, NSSearchFieldDelegate {
    let window = NSWindow(contentRect: NSRect(x: 620, y: 90, width: 500, height: 560), styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
    let said = NSTextField(labelWithString: "Nothing yet")
    let name = NSTextField()
    let key = NSSecureTextField()
    let search = NSSearchField()
    let city = NSComboBox()
    let colour = NSPopUpButton()
    let more = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 100, height: 24), pullsDown: true)
    let towns = NSTableView()
    let loud = NSSlider()
    let diary = NSTextView(frame: NSRect(x: 0, y: 0, width: 440, height: 70))

    func did(_ what: String) {
        said.stringValue = "Done: " + what
        FileHandle.standardOutput.write(("heard " + what + "\n").data(using: .utf8)!)
    }
    func put(_ one: NSView, _ name: String?, _ x: CGFloat, _ y: CGFloat, _ wide: CGFloat, _ high: CGFloat) {
        if let name = name { one.setAccessibilityLabel(name) }
        one.frame = NSRect(x: x, y: y, width: wide, height: high)
        window.contentView!.addSubview(one)
    }
    @objc func save() { did("saved") }
    @objc func chosen() { did("colour " + (colour.titleOfSelectedItem ?? "")) }
    @objc func moreChosen() { did("more " + (more.titleOfSelectedItem ?? "")) }
    @objc func ticked(_ box: NSButton) { did(box.title + " " + String(box.state.rawValue)) }
    @objc func moved() { did("loud " + String(loud.doubleValue)) }
    @objc func part(_ one: NSSegmentedControl) { did("part " + String(one.selectedSegment)) }
    @objc func grow(_ one: NSMenuItem) {
        one.state = one.state == .on ? .off : .on
        did("big " + String(one.state.rawValue))
    }
    @objc func ask() {
        let box = NSAlert()
        box.messageText = "Keep it?"
        box.addButton(withTitle: "Keep")
        box.addButton(withTitle: "Cancel")
        did("answered " + String(box.runModal().rawValue))
    }
    @objc func sheet() {
        let box = NSAlert()
        box.messageText = "On a sheet?"
        box.addButton(withTitle: "Yes")
        box.addButton(withTitle: "Cancel")
        box.beginSheetModal(for: window) { answer in self.did("sheet " + String(answer.rawValue)) }
    }
    @objc func slow() {
        Thread.sleep(forTimeInterval: 5)
        did("slow is over")
    }
    @objc func tip(_ from: NSButton) {
        let inside = NSButton(title: "Inside", target: self, action: #selector(save))
        inside.frame = NSRect(x: 20, y: 20, width: 100, height: 30)
        let holder = NSViewController()
        holder.view = NSView(frame: NSRect(x: 0, y: 0, width: 140, height: 70))
        holder.view.addSubview(inside)
        let over = NSPopover()
        over.contentViewController = holder
        over.behavior = .transient
        over.show(relativeTo: from.bounds, of: from, preferredEdge: .maxY)
    }
    func controlTextDidChange(_ told: Notification) {
        if let one = told.object as? NSTextField { did("typed " + one.stringValue) }
    }
    func comboBoxSelectionDidChange(_: Notification) { did("city " + String(city.indexOfSelectedItem)) }
    func numberOfRows(in _: NSTableView) -> Int { return 40 }
    func tableView(_: NSTableView, viewFor _: NSTableColumn?, row: Int) -> NSView? {
        return NSTextField(labelWithString: "Town " + String(row + 1))
    }
    func tableViewSelectionDidChange(_: Notification) { did("town " + String(towns.selectedRow + 1)) }

    func menu() -> NSMenu {
        let bar = NSMenu()
        let file = NSMenu(title: "File"), edit = NSMenu(title: "Edit"), view = NSMenu(title: "View")
        for (title, menu) in [("form", NSMenu(title: "form")), ("File", file), ("Edit", edit), ("View", view)] {
            bar.addItem(withTitle: title, action: nil, keyEquivalent: "").submenu = menu
        }
        file.addItem(withTitle: "Save", action: #selector(save), keyEquivalent: "s").target = self
        file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        file.addItem(withTitle: "Exit", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        view.addItem(withTitle: "Big", action: #selector(grow(_:)), keyEquivalent: "b").target = self
        return bar
    }
    func applicationDidFinishLaunching(_: Notification) {
        NSApp.mainMenu = menu()
        name.delegate = self
        search.delegate = self
        city.delegate = self
        put(name, "Your name", 20, 520, 220, 24)
        key.stringValue = "hunter2"
        put(key, "Key", 20, 488, 220, 24)
        search.placeholderString = "Find a town"
        put(search, nil, 20, 456, 220, 24)
        city.addItems(withObjectValues: ["Tunis", "Oslo", "Lima"])
        put(city, "City", 20, 424, 220, 26)
        colour.addItems(withTitles: ["Black", "White", "Red"])
        colour.target = self
        colour.action = #selector(chosen)
        put(colour, "Colour", 20, 392, 220, 26)
        more.addItems(withTitles: ["More", "Copy it", "Send it"])
        more.target = self
        more.action = #selector(moreChosen)
        put(more, nil, 20, 360, 220, 26)
        put(NSButton(checkboxWithTitle: "I agree", target: self, action: #selector(ticked(_:))), nil, 20, 328, 220, 24)
        put(NSButton(radioButtonWithTitle: "Small", target: self, action: #selector(ticked(_:))), nil, 20, 300, 100, 24)
        put(NSButton(radioButtonWithTitle: "Large", target: self, action: #selector(ticked(_:))), nil, 130, 300, 100, 24)
        loud.minValue = 0
        loud.maxValue = 10
        loud.doubleValue = 5
        loud.target = self
        loud.action = #selector(moved)
        put(loud, "Loud", 20, 268, 220, 24)
        let parts = NSSegmentedControl(labels: ["Day", "Week"], trackingMode: .selectOne, target: self, action: #selector(part(_:)))
        put(parts, "Parts", 20, 236, 220, 24)

        let sight = NSScrollView()
        sight.documentView = towns
        sight.hasVerticalScroller = true
        towns.addTableColumn(NSTableColumn(identifier: NSUserInterfaceItemIdentifier("town")))
        towns.headerView = nil
        towns.dataSource = self
        towns.delegate = self
        towns.setAccessibilityLabel("Towns")
        put(sight, nil, 260, 394, 220, 150)
        put(NSButton(title: "Ask me", target: self, action: #selector(ask)), nil, 260, 356, 100, 30)
        put(NSButton(title: "Sheet", target: self, action: #selector(sheet)), nil, 370, 356, 100, 30)
        put(NSButton(title: "Slow", target: self, action: #selector(slow)), nil, 260, 322, 100, 30)
        put(NSButton(title: "Tip", target: self, action: #selector(tip(_:))), nil, 370, 322, 100, 30)
        put(NSButton(image: NSImage(named: NSImage.addTemplateName)!, target: self, action: #selector(save)), nil, 260, 288, 40, 30)
        let tabs = NSTabView()
        for title in ["One", "Two"] {
            let tab = NSTabViewItem(identifier: title)
            tab.label = title
            tab.view = NSTextField(labelWithString: "This is tab " + title)
            tabs.addTabViewItem(tab)
        }
        put(tabs, nil, 260, 130, 220, 150)
        let book = NSScrollView()
        book.documentView = diary
        book.hasVerticalScroller = true
        diary.isAutomaticTextReplacementEnabled = false
        diary.isAutomaticSpellingCorrectionEnabled = false
        diary.setAccessibilityLabel("Diary")
        put(book, nil, 20, 40, 460, 80)
        put(said, nil, 20, 10, 460, 20)
        window.title = "Form"
        window.isReleasedWhenClosed = false
        window.makeKeyAndOrderFront(nil)
        if CommandLine.arguments.contains("front") {
            NSApp.activate(ignoringOtherApps: true)
            window.makeFirstResponder(diary)
        }
    }
}

let theForm = Form()
NSApplication.shared.setActivationPolicy(.regular)
NSApplication.shared.delegate = theForm
NSApplication.shared.run()
