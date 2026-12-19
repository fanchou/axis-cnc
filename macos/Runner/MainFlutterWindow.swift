import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
  private var textureBridge: AxisTextureBridge?

  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = NSRect(x: 0, y: 0, width: 1360, height: 860)
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)
    self.minSize = NSSize(width: 960, height: 640)
    self.center()
    self.title = "AXIS · 五轴数控铣削仿真"

    RegisterGeneratedPlugins(registry: flutterViewController)
    textureBridge = AxisTextureBridge(
      registrar: flutterViewController.registrar(forPlugin: "AxisTextureBridge")
    )

    super.awakeFromNib()
  }

  override func close() {
    textureBridge?.dispose()
    textureBridge = nil
    super.close()
  }
}
