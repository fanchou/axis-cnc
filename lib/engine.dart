import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';
import 'dart:ui' as ui;
import 'package:ffi/ffi.dart';

typedef Json = Map<String, dynamic>;
typedef _Render =
    Pointer<Uint8> Function(
      Pointer<Void>,
      Uint32,
      Uint32,
      Double,
      Float,
      Float,
      Float,
      Uint32,
    );
typedef _Frame =
    Pointer<Uint8> Function(
      Pointer<Void>,
      int,
      int,
      double,
      double,
      double,
      double,
      int,
    );
typedef _RenderGpu =
    Uint32 Function(
      Pointer<Void>,
      Uint32,
      Uint32,
      Double,
      Float,
      Float,
      Float,
      Uint32,
    );
typedef _FrameGpu =
    int Function(Pointer<Void>, int, int, double, double, double, double, int);
typedef _GpuHandlesNative =
    Void Function(
      Pointer<Void>,
      Pointer<UintPtr>,
      Pointer<UintPtr>,
      Pointer<Uint32>,
      Pointer<Uint32>,
      Pointer<Uint32>,
    );
typedef _GpuHandles =
    void Function(
      Pointer<Void>,
      Pointer<UintPtr>,
      Pointer<UintPtr>,
      Pointer<Uint32>,
      Pointer<Uint32>,
      Pointer<Uint32>,
    );
typedef _AxisPresentNative =
    Void Function(UintPtr, UintPtr, Uint32, Uint32, Uint32);
typedef _AxisPresent = void Function(int, int, int, int, int);
typedef _Command =
    Pointer<Utf8> Function(Pointer<Void>, Pointer<Utf8>, UintPtr);
typedef _Run = Pointer<Utf8> Function(Pointer<Void>, Pointer<Utf8>, int);
typedef Request = (int, int, double, double, double, double, int);
typedef Frame = ({
  ui.Image? image,
  List<double> axes,
  double time,
  Json? alarm,
  Request request,
  double serviceMs,
});

/// Zero-allocation line list view backed by the raw NC program string.
/// Avoids allocating 1M+ Dart String objects synchronously on the UI thread.
class LineSource extends ListBase<String> {
  final String _code;
  final Uint32List _starts;
  final Uint32List _ends;

  LineSource._(this._code, this._starts, this._ends);

  factory LineSource(String code) {
    final len = code.length;
    if (len == 0) return LineSource._(code, Uint32List(0), Uint32List(0));
    int count = 0;
    int i = 0;
    while (i < len) {
      count++;
      while (i < len) {
        final cu = code.codeUnitAt(i);
        if (cu == 0x0A || cu == 0x0D) {
          if (cu == 0x0D && i + 1 < len && code.codeUnitAt(i + 1) == 0x0A) {
            i += 2;
          } else {
            i++;
          }
          break;
        }
        i++;
      }
    }
    final starts = Uint32List(count);
    final ends = Uint32List(count);
    int row = 0;
    i = 0;
    while (i < len) {
      starts[row] = i;
      bool hitNewline = false;
      while (i < len) {
        final cu = code.codeUnitAt(i);
        if (cu == 0x0A || cu == 0x0D) {
          ends[row] = i;
          hitNewline = true;
          if (cu == 0x0D && i + 1 < len && code.codeUnitAt(i + 1) == 0x0A) {
            i += 2;
          } else {
            i++;
          }
          break;
        }
        i++;
      }
      if (!hitNewline) {
        ends[row] = len;
      }
      row++;
    }
    return LineSource._(code, starts, ends);
  }

  @override
  int get length => _starts.length;

  @override
  set length(int newLength) =>
      throw UnsupportedError('LineSource is unmodifiable');

  @override
  String operator [](int index) =>
      _code.substring(_starts[index], _ends[index]);

  @override
  void operator []=(int index, String value) =>
      throw UnsupportedError('LineSource is unmodifiable');

  int findExactLine(String target) {
    final targetLen = target.length;
    int pos = 0;
    while (true) {
      final hit = _code.indexOf(target, pos);
      if (hit < 0) return -1;
      // Binary search for line starting at `hit`.
      int l = 0, r = _starts.length;
      while (l < r) {
        final m = (l + r) >> 1;
        if (_starts[m] < hit) {
          l = m + 1;
        } else {
          r = m;
        }
      }
      if (l < _starts.length &&
          _starts[l] == hit &&
          _ends[l] - _starts[l] == targetLen) {
        return l;
      }
      pos = hit + 1;
    }
  }
}

DynamicLibrary _openNativeLibrary() {
  final exeDir = File(Platform.resolvedExecutable).parent.path;
  if (Platform.isWindows) {
    return DynamicLibrary.open('$exeDir/cnc_engine.dll');
  }
  if (Platform.isMacOS) {
    for (final candidate in [
      '$exeDir/../Frameworks/libcnc_engine.dylib',
      '$exeDir/libcnc_engine.dylib',
      'libcnc_engine.dylib',
    ]) {
      if (candidate == 'libcnc_engine.dylib' || File(candidate).existsSync()) {
        return DynamicLibrary.open(candidate);
      }
    }
  }
  return DynamicLibrary.open('$exeDir/libcnc_engine.so');
}

void _worker(SendPort client) async {
  try {
    final lib = _openNativeLibrary();
    final create = lib
        .lookupFunction<Pointer<Void> Function(), Pointer<Void> Function()>(
          'cnc_create',
        );
    final render = lib.lookupFunction<_Render, _Frame>('cnc_frame');
    final data = lib
        .lookupFunction<
          Pointer<Double> Function(Pointer<Void>),
          Pointer<Double> Function(Pointer<Void>)
        >('cnc_data');
    final destroy = lib
        .lookupFunction<
          Void Function(Pointer<Void>),
          void Function(Pointer<Void>)
        >('cnc_destroy');
    final call = lib.lookupFunction<_Command, _Run>('cnc_command');
    final count = lib.providesSymbol('cnc_data_count')
        ? lib
              .lookupFunction<Uint32 Function(), int Function()>(
                'cnc_data_count',
              )()
              .clamp(48, 58)
        : 48;
    final ptr = create();
    if (ptr == nullptr) throw StateError('无法初始化 GPU，请检查显卡驱动');

    // Attempt zero-readback GPU surface presentation via native runner
    // (Windows DX12->DXGI GpuSurfaceTexture or macOS Metal->IOSurface FlutterTexture).
    _FrameGpu? renderGpu;
    _GpuHandles? gpuHandles;
    int mainTexId = -1;
    int detailTexId = -1;
    Pointer<UintPtr>? pMain;
    Pointer<UintPtr>? pInset;
    Pointer<Uint32>? pW;
    Pointer<Uint32>? pH;
    Pointer<Uint32>? pHasInset;
    final enableSym = lib.providesSymbol('cnc_enable_gpu')
        ? 'cnc_enable_gpu'
        : lib.providesSymbol('cnc_enable_dxgi')
        ? 'cnc_enable_dxgi'
        : null;
    if ((Platform.isWindows || Platform.isMacOS) &&
        enableSym != null &&
        lib.providesSymbol('cnc_frame_gpu') &&
        lib.providesSymbol('cnc_gpu_handles')) {
      try {
        final exe = Platform.isMacOS
            ? DynamicLibrary.process()
            : DynamicLibrary.executable();
        if (exe.providesSymbol('axis_texture_main_id') &&
            exe.providesSymbol('axis_texture_detail_id') &&
            exe.providesSymbol('axis_texture_present')) {
          final getMainId = exe
              .lookupFunction<Int64 Function(), int Function()>(
                'axis_texture_main_id',
              );
          final getDetailId = exe
              .lookupFunction<Int64 Function(), int Function()>(
                'axis_texture_detail_id',
              );
          final mId = getMainId();
          final dId = getDetailId();
          if (mId >= 0 && dId >= 0) {
            final enableGpu = lib
                .lookupFunction<
                  Uint32 Function(Pointer<Void>),
                  int Function(Pointer<Void>)
                >(enableSym);
            if (enableGpu(ptr) != 0) {
              renderGpu = lib.lookupFunction<_RenderGpu, _FrameGpu>(
                'cnc_frame_gpu',
              );
              gpuHandles = lib.lookupFunction<_GpuHandlesNative, _GpuHandles>(
                'cnc_gpu_handles',
              );
              mainTexId = mId;
              detailTexId = dId;
              pMain = calloc<UintPtr>();
              pInset = calloc<UintPtr>();
              pW = calloc<Uint32>();
              pH = calloc<Uint32>();
              pHasInset = calloc<Uint32>();
            }
          }
        }
      } catch (_) {
        renderGpu = null;
      }
    }

    Json run(Json input) {
      final payload = jsonEncode(input).toNativeUtf8();
      try {
        return jsonDecode(call(ptr, payload, payload.length).toDartString())
            as Json;
      } finally {
        malloc.free(payload);
      }
    }

    final requests = ReceivePort();
    try {
      client.send((requests.sendPort, mainTexId, detailTexId));
      await for (final input in requests) {
        if (input == null) break;
        if (input is Json) {
          client.send(run(input));
          continue;
        }
        final (w, h, t, yaw, pitch, zoom, flags) = input as Request;
        if (renderGpu != null &&
            gpuHandles != null &&
            renderGpu(ptr, w, h, t, yaw, pitch, zoom, flags) != 0) {
          gpuHandles(ptr, pMain!, pInset!, pW!, pH!, pHasInset!);
          final axes = List<double>.of(data(ptr).asTypedList(count));
          final alarm = axes[22] > 0
              ? run({'op': 'status'})['alarm'] as Json?
              : null;
          // Hand off handles to the main isolate so presentation is atomically
          // frame-locked with Flutter UI overlays and stale frames are skipped.
          client.send((
            0,
            pMain.value,
            pInset.value,
            pW.value,
            pH.value,
            pHasInset.value,
            axes,
            alarm,
          ));
          continue;
        }
        final pixels = render(ptr, w, h, t, yaw, pitch, zoom, flags);
        if (pixels == nullptr) throw StateError('渲染中断，请检查可用显存与设备状态');
        final axes = List<double>.of(data(ptr).asTypedList(count));
        final alarm = axes[22] > 0
            ? run({'op': 'status'})['alarm'] as Json?
            : null;
        // No additional request is sent until the main isolate finishes copying this buffer.
        client.send((pixels.address, w, h, axes, alarm));
      }
    } finally {
      if (pMain != null) calloc.free(pMain);
      if (pInset != null) calloc.free(pInset);
      if (pW != null) calloc.free(pW);
      if (pH != null) calloc.free(pH);
      if (pHasInset != null) calloc.free(pHasInset);
      requests.close();
      destroy(ptr);
    }
  } catch (e) {
    client.send(e.toString());
  }
}

/// Commands are serialized with frame requests so native storage has one owner.
/// A slider drag replaces pending visual updates, never the physical sweeps.
class Engine {
  final void Function(Frame) onFrame;
  final void Function(String) onError;
  final _events = ReceivePort();
  SendPort? _workerPort;
  int? _mainTextureId;
  int? _detailTextureId;
  _AxisPresent? _axisPresent;
  int? get mainTextureId => _mainTextureId;
  int? get detailTextureId => _detailTextureId;
  bool _busy = false, _closed = false;
  Request? _next, _inFlight;
  final _service = Stopwatch();
  Json? _request;
  Completer<Json>? _pending;

  Engine(this.onFrame, this.onError) {
    _events.listen(_receive);
    Isolate.spawn(_worker, _events.sendPort).catchError((Object error) {
      _fail(error.toString());
      return Isolate.current;
    });
  }
  Future<Json> command(Json input) {
    if (_closed || _pending != null) throw StateError('仿真内核不可用或仍在计算');
    _next = null;
    _request = input;
    _pending = Completer<Json>();
    _dispatch();
    return _pending!.future;
  }

  void draw(Request value) {
    if (_pending == null) {
      _next = value;
      _dispatch();
    }
  }

  void _dispatch() {
    if (_busy || _workerPort == null) return;
    if (_closed) {
      _workerPort!.send(null);
      _events.close();
    } else if (_request != null || _next != null) {
      _busy = true;
      _inFlight = _next;
      _service
        ..reset()
        ..start();
      _workerPort!.send(_request ?? _next);
      _request = null;
      _next = null;
    }
  }

  void _fail(String text) {
    if (!_closed) onError(text);
    _pending?.completeError(text);
    _pending = null;
    _closed = true;
    _busy = false;
    _dispatch();
    _events.close();
  }

  void _receive(dynamic message) async {
    if (message is (SendPort, int, int)) {
      final (port, mId, dId) = message;
      _workerPort = port;
      _mainTextureId = mId >= 0 ? mId : null;
      _detailTextureId = dId >= 0 ? dId : null;
      if (_mainTextureId != null && (Platform.isWindows || Platform.isMacOS)) {
        try {
          final exe = Platform.isMacOS
              ? DynamicLibrary.process()
              : DynamicLibrary.executable();
          if (exe.providesSymbol('axis_texture_present')) {
            _axisPresent = exe.lookupFunction<_AxisPresentNative, _AxisPresent>(
              'axis_texture_present',
            );
          }
        } catch (_) {
          _axisPresent = null;
        }
      }
      _dispatch();
    } else if (message is SendPort) {
      _workerPort = message;
      _dispatch();
    } else if (message is String) {
      _fail(message);
    } else if (message is Json) {
      _busy = false;
      final pending = _pending;
      _pending = null;
      if (message.containsKey('error')) {
        pending?.completeError(message['error'].toString());
      } else {
        pending?.complete(message);
      }
      _dispatch();
    } else if (message is (int, int, int, int, int, int, List<double>, Json?)) {
      final (_, mainH, insetH, w, h, hasInset, axes, alarm) = message;
      try {
        if (_closed || _pending != null) return;
        // Skip presenting superseded refinement frames or stale view-mode frames
        // when a newer view request is already queued.
        final req = _inFlight!;
        final next = _next;
        if (next != null) {
          final isRefined = (req.$7 & (7 << 23)) != 0;
          const viewMask = ~((7 << 23) | (1 << 26));
          if (isRefined || (req.$7 & viewMask) != (next.$7 & viewMask)) {
            return;
          }
        }
        _axisPresent?.call(mainH, insetH, w, h, hasInset);
        _service.stop();
        onFrame((
          image: null,
          axes: axes,
          time: axes[10],
          alarm: alarm,
          request: req,
          serviceMs: _service.elapsedMicroseconds / 1000,
        ));
      } finally {
        _busy = false;
        _dispatch();
      }
    } else {
      final (address, w, h, axes, alarm) =
          message as (int, int, int, List<double>, Json?);
      try {
        if (_closed || _pending != null) return;
        final bytes = Pointer<Uint8>.fromAddress(
          address,
        ).asTypedList(w * (h + 216) * 4);
        final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
        final descriptor = ui.ImageDescriptor.raw(
          buffer,
          width: w,
          height: h + 216,
          pixelFormat: ui.PixelFormat.rgba8888,
        );
        final codec = await descriptor.instantiateCodec();
        final image = (await codec.getNextFrame()).image;
        codec.dispose();
        descriptor.dispose();
        buffer.dispose();
        if (_closed || _pending != null) {
          image.dispose();
        } else {
          _service.stop();
          onFrame((
            image: image,
            axes: axes,
            time: axes[10],
            alarm: alarm,
            request: _inFlight!,
            serviceMs: _service.elapsedMicroseconds / 1000,
          ));
        }
      } catch (e) {
        _fail(e.toString());
      } finally {
        _busy = false;
        _dispatch();
      }
    }
  }

  void dispose() {
    _closed = true;
    _dispatch();
  }
}

enum Holding {
  jaws,
  rails,
  bonded,
  loose;

  static Holding from(Json setup) {
    if (setup['bonded'] == true) return bonded;
    if (setup['parallels'] == true) return rails;
    return (setup['jaw'] ?? 0) > 0 ? jaws : loose;
  }

  String name(bool round) => switch (this) {
    jaws => round ? '四爪夹持' : '双侧对夹',
    rails => '对夹与平行垫铁',
    bonded => '粘接底板',
    loose => '未夹持',
  };
  bool get hasJaws => this == rails || this == jaws;
  String describe(bool round) => switch (this) {
    jaws =>
      round
          ? '四个固定座沿转台径向槽安装，夹爪从 X、Y 两个方向夹持圆坯。'
          : '夹爪底座固定在转台槽内，两侧夹爪沿 Y 方向对夹。毛坯底面贴合转台。',
    rails => '两侧夹爪沿 Y 方向对夹。两根平行垫铁支承底面，工件抬高 8 mm，通孔需避开垫铁。',
    bonded =>
      '六颗螺钉把底板固定在转台上。工件靠 0.3 mm 灰色胶层粘接，标准机型总抬高 6 mm，全摆角机型 10 mm。仅模拟接触，未校核粘接强度。',
    loose => '仅放置在转台上，没有侧向约束。只用于检查几何，校验会提示未夹紧。',
  };
}

// All times come from the Rust motion planner, including approach and return.
class ToolExchange {
  final int old, next, from, to, line;
  final double start, end;
  final List<double> edges;
  ToolExchange(Json v)
    : old = v['old'],
      next = v['new'],
      from = v['from'],
      to = v['to'],
      line = v['line'],
      start = (v['start'] as num).toDouble(),
      end = (v['end'] as num).toDouble(),
      edges = (v['edges'] as List)
          .cast<num>()
          .map((x) => x.toDouble())
          .toList();
  static const phases = [
    '停转与退刀',
    '主轴定向',
    '刀库进给',
    '刀叉承接 · 松刀',
    '主轴抬升',
    '刀盘转位',
    '主轴落座',
    '拉紧新刀',
    '刀库退回',
    '返回加工位',
  ];
  int index(double t) => edges.takeWhile((e) => e <= t).length;
  String phase(double t) => phases[index(t)];
}

class WorkpieceFlip {
  final double start, end;
  final int line;
  final bool guided;
  const WorkpieceFlip({
    this.guided = false,
    required this.start,
    required this.end,
    required this.line,
  });

  static const phases = [
    '解除装夹 · 停机分离',
    '垂直抬离工位',
    '绕 X 轴 180° 翻转',
    '落位重装对齐',
    '基准复核 · 准备正面',
  ];
  static const stops = [0.0, 0.10, 0.24, 0.76, 0.92, 1.0];

  double get duration => (end - start).clamp(1e-6, double.infinity);
  bool contains(double t) => t >= start && t < end;
  double progress(double t) => ((t - start) / duration).clamp(0.0, 1.0);

  static double _smooth(double x) {
    final v = x.clamp(0.0, 1.0);
    return v * v * (3.0 - 2.0 * v);
  }

  /// Normalized vertical lift [0..1] matching Rust `flip_pose`.
  double liftFactor(double t) {
    final u = progress(t);
    if (u < 0.10) return 0.0;
    if (u < 0.24) return _smooth((u - 0.10) / 0.14);
    if (u < 0.76) return 1.0;
    if (u < 0.92) return 1.0 - _smooth((u - 0.76) / 0.16);
    return 0.0;
  }

  /// Rotation angle in degrees [0..180] around X-axis matching Rust `flip_pose`.
  double angleDeg(double t) => _smooth((progress(t) - 0.24) / 0.52) * 180.0;

  int phaseIndex(double t) {
    final u = progress(t);
    for (int i = 0; i < 5; i++) {
      if (u < stops[i + 1]) return i;
    }
    return 4;
  }

  String stageName(int i) {
    if (guided && i == 0) return '主轴避让 · 夹爪合拢';
    if (guided && i == 4) return '落座复核 · 夹爪退回';
    return phases[i];
  }

  String phase(double t) => stageName(phaseIndex(t));
  double stageMidTime(int i) =>
      start + duration * (stops[i] + stops[i + 1]) * 0.5;
}

enum RotaryMode { highlights, all, off }

class AxisRun {
  final double start, end, da, dc;
  final int first, last, mask, mode;
  final (double, double, double)? travel;
  AxisRun(List row, [List? range])
    : travel = range == null
          ? null
          : (
              (range[0] as num).toDouble(),
              (range[1] as num).toDouble(),
              (range[2] as num).toDouble(),
            ),
      start = (row[0] as num).toDouble(),
      end = (row[1] as num).toDouble(),
      first = row[2],
      last = row[3],
      mask = row[4],
      mode = row[5],
      da = (row[6] as num).toDouble(),
      dc = (row[7] as num).toDouble();
  double get duration => end - start;
  bool get joint => mask == 3 && mode == 1;
  String get label => joint
      ? '五轴联动'
      : "${['', 'A', 'C', 'A/C'][mask]} 轴${mode == 0 ? '转位' : '回转进给'}";
  bool contains(double t) => t >= start && t < end;
}

// Display order only. Native IDs stay stable for saved jobs and diagnostics.
const bliskId = 25;
const rotaryExampleIds = [bliskId, 24, 22, 23];

class Job {
  final Json info;
  final int? exampleId;
  // Saved .axis files carry NC and setup, without an example index.
  late final bool isBlisk =
      exampleId == bliskId ||
      (exampleId == null &&
          guidedFlip &&
          source.findExactLine('(十二叶整体涡轮盘 · 铝合金 Ø120 × 66 · 背面轴颈)') >= 0 &&
          source.findExactLine('AXIS_FLIP_X') >= 0 &&
          source.findExactLine('(第 12 流道 · 两层开粗与双侧精铣)') >= 0);
  bool get isRotaryExample => rotaryExampleIds.contains(exampleId) || isBlisk;
  bool get guidedFlip =>
      info['setup']?['round'] == true &&
      info['setup']?['bonded'] == true &&
      info['setup']?['drive']?['full_tilt'] == true &&
      info['setup']?['drive']?['riser_26'] == true;

  late final _passages = isBlisk
      ? rotations.where((r) => r.joint).toList()
      : const <AxisRun>[];

  String? passageLabel(AxisRun? run) {
    if (run == null || _passages.length != 48) return null;
    final index = _passages.indexOf(run);
    if (index < 0) return null;
    const passes = ['外缘开粗', '深部开粗', '精铣侧面一', '精铣侧面二'];
    return '流道 ${index ~/ 4 + 1}/12 · ${passes[index % 4]}';
  }

  RotaryMode get defaultRotaryMode =>
      isRotaryExample ? RotaryMode.all : RotaryMode.highlights;
  final String name;
  final LineSource source;
  // Resolve the operation once from the current program, including saved imports.
  late final int bossMarker = source.findExactLine('(BOSS WALL FINISH)');
  Job(this.info, this.name, {this.exampleId})
    : source = LineSource(info['code'] as String);
  Json get setup => info['setup'] as Json;
  List<Json> get materials =>
      (info['materials'] as List? ?? const []).cast<Json>();
  String get materialName =>
      materials
          .where((p) => p['id'] == setup['material'])
          .firstOrNull?['name'] ??
      '自定义';
  Holding get holding => Holding.from(setup);
  bool get hasRiser =>
      holding == Holding.bonded &&
      setup['drive']?['full_tilt'] == true &&
      setup['drive']?['riser_26'] == true;
  String get fixtureName => hasRiser ? '增高粘接底板' : holding.name(setup['round']);
  String get fixtureDescription => hasRiser
      ? '粘接底板加装 26 mm 增高座，工件底面距转台 36 mm。仅模拟接触，未校核粘接强度。'
      : holding.describe(setup['round']);
  double get duration => (info['total'] as num).toDouble();
  late final exchanges = (info['changes'] as List? ?? const [])
      .cast<Json>()
      .map(ToolExchange.new)
      .toList();
  ToolExchange? nextExchange(double t) {
    int l = 0, r = exchanges.length;
    while (l < r) {
      final mid = (l + r) ~/ 2;
      if (exchanges[mid].end <= t) {
        l = mid + 1;
      } else {
        r = mid;
      }
    }
    return l == exchanges.length ? null : exchanges[l];
  }

  ToolExchange? exchange(double t) {
    final c = nextExchange(t);
    return c != null && c.start <= t ? c : null;
  }

  late final WorkpieceFlip? flipEvent = () {
    final win = info['flip_window'];
    if (win is Map) {
      final s = (win['start'] as num?)?.toDouble();
      final e = (win['end'] as num?)?.toDouble();
      final ln = (win['line'] as num?)?.toInt() ?? 0;
      if (s != null && e != null && e > s) {
        return WorkpieceFlip(start: s, end: e, line: ln, guided: guidedFlip);
      }
    }
    final flipEnd = (info['flip'] as num?)?.toDouble();
    if (flipEnd != null && flipEnd > 0) {
      return WorkpieceFlip(
        start: (flipEnd - 30.0).clamp(0.0, flipEnd),
        end: flipEnd,
        line: 0,
      );
    }
    return null;
  }();

  WorkpieceFlip? activeFlip(double t) {
    final f = flipEvent;
    return f != null && f.contains(t) ? f : null;
  }

  late final List<AxisRun> rotations = () {
    final rows = (info['timeline']?['runs'] as List? ?? const []).cast<List>();
    final ranges = info['timeline']?['ranges'] as List?;
    return [
      for (final (i, row) in rows.indexed)
        AxisRun(row, ranges?.length == rows.length ? ranges![i] as List : null),
    ];
  }();
  late final List<AxisRun> highlights = () {
    // Protect the first and the longest example of each kind. Thousands of
    // repeated scallop strokes should not turn a fast replay into a full shift.
    final longest = <int, AxisRun>{}, first = <int, AxisRun>{};
    for (final r in rotations) {
      final id = r.mask + 4 * r.mode;
      first.putIfAbsent(id, () => r);
      if (r.duration > (longest[id]?.duration ?? -1)) longest[id] = r;
    }
    return {...first.values, ...longest.values}.toList()
      ..sort((a, b) => a.start.compareTo(b.start));
  }();
  late final AxisRun? focusRun = () {
    AxisRun? best;
    for (final r in highlights) {
      final rank = r.joint
          ? 3
          : r.mode != 0
          ? 2
          : 1;
      final current = best == null
          ? 0
          : best.joint
          ? 3
          : best.mode != 0
          ? 2
          : 1;
      if (rank > current || (rank == current && r.duration > best!.duration)) {
        best = r;
      }
    }
    return best;
  }();
  AxisRun? nextRotation(double t, {RotaryMode mode = RotaryMode.all}) {
    if (mode == RotaryMode.off) return null;
    final rows = mode == RotaryMode.all ? rotations : highlights;
    int l = 0, r = rows.length;
    while (l < r) {
      final i = (l + r) ~/ 2;
      if (rows[i].end <= t) {
        l = i + 1;
      } else {
        r = i;
      }
    }
    return l == rows.length ? null : rows[l];
  }

  AxisRun? rotation(double t, {RotaryMode mode = RotaryMode.all}) {
    final r = nextRotation(t, mode: mode);
    return r != null && r.contains(t) ? r : null;
  }

  AxisRun? engagedRun(Json? peak) {
    if (peak == null || (peak['mm3'] as num) <= 0) return null;
    final start = (peak['start'] as num).toDouble();
    final end = (peak['end'] as num).toDouble();
    final line = peak['line'] as int;
    final r = rotation((start + end) * .5);
    if (r == null ||
        !r.joint ||
        line < r.first ||
        line > r.last ||
        start < r.start ||
        end > r.end ||
        end <= start) {
      return null;
    }
    return r;
  }

  double advance(
    double t,
    double dt,
    double rate, {
    bool observe = true,
    RotaryMode? rotary,
    bool focused = false,
  }) {
    final c = observe ? nextExchange(t) : null;
    final f = observe ? flipEvent : null;
    final r = nextRotation(t, mode: rotary ?? defaultRotaryMode);
    double next = t + dt * rate;
    if (c != null) {
      next = t < c.start
          ? next.clamp(t, c.start)
          : (t + dt * rate.clamp(0.0, 1.0)).clamp(t, c.end);
    }
    if (f != null && t < f.end) {
      // Pace the 30s workpiece flip at ~5x (~6s wall time) when fast-forwarding
      // so the 3D flip-over animation and prompt are always clearly visible.
      final flipRate = rate <= 1.0 ? rate : rate.clamp(0.0, 5.0);
      next = t < f.start
          ? next.clamp(t, f.start)
          : (t + dt * flipRate).clamp(t, f.end);
    }
    if (r == null) return next;
    if (t < r.start) return next.clamp(t, r.start);
    // For long flank cuts bound the time compression per pass. Explicit
    // single-stroke replays and all tool changes remain at most real time.
    final cap = rate <= 1
        ? 1.0
        : isBlisk && !focused
        ? (r.duration / (r.joint ? 2.4 : .42)).clamp(.01, 20.0)
        : (r.duration / 1.2).clamp(.01, 1.0);
    return (t + dt * rate.clamp(0.0, cap)).clamp(t, next.clamp(t, r.end));
  }

  List get lines => info['lines'] as List;
  bool get hasTarget => info['model'] != null;
  Json tool(int index) => setup['tools'][index] as Json;
  int indexFor(int line) {
    int l = 0, r = lines.length;
    while (l < r) {
      final mid = (l + r) ~/ 2;
      if (lines[mid][0] < line) {
        l = mid + 1;
      } else {
        r = mid;
      }
    }
    return l.clamp(0, lines.length - 1);
  }

  double lineTime(int line, int delta) {
    final index = (indexFor(line) + delta).clamp(0, lines.length - 1);
    return (lines[index][1] as num).toDouble();
  }
}
