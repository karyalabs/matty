import UIKit
import UniformTypeIdentifiers

/// Matty in the share sheet. It puts what was shared where Matty finds it and
/// opens Matty, which asks where it goes.
final class ShareViewController: UIViewController {
  private var work: Task<Void, Never>?

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .systemBackground
    let spinner = UIActivityIndicatorView(style: .large)
    spinner.startAnimating()
    let cancel = UIButton(
      type: .system,
      primaryAction: UIAction(title: "Cancel") { [weak self] _ in self?.cancel() })
    cancel.titleLabel?.font = .preferredFont(forTextStyle: .body)
    cancel.titleLabel?.adjustsFontForContentSizeCategory = true
    let stack = UIStackView(arrangedSubviews: [spinner, cancel])
    stack.axis = .vertical
    stack.spacing = 16
    stack.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(stack)
    NSLayoutConstraint.activate([
      stack.centerXAnchor.constraint(equalTo: view.centerXAnchor),
      stack.centerYAnchor.constraint(equalTo: view.centerYAnchor),
      cancel.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
      cancel.widthAnchor.constraint(greaterThanOrEqualToConstant: 44),
    ])
    work = Task { await handOver() }
  }

  private func cancel() {
    work?.cancel()
    extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
  }

  private func handOver() async {
    do {
      let folder = try Handover.begin()
      let handover = await read(into: folder)
      if Task.isCancelled { return }
      try handover.finish(in: folder)
    } catch {
      return say("Matty could not take what you shared.")
    }
    guard await openMatty() else { return say("Open Matty to pick where this goes.") }
    done()
  }

  private func done() {
    extensionContext?.completeRequest(returningItems: nil)
  }

  private func say(_ words: String) {
    let alert = UIAlertController(title: nil, message: words, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: "OK", style: .default) { [weak self] _ in self?.done() })
    present(alert, animated: true)
  }

  /// An extension has no call of its own to open its app.
  private func openMatty() async -> Bool {
    let matty = URL(string: "matty://share")!
    var responder: UIResponder? = self
    while let here = responder {
      if let application = here as? UIApplication { return await application.open(matty) }
      responder = here.next
    }
    return false
  }

  private func read(into folder: URL) async -> Handover {
    let items = extensionContext?.inputItems.compactMap { $0 as? NSExtensionItem } ?? []
    var handover = Handover()
    var words: [String] = []
    for (index, provider) in items.flatMap({ $0.attachments ?? [] }).enumerated() {
      if !Self.isFile(provider), let text = await Self.text(of: provider) {
        if !words.contains(text) { words.append(text) }
      } else if let name = await Self.copy(provider, into: folder, as: "\(index)") {
        handover.files.append(name)
      } else {
        handover.unread += 1
      }
    }
    if words.isEmpty, handover.files.isEmpty {
      words = items.compactMap { $0.attributedContentText?.string }
    }
    handover.text = words.joined(separator: "\n")
    return handover
  }

  /// Files can say that they are text, and pictures where they are from.
  private static func isFile(_ provider: NSItemProvider) -> Bool {
    [UTType.fileURL, .image, .audiovisualContent, .pdf]
      .contains { provider.hasItemConformingToTypeIdentifier($0.identifier) }
  }

  /// The words or the link an app shares. Null for a file.
  private static func text(of provider: NSItemProvider) async -> String? {
    for type in [UTType.url, .text]
    where provider.hasItemConformingToTypeIdentifier(type.identifier) {
      switch try? await provider.loadItem(forTypeIdentifier: type.identifier) {
      case let text as String: return text
      case let text as NSAttributedString: return text.string
      case let link as URL where !link.isFileURL: return link.absoluteString
      case let data as Data where provider.suggestedName == nil:
        return String(data: data, encoding: .utf8)
      default: continue
      }
    }
    return nil
  }

  /// Copies a file to a folder of its own, and gives its place in `folder`.
  private static func copy(
    _ provider: NSItemProvider, into folder: URL, as number: String
  ) async -> String? {
    func keep(_ file: URL) -> String? {
      let place = "\(number)/\(file.lastPathComponent)"
      let copy = folder.appendingPathComponent(place)
      do {
        try FileManager.default.createDirectory(
          at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.copyItem(at: file, to: copy)
      } catch { return nil }
      return copy.isPlainFile ? place : nil
    }
    let kinds = provider.registeredTypeIdentifiers.compactMap { UTType($0) }
    if let kind = kinds.first(where: { $0.conforms(to: .data) && !$0.conforms(to: .url) }) {
      let kept = await withCheckedContinuation { (answer: CheckedContinuation<String?, Never>) in
        // The file is gone once this returns.
        _ = provider.loadFileRepresentation(forTypeIdentifier: kind.identifier) { file, _ in
          answer.resume(returning: file.flatMap(keep))
        }
      }
      if kept != nil { return kept }
    }
    let file = try? await provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier)
    switch file {
    case let file as URL: return keep(file)
    case let data as Data: return URL(dataRepresentation: data, relativeTo: nil).flatMap(keep)
    default: return nil
    }
  }
}
