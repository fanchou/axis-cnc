import Cocoa
import CoreVideo
import FlutterMacOS
import IOSurface

/// Zero-copy FlutterTexture backed directly by a Metal-rendered IOSurface.
/// Caches CVPixelBuffer wrappers for the double-buffered IOSurface slots so
/// steady-state frames incur zero allocations and zero CPU pixel copies.
final class AxisSurfaceTexture: NSObject, FlutterTexture {
  private let lock = NSLock()
  private var cache: [UInt: CVPixelBuffer] = [:]
  private var current: CVPixelBuffer?

  func update(surfaceAddress: UInt) -> Bool {
    guard surfaceAddress != 0,
      let rawPtr = UnsafeMutableRawPointer(bitPattern: surfaceAddress)
    else {
      return false
    }
    lock.lock()
    defer { lock.unlock() }
    if let existing = cache[surfaceAddress] {
      current = existing
      return true
    }
    let surface = Unmanaged<IOSurfaceRef>.fromOpaque(rawPtr).takeUnretainedValue()
    var pixelBuffer: Unmanaged<CVPixelBuffer>?
    let status = CVPixelBufferCreateWithIOSurface(
      kCFAllocatorDefault,
      surface,
      nil,
      &pixelBuffer
    )
    guard status == kCVReturnSuccess, let pb = pixelBuffer?.takeRetainedValue() else {
      return false
    }
    if cache.count >= 2 {
      cache.removeAll(keepingCapacity: true)
    }
    cache[surfaceAddress] = pb
    current = pb
    return true
  }

  func reset() {
    lock.lock()
    cache.removeAll()
    current = nil
    lock.unlock()
  }

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    guard let pb = current else { return nil }
    return Unmanaged.passRetained(pb)
  }
}

/// Manages the main 3D viewport and 384x216 detail inset zero-readback textures.
final class AxisTextureBridge {
  private static let stateLock = NSLock()
  private static var active: AxisTextureBridge?

  private let registry: FlutterTextureRegistry
  private let mainTexture = AxisSurfaceTexture()
  private let detailTexture = AxisSurfaceTexture()
  let mainId: Int64
  let detailId: Int64

  init(registrar: FlutterPluginRegistrar) {
    self.registry = registrar.textures
    self.mainId = registrar.textures.register(mainTexture)
    self.detailId = registrar.textures.register(detailTexture)
    AxisTextureBridge.stateLock.lock()
    AxisTextureBridge.active = self
    AxisTextureBridge.stateLock.unlock()
  }

  func dispose() {
    AxisTextureBridge.stateLock.lock()
    if AxisTextureBridge.active === self {
      AxisTextureBridge.active = nil
    }
    AxisTextureBridge.stateLock.unlock()
    registry.unregisterTexture(mainId)
    registry.unregisterTexture(detailId)
    mainTexture.reset()
    detailTexture.reset()
  }

  deinit {
    dispose()
  }

  fileprivate static func currentBridge() -> AxisTextureBridge? {
    stateLock.lock()
    defer { stateLock.unlock() }
    return active
  }

  fileprivate func present(mainHandle: UInt, insetHandle: UInt, hasInset: UInt32) {
    if mainTexture.update(surfaceAddress: mainHandle) {
      registry.textureFrameAvailable(mainId)
    }
    if hasInset != 0 && insetHandle != 0 {
      if detailTexture.update(surfaceAddress: insetHandle) {
        registry.textureFrameAvailable(detailId)
      }
    }
  }
}

@_cdecl("axis_texture_main_id")
public func axis_texture_main_id() -> Int64 {
  return AxisTextureBridge.currentBridge()?.mainId ?? -1
}

@_cdecl("axis_texture_detail_id")
public func axis_texture_detail_id() -> Int64 {
  return AxisTextureBridge.currentBridge()?.detailId ?? -1
}

@_cdecl("axis_texture_present")
public func axis_texture_present(
  _ mainHandle: UInt,
  _ insetHandle: UInt,
  _ width: UInt32,
  _ height: UInt32,
  _ hasInset: UInt32
) {
  _ = (width, height)
  AxisTextureBridge.currentBridge()?.present(
    mainHandle: mainHandle,
    insetHandle: insetHandle,
    hasInset: hasInset
  )
}
