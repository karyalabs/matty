import Flutter
import UIKit

class SceneDelegate: FlutterSceneDelegate {
  override func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession,
    options connectionOptions: UIScene.ConnectionOptions
  ) {
    super.scene(scene, willConnectTo: session, options: connectionOptions)
    // Flutter takes the launch screen away once it has drawn, which can be
    // before the phone shows it. What is behind would be black.
    window?.rootViewController?.view.backgroundColor = UIColor(named: "LaunchBackground")
  }
}
