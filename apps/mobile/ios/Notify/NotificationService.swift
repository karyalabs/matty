import UserNotifications

/// Puts the words into a notification that came through the push relay, before
/// the phone shows it. One it cannot open stays as it came, and the phone also
/// shows that one when this takes too long.
final class NotificationService: UNNotificationServiceExtension {
  private var asCame: UNNotificationContent?
  private var show: ((UNNotificationContent) -> Void)?

  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler show: @escaping (UNNotificationContent) -> Void
  ) {
    asCame = request.content
    self.show = show
    guard let sealed = Sealed.open(request.content.userInfo), sealed.type == "message",
      let content = request.content.mutableCopy() as? UNMutableNotificationContent
    else { return done(request.content) }
    let about = sealed.about
    content.title = sealed.title ?? ""
    content.body = sealed.body ?? content.body
    if sealed.sound == false { content.sound = nil }
    if let badge = sealed.badge { content.badge = NSNumber(value: badge) }
    let root = sealed.root ?? ""
    content.threadIdentifier = root.isEmpty ? sealed.channel ?? "" : root
    // Reply and Mark as read, as AppDelegate.swift sets them up.
    if about["reply"] != "" { content.categoryIdentifier = "message" }
    content.userInfo["matty"] = about
    // The server kept the words to itself, and the phone fetches them. One
    // that cannot reach its server in time says "New message", as it came.
    guard let ticket = sealed.fetch, !ticket.isEmpty, let account = sealed.account,
      let request = PushServer.all()[account]?.request(for: ticket)
    else { return done(content) }
    asCame = content.copy() as? UNNotificationContent
    task = session.dataTask(with: request) { [weak self] data, answer, _ in
      if let data, (answer as? HTTPURLResponse)?.statusCode == 200,
        let words = Sealed.open(fetched: data, for: account)
      {
        content.title = words.title ?? ""
        content.body = words.body ?? content.body
      }
      self?.done(content)
    }
    task?.resume()
  }

  /// Nothing is kept of what was fetched, and nothing is sent along.
  private let session: URLSession = {
    let plain = URLSessionConfiguration.ephemeral
    plain.httpCookieStorage = nil
    plain.urlCache = nil
    plain.timeoutIntervalForResource = 15
    return URLSession(configuration: plain)
  }()
  private var task: URLSessionDataTask?
  private let once = NSLock()

  /// The phone may be told only once, whichever comes first.
  private func done(_ content: UNNotificationContent) {
    once.lock()
    let show = self.show
    self.show = nil
    once.unlock()
    show?(content)
  }

  override func serviceExtensionTimeWillExpire() {
    task?.cancel()
    if let asCame { done(asCame) }
  }
}
