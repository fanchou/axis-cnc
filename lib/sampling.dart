import 'dart:math' as math;

enum QualityMode {
  adaptive('自适应', '按帧耗时调整采样和分辨率，静止后细化'),
  sharp('清晰优先', '固定视口分辨率，小窗口实时超采样'),
  fast('流畅优先', '动态分辨率，仅使用 4× MSAA');

  const QualityMode(this.title, this.description);
  final String title, description;
}

/// Screen sampling only. Stock pitch and simulation time never depend on it.
class ViewSampling {
  static const shift = 23;
  static const liveFlag = 1 << 26;
  static int stage(int flags) => (flags >> shift) & 7;
  // Match the native allocation limit, including the tool camera strip.
  static bool compact(int w, int h) =>
      w <= 2048 && h <= 2048 && 2 * w * (2 * h + 216) <= 4194304;
  static const rounds = 4;
  static const settle = Duration(milliseconds: 180);
  static const gap = Duration(milliseconds: 16);
  static const _pixels = 3360000;
  static const _scales = [1.0, .85, .70];

  QualityMode _mode = QualityMode.adaptive;
  QualityMode get mode => _mode;
  set mode(QualityMode next) {
    _mode = next;
    reset();
  }

  int _level = 0, _slow = 0, _quick = 0;
  bool _extra = false;
  int _cooldown = 0, _headroom = 0;
  void reset() {
    _level = _slow = _quick = _cooldown = _headroom = 0;
    _extra = false;
  }

  bool live(int w, int h) =>
      compact(w, h) &&
      (mode == QualityMode.sharp ||
          mode == QualityMode.adaptive && _extra && _level == 0);

  bool canRefine(int flags) =>
      mode != QualityMode.fast &&
      flags & (8 | (1 << 22)) == 0 &&
      stage(flags) < rounds;

  // Only count consecutive slow frames, and recover more slowly to
  // avoid reallocating the render targets on every timing fluctuation.
  void record(
    double serviceMs,
    double simulationMs, {
    bool compact = false,
    bool enhanced = false,
  }) {
    if (mode == QualityMode.sharp || serviceMs <= 0 || !serviceMs.isFinite) {
      return;
    }
    if (simulationMs > serviceMs * .65 && simulationMs > 12) {
      _slow = _quick = _headroom = 0;
      return;
    }
    if (_cooldown > 0) _cooldown--;
    _headroom =
        mode == QualityMode.adaptive &&
            compact &&
            !enhanced &&
            _level == 0 &&
            _cooldown == 0 &&
            serviceMs < 9
        ? _headroom + 1
        : 0;
    if (_headroom >= 12) {
      _extra = true;
      _headroom = 0;
    }
    _slow = serviceMs > 20 ? _slow + 1 : 0;
    _quick = serviceMs < 12 ? _quick + 1 : 0;
    if (_slow >= 4 && _level < _scales.length - 1) {
      if (_extra || enhanced) {
        _extra = false;
        _cooldown = 240;
      } else {
        _level++;
      }
      _slow = 0;
    }
    if (_quick >= 24 && _level > 0) {
      _level--;
      _quick = 0;
    }
  }

  (int, int) size(
    double width,
    double height,
    double dpr, {
    bool moving = false,
  }) {
    final aspect = width / height;
    final scale = math.min(dpr, 2048 / height);
    final blocks = (width * scale / 64).round().clamp(6, 48);
    final maxBlocks = (math.sqrt(_pixels * aspect) / 64).floor().clamp(6, 48);
    final w = math.min(blocks, maxBlocks) * 64;
    final h = math.min(_pixels ~/ w, (w / aspect).round().clamp(128, 2048));
    return moving ? motionSize(w, h) : (w, h);
  }

  (int, int) motionSize(int w, int h) {
    // Never upscale a small viewport. Rows must be 256-byte aligned.
    final x = (w * _scales[_level] / 64).round().clamp(6, 48) * 64;
    return (x, (h * x / w).round().clamp(128, h));
  }
}
