import Flutter

/// What lib/sharing.dart asks of the iPhone about what other apps shared, which
/// the Share extension left here.
final class ShareIn {
  func connect(_ messenger: FlutterBinaryMessenger) {
    let copies = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("shared", isDirectory: true)
    // Those from last time. Nothing shows them anymore.
    try? FileManager.default.removeItem(at: copies)
    let channel = FlutterMethodChannel(name: "matty/share", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, answer in
      switch call.method {
      case "waiting":
        answer(Handover.waiting() != nil)
      case "take":
        DispatchQueue.global(qos: .userInitiated).async {
          let taken = Self.take(to: copies)
          DispatchQueue.main.async { answer(taken) }
        }
      default:
        answer(FlutterMethodNotImplemented)
      }
    }
  }

  /// Moves it to the app's own cache. All of it is on the phone already, so
  /// nothing here is too large to move.
  private static func take(to copies: URL) -> [String: Any]? {
    guard let (folder, handover) = Handover.waiting() else { return nil }
    let mine = copies.appendingPathComponent(folder.lastPathComponent, isDirectory: true)
    var unread = handover.unread
    do {
      try FileManager.default.createDirectory(at: copies, withIntermediateDirectories: true)
      try FileManager.default.moveItem(at: folder, to: mine)
    } catch {
      try? FileManager.default.removeItem(at: folder)
      return ["text": handover.text, "files": [], "unread": unread + handover.files.count]
    }
    var files: [[String: Any]] = []
    for place in handover.files {
      let file = mine.appendingPathComponent(place)
      guard file.isPlainFile,
        let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize
      else {
        unread += 1
        continue
      }
      files.append(["path": file.path, "name": file.lastPathComponent, "size": size])
    }
    return ["text": handover.text, "files": files, "unread": unread]
  }
}
