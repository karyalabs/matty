import Foundation

/// What another app shared, on its way from the Share extension to Matty. Each
/// lies in a folder of its own that both can reach, with this beside its files.
struct Handover: Codable {
  var text = ""
  /// Where the files are in that folder.
  var files: [String] = []
  /// How many files could not be read.
  var unread = 0
  var date = Date()

  private static let note = "shared.json"

  /// As in both entitlements: `group.` and the app's identifier, which the
  /// extension's adds `.share` to.
  private static let group: String = {
    let id = Bundle.main.bundleIdentifier ?? ""
    return "group." + (id.hasSuffix(".share") ? String(id.dropLast(6)) : id)
  }()

  /// Where they lie. Null in a build without the app group.
  private static var place: URL? {
    FileManager.default
      .containerURL(forSecurityApplicationGroupIdentifier: group)?
      .appendingPathComponent("shared", isDirectory: true)
  }

  /// Makes the folder for the next one. What nobody took until now goes.
  static func begin() throws -> URL {
    guard let place else { throw CocoaError(.fileNoSuchFile) }
    try? FileManager.default.removeItem(at: place)
    let folder = place.appendingPathComponent(UUID().uuidString, isDirectory: true)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder
  }

  /// Done last, as Matty takes only what has it.
  func finish(in folder: URL) throws {
    let data = try JSONEncoder().encode(self)
    try data.write(to: folder.appendingPathComponent(Self.note), options: .atomic)
  }

  /// The one that waits. After a day nobody expects it anymore.
  static func waiting() -> (folder: URL, handover: Handover)? {
    guard let place else { return nil }
    let folders = try? FileManager.default
      .contentsOfDirectory(at: place, includingPropertiesForKeys: nil)
    for folder in folders ?? [] {
      guard
        let data = try? Data(contentsOf: folder.appendingPathComponent(note)),
        let handover = try? JSONDecoder().decode(Handover.self, from: data)
      else { continue }
      if handover.date.timeIntervalSinceNow > -24 * 60 * 60 { return (folder, handover) }
      try? FileManager.default.removeItem(at: folder)
    }
    return nil
  }
}

extension URL {
  /// Not a folder, nor a link to a file elsewhere.
  var isPlainFile: Bool {
    (try? resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true
  }
}
