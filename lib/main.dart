import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'package:file_selector/file_selector.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'engine.dart';
import 'diagnostics.dart';
import 'editor.dart';
import 'panels.dart';
import 'viewport.dart';
import 'solid_import.dart';
import 'section.dart';
import 'rest.dart';
import 'rotary.dart';
import 'sampling.dart';
import 'workholding.dart';

void main(List<String> args) => runApp(
  CncApp(
    auditKey: args
        .where((a) => a.startsWith('--audit='))
        .firstOrNull
        ?.substring(8),
    showParts: args.contains('--parts'),
    showRose: args.contains('--rose'),
    restKey: args
        .where((a) => a.startsWith('--rest='))
        .firstOrNull
        ?.substring(7),
    sectionKey: args
        .where((a) => a.startsWith('--section='))
        .firstOrNull
        ?.substring(10),
  ),
);

class CncApp extends StatelessWidget {
  const CncApp({
    this.auditKey,
    this.restKey,
    this.showParts = false,
    this.showRose = false,
    this.sectionKey,
    super.key,
  });
  final String? sectionKey;
  final String? restKey;
  final String? auditKey;
  final bool showParts, showRose;
  @override
  Widget build(BuildContext context) => MaterialApp(
    title: '数控铣削仿真',
    debugShowCheckedModeBanner: false,
    locale: const Locale('zh', 'CN'),
    supportedLocales: const [Locale('zh', 'CN')],
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    theme: ThemeData(
      fontFamily: Platform.isMacOS ? 'PingFang SC' : 'Microsoft YaHei UI',
      fontFamilyFallback: const [
        'PingFang SC',
        'Hiragino Sans GB',
        'Microsoft YaHei UI',
        'Noto Sans CJK SC',
      ],
      colorScheme:
          ColorScheme.fromSeed(
            brightness: Brightness.dark,
            seedColor: accent,
          ).copyWith(
            primary: accent,
            surface: panel,
            onSurface: ink,
            onPrimary: ground,
          ),
      brightness: Brightness.dark,
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
          backgroundColor: accent,
          foregroundColor: ground,
          shape: const RoundedRectangleBorder(),
        ),
      ),
      textButtonTheme: TextButtonThemeData(
        style: TextButton.styleFrom(shape: const RoundedRectangleBorder()),
      ),
      snackBarTheme: const SnackBarThemeData(
        backgroundColor: wash,
        contentTextStyle: TextStyle(color: ink),
      ),
      scaffoldBackgroundColor: panel,
      iconTheme: const IconThemeData(color: ink, size: 17),
      popupMenuTheme: const PopupMenuThemeData(color: wash),
      dividerColor: line,
      splashFactory: NoSplash.splashFactory,
    ),
    home: Simulator(
      showParts: showParts,
      showRose: showRose,
      sectionKey: sectionKey,
      auditKey: auditKey,
      restKey: restKey,
    ),
  );
}

class Simulator extends StatefulWidget {
  const Simulator({
    this.auditKey,
    this.restKey,
    super.key,
    this.createEngine = Engine.new,
    this.showParts = false,
    this.showRose = false,
    this.sectionKey,
  });
  final bool showParts, showRose;
  final String? sectionKey;
  final String? restKey;
  final String? auditKey;
  final Engine Function(void Function(Frame), void Function(String))
  createEngine;
  @override
  State<Simulator> createState() => _SimulatorState();
}

class _SimulatorState extends State<Simulator>
    with SingleTickerProviderStateMixin {
  late final Ticker ticker;
  late final Engine engine;
  final playbackFocus = FocusNode(debugLabel: 'AXIS playback');
  final frameNotifier = ValueNotifier<Frame?>(null);
  final scrubTimeNotifier = ValueNotifier<double>(0.0);
  final programKeyNotifier = ValueNotifier<(int, int, bool, int)>((
    0,
    0,
    false,
    0,
  ));
  final telemetryNotifier = ValueNotifier<List<double>>(List.filled(32, 0.0));
  double _lastTelemetryTime = -1;
  int _lastTelemetryLine = -1;
  int _lastTelemetryTool = -2;
  bool _lastTelemetryAlarm = false;
  Frame? get frame => frameNotifier.value;
  set frame(Frame? v) {
    frameNotifier.value = v;
    if (v == null) {
      _lastTelemetryTime = -1;
      _lastTelemetryLine = -1;
      _lastTelemetryTool = -2;
      _lastTelemetryAlarm = false;
      programKeyNotifier.value = (0, 0, false, identityHashCode(job));
      telemetryNotifier.value = empty;
    } else {
      final line = v.axes[11].toInt();
      final tool = v.axes[12].toInt();
      final hasAlarm = v.axes[22] > 0 || v.alarm != null;
      programKeyNotifier.value = (line, tool, hasAlarm, identityHashCode(job));
      if (v.time != _lastTelemetryTime ||
          line != _lastTelemetryLine ||
          tool != _lastTelemetryTool ||
          hasAlarm != _lastTelemetryAlarm) {
        _lastTelemetryTime = v.time;
        _lastTelemetryLine = line;
        _lastTelemetryTool = tool;
        _lastTelemetryAlarm = hasAlarm;
        telemetryNotifier.value = v.axes;
      }
    }
  }

  Job? job;
  Job? beforeRest;
  Json? report, probe, basePoint;
  bool previewing = false, fixtureOnly = false;
  bool contacts = false;
  Json? seating;
  List get workpieces => job?.info['workpieces'] as List? ?? const [];
  bool wide = false, cabin = false, measuring = false, machineCoords = false;
  bool inspecting = false, overviewDetail = false;
  double doorPhase = 0;
  bool get showDetail => wide ? overviewDetail : detail;
  void closeInspection() {
    inspecting = false;
    if (playing && doorPhase > 0 && (time >= total || frame?.alarm != null)) {
      time = 0;
    }
    doorPhase = 0;
  }

  void toggleDoor() => change(() {
    inspecting = !inspecting;
    playing = false;
  });

  void toggleDetail() => change(() {
    if (wide) {
      overviewDetail = !overviewDetail;
    } else {
      detail = !detail;
    }
    if (showDetail) {
      showTool = true;
      machine = true;
    }
  });
  String get viewMode => wide
      ? '整机'
      : cabin
      ? '加工舱'
      : follow
      ? '跟刀'
      : !auto && pitch > 1.56
      ? '俯视'
      : !auto && !machine && pitch < 0
      ? '实料底视'
      : '工位';
  // Keep the viewpoint on the outgoing side of the cut. The tool and table
  // follow the simulated pose, with no camera orbit around the C axis.
  void rotaryView() {
    wide = cabin = follow = auto = false;
    final blisk = job?.isBlisk ?? false;
    yaw = blisk ? .48 : -.82;
    pitch = blisk ? .38 : .34;
    zoom = blisk ? .82 : .58;
  }

  void view(String mode) => change(() {
    previewing = fixtureOnly = false;
    zoom = 1;
    wide = mode == '整机';
    if (!wide) closeInspection();
    cabin = mode == '加工舱';
    follow = mode == '跟刀';
    measuring = mode == '测量';
    if (wide || cabin || follow) {
      showTool = true;
      machine = true;
    }
    if (mode == '实料底视') {
      auto = machine = showTool = trace = heat = false;
      yaw = .23;
      pitch = -1.02;
      zoom = 1.14;
    } else if (measuring || mode == '俯视') {
      showTool = false;
      wide = false;
      follow = false;
      auto = false;
      yaw = 0;
      pitch = 1.568;
    } else {
      auto = true;
      if (mode == '工位') {
        if (job?.isRotaryExample == true) rotaryView();
        showTool = true;
        machine = true;
      }
    }
    if (measuring) {
      playing = false;
      probe = null;
      basePoint = null;
    }
  });
  String? error;
  int width = 0, height = 0;
  final sampling = ViewSampling();
  Timer? refineTimer;
  Request? wanted;
  bool movingCamera = false;
  bool get inMotion =>
      playing || scrubbing || (wide && doorPhase != (inspecting ? 1 : 0));
  double time = 0, speed = 32, zoom = 1, yaw = 0, pitch = .7;
  bool inspectingAll = false;
  bool observeChanges = true;
  ToolExchange? replay;
  AxisRun? axisReplay;
  RotaryMode? rotaryChoice;
  RotaryMode get rotaryMode =>
      rotaryChoice ?? job?.defaultRotaryMode ?? RotaryMode.highlights;
  bool playing = false,
      auto = true,
      trace = true,
      showCoolant = true,
      detail = true,
      machine = true,
      heat = false,
      rawStock = false,
      showTool = true,
      full = false,
      scrubbing = false,
      follow = false,
      busy = false;
  Duration? previous;
  final empty = List.filled(32, 0.0);
  List<double> get d => frame?.axes ?? empty;
  double get total => job?.duration ?? 1;
  double get shown => scrubbing ? time : frame?.time ?? time;
  final watch = Stopwatch()..start();
  int frames = 0;
  double fps = 0;
  @override
  void initState() {
    super.initState();
    engine = widget.createEngine((next) {
      final refined = ViewSampling.stage(next.request.$7) != 0;
      // The worker can finish one sample after a drag, seek or command.
      // Never replace a moving tool with an obsolete paused frame.
      if (!mounted || refined && (next.request != wanted || inMotion || busy)) {
        next.image?.dispose();
        return;
      }
      final old = frame;
      if (!refined &&
          (inMotion || movingCamera) &&
          next.request.$7 & (8 | (1 << 22)) == 0) {
        sampling.record(
          next.serviceMs,
          next.axes[30],
          compact: ViewSampling.compact(width, height),
          enhanced: next.request.$7 & ViewSampling.liveFlag != 0,
        );
      }
      if (!refined) frames++;
      if (!refined && watch.elapsedMilliseconds >= 650) {
        fps = 1000 * frames / watch.elapsedMilliseconds;
        frames = 0;
        watch.reset();
      }
      final stopForAlarm =
          next.alarm != null &&
          !scrubbing &&
          time >= next.time &&
          doorPhase == 0;
      frame = next;
      if (stopForAlarm) {
        setState(() {
          playing = false;
          time = next.time;
        });
      }
      old?.image?.dispose();
      scheduleRefinement(next);
    }, (s) => setState(() => error = s));
    ticker = createTicker((elapsed) {
      final dt = previous == null
          ? 0.0
          : (elapsed - previous!).inMicroseconds / 1e6;
      previous = elapsed;
      if (busy || error != null || scrubbing) {
        return;
      }
      // The sliding guard has its own wall clock. No NC time elapses while
      // the door travels, even when resuming at high playback multipliers.
      if (wide && doorPhase != (inspecting ? 1 : 0)) {
        doorPhase = (doorPhase + (inspecting ? 1 : -1) * dt.clamp(0, .1) / 1.15)
            .clamp(0, 1);
        if (doorPhase == 0 &&
            playing &&
            (time >= total || frame?.alarm != null)) {
          positionAt(0);
        }
        render();
        return;
      }
      if (!playing || frame == null || inspecting) return;
      final j = job!;
      // Do not skip a transfer when an earlier stock seek is still rendering.
      if (replay != null && j.exchange(time) != replay) replay = null;
      final observe = replay != null || observeChanges;
      final changing = observe && j.exchange(time) != null;
      if (changing && (time - frame!.time).abs() > .10) return;
      final effective = axisReplay == null ? rotaryMode : RotaryMode.all;
      final run = j.rotation(time, mode: effective);
      if (run != null &&
          (time - frame!.time).abs() > math.min(.08, run.duration * .1)) {
        return;
      }
      time = j.advance(
        time,
        dt.clamp(0, .08),
        speed,
        observe: observe,
        rotary: effective,
        focused: axisReplay != null,
      );
      if (axisReplay != null && time >= axisReplay!.end) {
        time = axisReplay!.end;
        axisReplay = null;
        setState(() => playing = false);
      }
      if (replay != null && time >= replay!.end) {
        time = replay!.end;
        replay = null;
        setState(() => playing = false);
      }
      if (time >= total) {
        positionAt(total);
        setState(() => playing = false);
      }
      render();
    })..start();
    if (widget.auditKey != null) {
      loadPart(widget.auditKey!).then((_) {
        if (mounted && job != null) inspectAll();
      });
    } else if (widget.restKey != null) {
      openRest(widget.restKey!);
    } else if (widget.sectionKey != null) {
      openSection(widget.sectionKey!);
    } else if (widget.showRose) {
      loadPart('rose');
    } else if (widget.showParts) {
      loadPart('impeller').then((_) {
        if (mounted && job != null) library(parts: true);
      });
    } else {
      example(rotaryExampleIds.first, autoPlay: true);
    }
  }

  Future<void> openSection(String key) async {
    await loadPart(key);
    if (!mounted || job == null) return;
    await verify();
    if (!mounted ||
        report == null ||
        report!['alarm'] != null ||
        report!['solid']?['available'] != true) {
      return;
    }
    await showDialog<void>(
      context: context,
      builder: (_) => SectionDialog(
        job: job!,
        solid: report!['solid'],
        read: engine.command,
      ),
    );
  }

  Future<void> openRest(String key) async {
    await loadPart(key, optimized: false);
    if (!mounted || job == null) return;
    await verify();
    final solid = report?['solid'];
    if (!mounted || report?['alarm'] != null || solid?['available'] != true) {
      return;
    }
    if (solid['high'] == 0 || solid['deep'] != 0) {
      await inspectReport();
      return;
    }
    final draft = await showDialog<Json>(
      context: context,
      barrierDismissible: false,
      builder: (_) => RestDialog(
        job: job!,
        solid: solid,
        read: engine.command,
        autoPreview: true,
      ),
    );
    if (!mounted) return;
    playbackFocus.requestFocus();
    if (draft != null) await applyRest(draft);
  }

  void scheduleRefinement(Frame drawn) {
    final req = drawn.request;
    if (busy || inMotion || req != wanted || drawn.alarm != null) {
      return;
    }
    final restore = req.$1 != width || req.$2 != height;
    if (!sampling.canRefine(req.$7) && !restore) return;
    final stage = ViewSampling.stage(req.$7);
    refineTimer?.cancel();
    refineTimer = Timer(
      stage == 0 ? ViewSampling.settle : ViewSampling.gap,
      () {
        if (!mounted || busy || error != null || inMotion || wanted != req) {
          return;
        }
        if (restore && !sampling.canRefine(req.$7)) {
          render();
          return;
        }
        movingCamera = false;
        // One outstanding pair at a time. The next is scheduled only
        // once Flutter has accepted this one and the pose is still current.
        wanted = (
          width,
          height,
          req.$3,
          req.$4,
          req.$5,
          req.$6,
          (req.$7 & ~ViewSampling.liveFlag) + (1 << ViewSampling.shift),
        );
        engine.draw(wanted!);
      },
    );
  }

  void render({bool camera = false}) {
    refineTimer?.cancel();
    wanted = null;
    if (width == 0 || job == null || error != null || busy) return;
    movingCamera = camera;
    final (w, h) = (inMotion || camera) && !measuring && !heat && !rawStock
        ? sampling.motionSize(width, height)
        : (width, height);
    final transfer =
        job!.isRotaryExample && machine && job!.exchange(time) != null;
    wanted = (
      w,
      h,
      time,
      yaw,
      pitch,
      transfer && !auto ? 1.0 : zoom,
      (auto || transfer ? 1 : 0) |
          (sampling.live(width, height) && !rawStock && !measuring && !heat
              ? ViewSampling.liveFlag
              : 0) |
          (trace ? 2 : 0) |
          (machine ? 4 : 0) |
          (heat && pitch >= 0 ? 8 : 0) |
          (rawStock || measuring ? 1 << 22 : 0) |
          (showDetail && showTool ? 16 : 0) |
          (showTool ? 0 : 32) |
          (follow ? 64 : 0) |
          (wide ? 128 : 0) |
          (cabin ? 256 : 0) |
          (showCoolant ? 512 : 0) |
          ((Curves.easeInOut.transform(doorPhase) * 255).round() << 10) |
          (inspecting || doorPhase > 0 ? 1 << 18 : 0) |
          (fixtureOnly
              ? (1 << 20) | (contacts ? 1 << 21 : 0)
              : previewing
              ? 1 << 19
              : 0),
    );
    engine.draw(wanted!);
  }

  @override
  void dispose() {
    refineTimer?.cancel();
    playbackFocus.dispose();
    ticker.dispose();
    engine.dispose();
    frame?.image?.dispose();
    frameNotifier.dispose();
    scrubTimeNotifier.dispose();
    programKeyNotifier.dispose();
    telemetryNotifier.dispose();
    super.dispose();
  }

  void change(VoidCallback fn, {bool camera = false}) {
    setState(fn);
    render(camera: camera);
  }

  // This camera renders the machined stock at M30. The CAD preview uses
  // a separate flag and must never replace the simulated workpiece here.
  void positionAt(double seconds) {
    final wasDone = time >= total;
    time = seconds.clamp(0, total);
    if (job?.isRotaryExample != true || !job!.hasTarget) return;
    if (time >= total) {
      previewing = fixtureOnly = false;
      machine = showTool = trace = heat = false;
      wide = cabin = follow = auto = measuring = false;
      yaw = .76;
      pitch = job!.isBlisk
          ? .83
          : job!.exampleId == 24
          ? .78
          : .53;
      zoom = job!.isBlisk
          ? 1.20
          : job!.exampleId == 24
          ? 1.19
          : 1.04;
    } else if (wasDone) {
      machine = showTool = true;
      rotaryView();
    }
  }

  void seek(double x) => change(() {
    exitPreview();
    closeInspection();
    probe = null;
    basePoint = null;
    positionAt(x);
    if (job?.exchange(time) != replay) replay = null;
    axisReplay = null;
    playing = false;
  });
  void step(int delta) {
    final j = job;
    if (j == null) return;
    final current = d[11].toInt();
    if (delta == 1 && j.indexFor(current) == j.lines.length - 1) {
      seek(total);
      return;
    }
    seek(j.lineTime(current, delta));
  }

  void play() => change(() {
    exitPreview();
    if (measuring) {
      measuring = false;
      showTool = true;
      machine = true;
    }
    if (!playing && doorPhase == 0 && (time >= total || frame?.alarm != null)) {
      positionAt(0);
    }
    playing = !playing;
    if (playing) {
      inspecting = false;
      frames = 0;
      watch.reset();
    }
  });
  void manual() {
    if (auto) {
      yaw = d[5];
      pitch = d[6];
      auto = false;
    }
  }

  void reset() =>
      previewing ? change(fixtureOnly ? showFixture : showDesign) : view('工位');
  void drag(DragUpdateDetails v) {
    final switched = auto;
    if (switched) manual();
    yaw -= v.delta.dx * .007;
    pitch = (pitch + v.delta.dy * .006).clamp(
      fixtureOnly
          ? .05
          : previewing || !machine
          ? -1.568
          : .10,
      1.568,
    );
    if (switched) setState(() {});
    render(camera: true);
  }

  void scroll(PointerSignalEvent e) {
    if (e is PointerScrollEvent) {
      zoom = (zoom * math.exp(-e.scrollDelta.dy * .0012)).clamp(.42, 3.5);
      render(camera: true);
    }
  }

  void notice(String message) {
    if (!mounted) return;
    ScaffoldMessenger.of(context)
      ..clearSnackBars()
      ..showSnackBar(
        SnackBar(content: Text(message), duration: const Duration(seconds: 5)),
      );
  }

  Future<void> guarded(Future<void> Function() fn) async {
    if (busy) return;
    refineTimer?.cancel();
    wanted = null;
    setState(() {
      playing = false;
      busy = true;
    });
    try {
      await fn();
    } catch (e) {
      if (!mounted) return;
      if (job == null) {
        setState(() => error = e.toString());
      } else {
        notice(e.toString());
      }
    } finally {
      if (mounted) {
        setState(() {
          busy = false;
          inspectingAll = false;
        });
        render();
      }
    }
  }

  void accept(Job j, {bool autoPlay = false, double rate = 1}) {
    if (!mounted) return;
    sampling.reset();
    frame?.image?.dispose();
    setState(() {
      job = j;
      beforeRest = null;
      replay = null;
      axisReplay = null;
      seating = null;
      previewing = fixtureOnly = false;
      frame = null;
      time = 0;
      report = null;
      probe = null;
      basePoint = null;
      closeInspection();
      wide = autoPlay;
      cabin = false;
      measuring = false;
      machine = true;
      playing = autoPlay;
      speed = rate;
      auto = true;
      showTool = true;
      follow = false;
      zoom = 1;
      heat = false;
      rawStock = false;
      trace = !autoPlay;
      if (j.isRotaryExample) {
        rotaryView();
        trace = false;
      }
    });
  }

  void showDesign() {
    closeInspection();
    fixtureOnly = false;
    previewing = true;
    playing = measuring = wide = cabin = follow = auto = false;
    heat = false;
    final key = job!.info['part']?['key'];
    yaw = key == 'yoke'
        ? .88
        : key == 'rose'
        ? .28
        : .45;
    pitch = key == 'rose' ? .88 : .68;
    zoom = key == 'rose' ? 1.19 : 1.08;
  }

  void showFixture() {
    showDesign();
    fixtureOnly = true;
    yaw = .43;
    pitch = .88;
    zoom = 1;
  }

  void exitPreview() {
    if (!previewing) return;
    previewing = fixtureOnly = false;
    showTool = machine = auto = true;
    zoom = 1;
  }

  Future<void> loadPart(String key, {bool optimized = true}) =>
      guarded(() async {
        final data = await engine.command({
          'op': 'workpiece',
          'key': key,
          'optimized': optimized,
        });
        if (!mounted) return;
        final part = data['part'];
        data['workpiecePass'] =
            "${data['optimized'] == true
                ? key == 'rocker'
                      ? '台阶与外壁精修'
                      : key == 'rose'
                      ? '黄铜整料双面球刀精修'
                      : '多方向补切'
                : key == 'rose'
                ? '整料双面铣削'
                : part['complete']
                ? '四刀联用'
                : data['flip'] != null
                ? '双面分层 CAM'
                : '分层 CAM'}  ·  ${part['operation']}";
        accept(
          Job(data, data['part']['title']),
          rate: data['total'] > 5000 ? 512 : 32,
        );
        setState(() {
          trace = false;
          showDesign();
        });
      });

  Future<void> example(int id, {bool autoPlay = false, bool control = false}) =>
      guarded(() async {
        final data = await engine.command({
          'op': 'example',
          'id': id,
          'control': control,
        });
        accept(
          Job(
            data,
            control ? '错刀对照 · ${data["control"]}' : data['catalog'][id][1],
            exampleId: id,
          ),
          autoPlay: autoPlay || rotaryExampleIds.contains(id),
          rate: rotaryExampleIds.contains(id)
              ? 64
              : id == 21
              ? 2
              : id == 0
              ? 32
              : id == 1
              ? 8
              : 1,
        );
      });
  Future<void> draft({
    String? code,
    String? name,
    Json? setup,
    String? stl,
    int tab = 0,
  }) async {
    if (!mounted) return;
    final j = job!;
    final result = await showDialog<Job>(
      context: context,
      barrierDismissible: false,
      builder: (_) => JobEditor(
        engine: engine,
        materials: j.materials,
        setup: setup ?? j.setup,
        code: code ?? j.info['code'],
        name: name ?? j.name,
        stl: stl,
        custom: j.info["custom"] == true && stl == null,
        keepTarget: code == null && j.hasTarget && stl == null,
        tab: tab,
      ),
    );
    if (result != null) accept(result);
  }

  void edit([int tab = 0]) => guarded(() => draft(tab: tab));
  Future<void> configureStock() async {
    final j = job!;
    final resume = playing;
    await guarded(() async {
      final choice = await showDialog<StockDecision>(
        context: context,
        builder: (_) => WorkholdingDialog(j, d[17], d[16]),
      );
      if (!mounted) return;
      if (choice == null) {
        setState(() => playing = resume && frame?.alarm == null);
        return;
      }
      if (choice.inspect) {
        final area = await engine.command({'op': 'seating', 'time': time});
        if (!mounted) return;
        setState(() {
          seating = area;
          contacts = false;
          showFixture();
        });
        return;
      }
      final draft = choice.setup;
      if (choice.remount) {
        final result = await engine.command({
          'op': 'load',
          'setup': draft,
          'code': j.info['code'],
          'retain': true,
          'keep_target': j.hasTarget,
        });
        if (!mounted) return;
        result['workpiecePass'] = j.info['workpiecePass'];
        result['control'] = j.info['control'];
        accept(Job(result, j.name), rate: speed);
        notice('已更换为${job!.fixtureName}，仿真回到起点。请重新全程校验。');
      } else {
        final result = await engine.command({
          'op': 'material',
          'material': draft['material'],
          'density': draft['density'],
          'kc': draft['kc'],
        });
        if (!mounted) return;
        setState(() {
          j.info['setup'] = result['setup'];
          report = null;
          heat = false;
          playing = resume && frame?.alarm == null;
        });
        notice('材质已更新为${j.materialName}，保留刀路和余料。全程校验可重新计算峰值负载。');
      }
    });
  }

  static const validationModels = {
    'seat': '多级沉孔座',
    'step': '双面交叉槽',
    'saddle': '圆弧导向槽',
    'bowl': '偏心球窝 · 五轴随形',
  };
  void open(String kind) {
    if (kind == 'parts') {
      library(parts: true);
      return;
    }
    if (kind == 'cases') {
      library();
      return;
    }
    guarded(() async {
      if (validationModels.containsKey(kind)) {
        final source = await rootBundle.loadString(
          'cad/advanced/validation/$kind.axis',
        );
        final data = jsonDecode(source) as Json;
        final info = await engine.command({...data, 'op': 'load'});
        info['workpiecePass'] = switch (kind) {
          'seat' => '多级孔与背面沉台 · 粗铣与小刀清根',
          'saddle' => '等截面纵向精修 · A 轴逐行定位',
          'bowl' => '偏心球窝 · Φ3 球刀随形 · 正交精修',
          _ => '正反面交叉槽 · 翻面复核',
        };
        accept(Job(info, validationModels[kind]!), rate: 32);
        setState(showDesign);
        return;
      }
      if (kind == 'both' || kind == 'no_back') {
        final source = await rootBundle.loadString(
          'cad/advanced/models/rail/$kind.axis',
        );
        final data = jsonDecode(source) as Json;
        final info = await engine.command({...data, 'op': 'load'});
        info['workpiecePass'] = kind == 'both'
            ? '双面导轨   ·   背面交叉槽、正面导向槽与台阶'
            : '漏铣对照   ·   保留正面刀路，省略背面交叉槽';
        accept(
          Job(info, kind == 'both' ? '双面导轨 · 完整刀路' : '双面导轨 · 漏铣背面'),
          rate: 64,
        );
        setState(showDesign);
        return;
      }
      if (kind == 'new') {
        await draft(
          name: '新建程序',
          code:
              'G21 G90 G17 G94\nT1 M6\nM3 S6000\nG0 X0 Y0 Z5\n\nG0 Z25\nM5\nM30',
        );
        return;
      }
      final file = await openFile(
        acceptedTypeGroups: [
          switch (kind) {
            'solid' => const XTypeGroup(
              label: 'CAD 实体',
              extensions: ['step', 'stp', 'stl'],
            ),
            'reference' ||
            'blank' ||
            'stl' => const XTypeGroup(label: '三角网格模型', extensions: ['stl']),
            'job' => const XTypeGroup(
              label: '仿真工程',
              extensions: ['axis', 'json'],
            ),
            _ => const XTypeGroup(
              label: '数控程序',
              extensions: [
                'nc',
                'tap',
                'gcode',
                'cnc',
                'ngc',
                'txt',
                'mpf',
                'iso',
              ],
            ),
          },
        ],
      );
      if (file == null) return;
      if (kind == 'solid') {
        if (!mounted) return;
        final imported = await importSolid(
          context,
          engine,
          file.path,
          file.name,
          job!.materials,
        );
        if (imported == null || !mounted) return;
        accept(imported, rate: imported.duration > 5000 ? 512 : 32);
        if (imported.info['design'] == true) setState(showDesign);
        notice('已生成 ${imported.info['segments']} 个运动段，可播放去料或全程校验。');
        return;
      }
      if (kind == 'blank') {
        final info = await engine.command({
          'op': 'blank',
          'path': file.path,
          'setup': job!.setup,
          'code': '(STL 毛坯 · 请选择数控程序或编辑刀路)\nG21 G17 G90 G94\nG0 Z20\nM30',
        });
        accept(Job(info, file.name));
        notice('已载入封闭毛坯，自动对齐顶面中心，夹爪已关闭。导入程序或编辑刀路可继续试切。');
        return;
      }
      if (kind == 'reference') {
        final j = job!;
        final info = await engine.command({
          'op': 'reference',
          'setup': j.setup,
          'code': j.info['code'],
          'path': file.path,
          'retain': true,
        });
        accept(Job(info, j.name));
        notice('已关联 ${file.name}，保留程序与毛坯。全程校验可比较封闭实体与实际余料。');
        return;
      }
      if (kind == 'stl') {
        await draft(name: file.name, stl: file.path);
        return;
      }
      if (await file.length() > 78000000) throw '文件过大，请分段打开';
      final source = await file.readAsString();
      if (kind == 'job') {
        final data = jsonDecode(source) as Json;
        final info = await engine.command({
          'op': 'load',
          'setup': data['setup'],
          'geometry': data['geometry'],
          'code': data['code'],
        });
        accept(Job(info, file.name));
      } else {
        await draft(code: source, name: file.name);
      }
    });
  }

  void save(String type) => guarded(() async {
    final contour = type == 'contour';
    final mesh = contour || type == 'stl';
    final suffix = type == 'job'
        ? 'axis'
        : mesh
        ? 'stl'
        : type == 'nc' && job!.info['flip'] != null
        ? 'txt'
        : type;
    final name = job!.name.replaceFirst(RegExp(r'\.[^.]+$'), '');
    final target = await getSaveLocation(
      suggestedName: contour ? '$name-重建轮廓.stl' : '$name.$suffix',
      acceptedTypeGroups: [
        XTypeGroup(
          label: type == 'job'
              ? '仿真工程'
              : mesh
              ? (contour ? '重建轮廓模型' : '原始余料网格')
              : suffix == 'txt'
              ? 'AXIS 翻面仿真文本'
              : '数控程序',
          extensions: [suffix],
        ),
      ],
    );
    if (target == null) return;
    if (mesh) {
      final result = await engine.command({
        'op': 'export',
        'time': shown,
        'surface': contour,
        'path': target.path,
      });
      notice(
        contour
            ? '已导出重建轮廓，共 ${result['triangles']} 个三角面。尺寸验收请使用原始网格。'
            : '已导出原始余料网格，共 ${result['triangles']} 个三角面',
      );
    } else {
      final text = type == 'job'
          ? jsonEncode({
              'setup': job!.setup,
              'code': job!.info['code'],
              'geometry': await engine.command({'op': 'geometry'}),
            })
          : job!.info['code'] as String;
      await File(target.path).writeAsString(text, flush: true);
      notice('已保存到 ${target.path}');
    }
  });
  Future<void> verify({bool comprehensive = false}) => guarded(() async {
    if (comprehensive) setState(() => inspectingAll = true);
    final result = await engine.command({
      'op': comprehensive ? 'inspect_all' : 'verify',
    });
    if (!mounted) return;
    final alarm = result['alarm'];
    setState(() {
      report = result;
      replay = null;
      axisReplay = null;
      exitPreview();
      closeInspection();
      wide = false;
      cabin = false;
      measuring = false;
      trace = alarm != null;
      time = (result['time'] as num).toDouble();
      showTool = alarm != null;
      if (alarm != null) {
        machine = true;
      } else if (job!.hasTarget) {
        machine = false;
        auto = false;
      }
      follow = false;
      zoom = job!.hasTarget && alarm == null ? 1.24 : 1;
      heat =
          job!.hasTarget &&
          result['solid']?['available'] != true &&
          alarm == null;
    });
    if (alarm == null) {
      notice(
        '已校验 ${job!.info['segments']} 个运动段  ·  ${verdict(result)}  ·  点击「报告」查看装夹、功率和网格复算结果。',
      );
    }
  });
  Future<void> library({bool parts = false}) async {
    if (busy) return;
    setState(() {
      playing = false;
    });
    final pick = await showDialog<(int, bool)>(
      context: context,
      barrierDismissible: false,
      builder: (_) => SampleLibrary(
        job!.info['catalog'],
        engine,
        workpieces: workpieces,
        showParts: parts,
      ),
    );
    if (mounted && pick != null) {
      final count = (job!.info['catalog'] as List).length;
      if (pick.$1 >= count) {
        await loadPart(workpieces[pick.$1 - count]['key'], optimized: !pick.$2);
        return;
      }
      await example(pick.$1, control: pick.$2);
      if (mounted && pick.$2 && job?.info['control'] != null) {
        await verify();
        if (mounted) {
          notice(
            '错刀对照 · ${job!.info["control"]}   /   ${report == null ? "查看加工偏差" : verdict(report!)}',
          );
        }
      }
    }
  }

  Future<void> applyRest(Json? plan) => guarded(() async {
    final previous = job!;
    final original = plan == null ? beforeRest! : previous;
    final data = await engine.command({
      'op': 'load',
      'setup':
          plan?['setup'] ??
          {
            ...original.setup,
            for (final key in ['material', 'density', 'kc'])
              if (previous.setup.containsKey(key)) key: previous.setup[key],
          },
      'code': plan?['code'] ?? original.info['code'],
      'retain': true,
      'keep_target': true,
    });
    if (!mounted) return;
    data['control'] = original.info['control'];
    final adjusted = plan?['feed_plan'] == true;
    final feed =
        adjusted || (plan == null && previous.info['feedAdjusted'] == true);
    data['feedAdjusted'] = plan == null
        ? original.info['feedAdjusted']
        : adjusted;
    data['workpiecePass'] = plan == null
        ? original.info['workpiecePass']
        : adjusted
        ? '按负载降速 · ${plan['changed']} 行'
        : plan['stages'] != null
        ? "多方向补切 · T${plan['tool']} · ${plan['stages'].length} 组"
        : '球刀分度补切 · T${plan['tool']}';
    final updated = Job(data, original.name);
    accept(updated, rate: plan == null ? speed : 32);
    setState(() {
      beforeRest = plan == null ? null : previous;
      time = plan == null
          ? updated.duration
          : (plan['start'] as num).toDouble();
      auto = false;
      machine = showTool = trace = plan != null;
      zoom = 1.15;
    });
    notice(
      feed
          ? (plan == null ? '已恢复调整前的进给。' : '进给方案已采用。重新验收可查看峰值，也可在「报告」中撤销。')
          : plan == null
          ? '已恢复补切前的程序与刀具表。'
          : '已定位到补切起点。播放查看换刀与加工，可在「报告」撤销本次补切。',
    );
  });

  Future<void> inspectAll() async {
    if (busy) return;
    await verify(comprehensive: true);
    if (mounted && report?['qualified'] != null) await inspectReport();
  }

  Future<void> inspectReport() async {
    if (busy) return;
    setState(() => playing = false);
    if (report == null) await verify();
    if (!mounted || report == null) return;
    final choice = await showDialog<Object>(
      context: context,
      builder: (_) => ReportDialog(
        job!,
        report!,
        readSection: engine.command,
        canUndoRest: beforeRest != null,
      ),
    );
    if (!mounted) return;
    playbackFocus.requestFocus();
    if (choice is AxisRun) {
      playRotation(choice, contact: true);
      return;
    }
    if (choice is Json) {
      await applyRest(choice);
      return;
    }
    if (choice == 'undo_rest') {
      await applyRest(null);
      return;
    }
    final answer = choice as String?;
    if (answer == 'inspect_all') {
      await verify(comprehensive: true);
      if (mounted && report?['qualified'] != null) await inspectReport();
    } else if (answer == 'lateral') {
      await guarded(() async {
        final result = await engine.command({'op': 'lateral'});
        report!['lateral'] = result;
      });
      if (mounted && report?['lateral'] != null) await inspectReport();
    } else if (answer == 'refine') {
      await guarded(() async {
        final fine = await engine.command({'op': 'refine'});
        report!['refine'] = fine;
      });
      if (mounted && report?['refine'] != null) await inspectReport();
    } else if (answer?.startsWith('adaptive_') == true ||
        answer?.startsWith('lateral_') == true ||
        answer == 'left_at' ||
        answer == 'over_at' ||
        answer == 'solid_left_at' ||
        answer == 'solid_over_at' ||
        answer == 'hidden_at' ||
        answer == 'normal_left' ||
        answer == 'normal_over') {
      final fullDepth = answer != 'left_at' && answer != 'over_at';
      final coords = switch (answer!) {
        final a when a.startsWith('adaptive_') =>
          report!['adaptive'][a.substring(9)],
        final a when a.startsWith('lateral_') =>
          report!['lateral'][a[8]][a.substring(10)],
        'hidden_at' => report!['solid']['access']['hidden_at'],
        'normal_left' ||
        'normal_over' => report!['normal'][answer.substring(7)]['point'],
        'solid_left_at' ||
        'solid_over_at' => report!['solid'][answer.substring(6)],
        _ => report![answer],
      };
      final at = (report!['time'] as num).toDouble();
      time = at;
      heat = !fullDepth;
      view('测量');
      measure({'x': coords[0], 'y': coords[1], 'time': at});
    } else if (answer == 'peak' || answer == 'flex') {
      seek(
        job!.lineTime(
          report!['process'][answer == 'peak' ? 'line' : 'flex_line'],
          0,
        ),
      );
      change(() {
        showTool = true;
        machine = true;
        trace = true;
      });
    } else if (answer == 'export') {
      await guarded(() async {
        final file = await getSaveLocation(
          suggestedName: '${job!.name}-校验报告.json',
          acceptedTypeGroups: [
            const XTypeGroup(label: '校验报告', extensions: ['json']),
          ],
        );
        if (file == null) return;
        await File(file.path).writeAsString(
          const JsonEncoder.withIndent('  ').convert({
            'name': job!.name,
            'setup': job!.setup,
            'segments': job!.info['segments'],
            'program': job!.info['code'],
            'report': report,
            'units': 'mm, s, mm³, kW, N·m',
          }),
          flush: true,
        );
        notice('校验报告已保存');
      });
    }
  }

  void measure(Json args) => guarded(() async {
    final point = await engine.command({'op': 'probe', 'time': shown, ...args});
    if (!mounted) return;
    setState(() {
      basePoint = basePoint == null ? probe : null;
      probe = point;
    });
  });
  Future<void> inputPoint() async {
    double? x = 0, y = 0;
    final xy = await showDialog<Json>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('输入测点  /  G54'),
        content: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: 12,
          children: [
            for (final a in ['X', 'Y'])
              SizedBox(
                width: 130,
                child: TextFormField(
                  initialValue: '0',
                  decoration: InputDecoration(labelText: '$a (mm)'),
                  onChanged: (text) {
                    if (a == 'X') {
                      x = double.tryParse(text);
                    } else {
                      y = double.tryParse(text);
                    }
                  },
                ),
              ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () {
              if (x?.isFinite == true && y?.isFinite == true) {
                Navigator.pop(context, <String, dynamic>{'x': x, 'y': y});
              }
            },
            child: const Text('测量'),
          ),
        ],
      ),
    );
    if (xy != null && mounted) measure(xy);
  }

  Widget viewport() => RepaintBoundary(
    child: LayoutBuilder(
      builder: (context, box) {
        if (box.maxWidth <= 0 || box.maxHeight <= 0) {
          return const SizedBox.shrink();
        }
        final (w, h) = sampling.size(
          box.maxWidth,
          box.maxHeight,
          MediaQuery.devicePixelRatioOf(context),
        );
        if (w != width || h != height) {
          sampling.reset();
          width = w;
          height = h;
          render();
        }
        return ValueListenableBuilder<Frame?>(
          valueListenable: frameNotifier,
          builder: (context, currentFrame, _) => Stack(
            fit: StackFit.expand,
            children: [
              // Keep the main 3D GPU Texture mounted in one stable tree slot so
              // switching between CAD target, fixture inspection, and machining
              // views never unmounts or blanks the external texture surface.
              if (error == null && currentFrame != null)
                Positioned.fill(
                  child: surfaceView(
                    currentFrame,
                    false,
                    mainTextureId: engine.mainTextureId,
                  ),
                ),
              Listener(
                onPointerSignal: scroll,
                child: GestureDetector(
                  onTapUp: measuring
                      ? (v) => measure({
                          'u': v.localPosition.dx / box.maxWidth,
                          'v': v.localPosition.dy / box.maxHeight,
                        })
                      : null,
                  onDoubleTap: measuring ? null : reset,
                  onPanUpdate: drag,
                  behavior: HitTestBehavior.opaque,
                  child: fixtureOnly
                      ? FixtureView(
                          job: job!,
                          frame: currentFrame,
                          error: error,
                          seating: seating,
                          contacts: contacts,
                          mainTextureId: engine.mainTextureId,
                          showSurface: false,
                        )
                      : previewing
                      ? DesignView(
                          job: job!,
                          frame: currentFrame,
                          error: error,
                          mainTextureId: engine.mainTextureId,
                          showSurface: false,
                        )
                      : MachiningView(
                          job: job!,
                          onChangeTime: seek,
                          liveExchange:
                              (observeChanges || replay != null) &&
                              speed > 1 &&
                              playing,
                          frame: currentFrame,
                          showTool: showTool,
                          detail: showDetail,
                          inspecting: inspecting || doorPhase > 0,
                          wide: wide || cabin,
                          error: error,
                          mainTextureId: engine.mainTextureId,
                          detailTextureId: engine.detailTextureId,
                          showSurface: false,
                          onTop: () => view('俯视'),
                          onDetail: toggleDetail,
                        ),
                ),
              ),
              if (wide && box.maxHeight > 270)
                Positioned(
                  left: 18,
                  top: 116,
                  child: Material(
                    color: panel,
                    borderRadius: BorderRadius.circular(4),
                    child: action(
                      inspecting
                          ? Icons.door_sliding
                          : Icons.door_sliding_outlined,
                      inspecting ? '关闭防护门' : '开门检查',
                      toggleDoor,
                      selected: inspecting,
                    ),
                  ),
                ),
              if (measuring && probe != null && currentFrame != null)
                IgnorePointer(
                  child: ClipRect(
                    child: CustomPaint(
                      painter: DimensionOverlay(
                        currentFrame.axes,
                        basePoint,
                        probe!,
                      ),
                    ),
                  ),
                ),
              if (measuring)
                Positioned(
                  right: 14,
                  bottom: 14,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(maxHeight: box.maxHeight * .78),
                    child: SingleChildScrollView(
                      child: PointPanel(
                        point: probe,
                        base: basePoint,
                        close: reset,
                        input: inputPoint,
                        clear: () => setState(() {
                          probe = null;
                          basePoint = null;
                        }),
                        locate: (line) {
                          reset();
                          seek(job!.lineTime(line, 0));
                        },
                      ),
                    ),
                  ),
                ),
            ],
          ),
        );
      },
    ),
  );
  Widget action(
    IconData icon,
    String text,
    VoidCallback tap, {
    bool selected = false,
    bool short = false,
  }) {
    return controlTooltip(
      message: text,
      child: TextButton(
        style: TextButton.styleFrom(
          minimumSize: const Size(33, 32),
          padding: const EdgeInsets.symmetric(horizontal: 8),
          backgroundColor: selected ? soft : Colors.transparent,
          foregroundColor: selected ? blue : ink,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(2)),
        ),
        onPressed: tap,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 17, color: selected ? blue : ink),
            if (!short) ...[
              const SizedBox(width: 6),
              Text(
                text,
                style: label(color: selected ? blue : ink, bold: selected),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget menu(
    IconData icon,
    String text,
    Map<String, String> options,
    ValueChanged<String> select,
  ) {
    return PopupMenuButton<String>(
      tooltip: text,
      onSelected: select,
      itemBuilder: (_) => [
        for (final entry in options.entries)
          PopupMenuItem(
            value: entry.key,
            child: Text(entry.value, style: label(size: 13)),
          ),
      ],
      child: Padding(
        padding: const EdgeInsets.all(7),
        child: Row(
          children: [
            Icon(icon, size: 17),
            if (MediaQuery.sizeOf(context).width >= 1070) ...[
              const SizedBox(width: 6),
              Text(text, style: label(bold: true)),
            ],
            const Icon(Icons.expand_more, size: 14),
          ],
        ),
      ),
    );
  }

  Widget get divider =>
      const VerticalDivider(width: 18, indent: 13, endIndent: 13, color: line);
  Widget toolbar(double w) {
    final small = w < 1190;
    return Container(
      height: 56,
      padding: const EdgeInsets.symmetric(horizontal: 14),
      decoration: const BoxDecoration(
        color: ground,
        border: Border(bottom: BorderSide(color: line)),
      ),
      child: Row(
        children: [
          const Icon(Icons.change_history_rounded, size: 29, color: accent),
          if (w >= 1050) ...[
            const SizedBox(width: 7),
            Text(
              'AXIS',
              style: label(
                size: 20,
                bold: true,
              ).copyWith(letterSpacing: 1.5, fontStyle: FontStyle.italic),
            ),
          ],
          if (w > 1340) ...[
            const SizedBox(width: 13),
            Text('五轴加工中心', style: label(size: 13, color: muted, bold: true)),
          ],
          divider,
          action(Icons.grid_view_rounded, '示例库', library, short: small),
          if (workpieces.isNotEmpty)
            action(
              Icons.view_in_ar,
              '零件库',
              () => library(parts: true),
              short: w < 865,
              selected: previewing && !fixtureOnly,
            ),
          menu(Icons.folder_open, '打开', {
            'solid': 'STEP / STL 实体分层 CAM…',
            for (final e in validationModels.entries)
              e.key: '试切工程 · ${e.value}',
            'both': '验收试件 · 双面导轨',
            'no_back': '验收对照 · 漏铣背面',
            'nc': '导入数控程序…',
            'stl': 'STL 浮雕扫面…',
            'reference': '关联对照模型 STL…',
            'blank': '导入封闭 STL 毛坯…',
            'job': '打开仿真工程…',
            'new': '新建程序…',
            'cases': '加工示例库…',
            if (workpieces.isNotEmpty) 'parts': '复杂零件库…',
          }, open),
          if (w > 660)
            menu(Icons.save_outlined, '保存', {
              'job': '保存仿真工程',
              'nc': job!.info['flip'] != null ? '导出翻面仿真文本…' : '导出 G 代码…',
              'contour': '导出重建轮廓 STL…',
              'stl': '导出原始网格 STL…',
            }, save),
          if (w > 825) action(Icons.edit_outlined, '编辑程序', edit, short: small),
          action(
            Icons.layers_outlined,
            '材质与装夹',
            configureStock,
            selected: fixtureOnly,
            short: w < 810,
          ),
          action(Icons.tune, '加工设置', () => edit(1), short: small),
          const Spacer(),
          if (w > 820)
            action(
              Icons.straighten,
              '测量',
              () => measuring ? reset() : view('测量'),
              short: small,
              selected: measuring,
            ),
          if (w >= 930 && job?.isRotaryExample == true && job!.hasTarget)
            action(
              Icons.inventory_2_outlined,
              '查看成品',
              () => seek(total),
              short: w < 1190,
              selected: !previewing && !machine && time >= total,
            ),
          if (w > 660)
            action(
              Icons.analytics_outlined,
              '报告',
              inspectReport,
              short: small,
              selected: report != null,
            ),
          if (w >= 1150 && job?.hasTarget == true)
            action(
              Icons.rule_folder_outlined,
              '一键综合验收',
              inspectAll,
              short: true,
              selected: report?['qualified'] == true,
            ),
          const SizedBox(width: 10),
          FilledButton.icon(
            onPressed: verify,
            style: FilledButton.styleFrom(
              padding: const EdgeInsets.symmetric(horizontal: 15),
              minimumSize: const Size(96, 34),
            ),
            icon: const Icon(Icons.fact_check_outlined, size: 17),
            label: Text(
              '全程校验',
              style: label(size: 13, bold: true, color: ground),
            ),
          ),
          const SizedBox(width: 5),
          action(
            full ? Icons.fullscreen_exit : Icons.fullscreen,
            full ? '恢复面板' : '隐藏面板',
            () => change(() => full = !full),
            short: true,
          ),
        ],
      ),
    );
  }

  Widget sceneBar() => LayoutBuilder(
    builder: (_, box) {
      final design = job!.info['design'] == true;
      final short = box.maxWidth < (design ? 1170 : 1040);
      if (previewing) {
        return Container(
          height: 42,
          padding: const EdgeInsets.symmetric(horizontal: 7),
          color: panel,
          child: Row(
            children: [
              action(
                fixtureOnly ? Icons.settings_input_component : Icons.view_in_ar,
                fixtureOnly ? '夹具检查' : 'CAD 目标',
                reset,
                selected: true,
                short: box.maxWidth < (fixtureOnly ? 700 : 520),
              ),
              for (final (icon, name, angle) in [
                (Icons.vertical_align_bottom, '俯视', 1.568),
                (
                  Icons.crop_landscape,
                  fixtureOnly ? '侧视' : '正视',
                  fixtureOnly ? .08 : 0.0,
                ),
                if (!fixtureOnly) (Icons.vertical_align_top, '底视', -1.568),
              ])
                action(
                  icon,
                  name,
                  () => change(() {
                    yaw = 0;
                    pitch = angle;
                    zoom = 1;
                  }),
                  short: box.maxWidth < (fixtureOnly ? 670 : 500),
                ),
              if (fixtureOnly)
                action(
                  Icons.texture,
                  '底面接触',
                  () => change(() => contacts = !contacts),
                  selected: contacts,
                  short: box.maxWidth < 435,
                ),
              const Spacer(),
              if (fixtureOnly && design)
                action(
                  Icons.view_in_ar,
                  'CAD 目标',
                  () => change(showDesign),
                  short: box.maxWidth < 725,
                ),
              action(
                Icons.precision_manufacturing_outlined,
                '工位',
                () => view('工位'),
                short: box.maxWidth < (fixtureOnly ? 680 : 540),
              ),
              if (box.maxWidth >= 320)
                FilledButton.icon(
                  onPressed: play,
                  icon: const Icon(Icons.play_arrow, size: 17),
                  label: Text(time > 0 && time < total ? '继续去料' : '播放去料'),
                ),
            ],
          ),
        );
      }
      return Container(
        height: 42,
        decoration: const BoxDecoration(
          color: panel,
          border: Border(bottom: BorderSide(color: line)),
        ),
        padding: const EdgeInsets.symmetric(horizontal: 7),
        child: Row(
          children: [
            if (design)
              action(
                Icons.view_in_ar,
                'CAD 目标',
                () => change(showDesign),
                short: box.maxWidth < 635,
              ),
            for (final (icon, name) in [
              (Icons.precision_manufacturing_outlined, '整机'),
              (Icons.view_in_ar, '加工舱'),
              (Icons.center_focus_strong_outlined, '工位'),
              (Icons.gps_fixed, '跟刀'),
              (Icons.vertical_align_bottom, '俯视'),
              if (design && box.maxWidth >= 484)
                (Icons.vertical_align_top, '实料底视'),
            ])
              action(
                icon,
                name,
                () => view(name),
                selected: !measuring && viewMode == name,
                short: box.maxWidth < (design ? 895 : 705),
              ),
            const Spacer(),
            action(
              Icons.route_outlined,
              '刀路',
              () => change(() => trace = !trace),
              selected: trace,
              short: short,
            ),
            action(
              Icons.layers_outlined,
              '机床',
              () => change(() {
                machine = !machine;
                if (machine && pitch < .1) pitch = .68;
                if (!machine) {
                  closeInspection();
                  showTool = false;
                  follow = false;
                  wide = false;
                  cabin = false;
                }
              }),
              selected: machine,
              short: short,
            ),
            action(
              Icons.build_outlined,
              '主轴',
              () => change(() {
                showTool = !showTool;
                if (showTool) {
                  machine = true;
                  if (pitch < .1) pitch = .68;
                }
              }),
              selected: showTool,
              short: short,
            ),
            action(
              Icons.video_camera_back_outlined,
              '刀尖',
              toggleDetail,
              selected: showDetail && showTool,
              short: short,
            ),
            action(
              Icons.water_drop_outlined,
              '冷却液',
              () => change(() => showCoolant = !showCoolant),
              selected: showCoolant,
              short: short,
            ),
            if (box.maxWidth >= (design ? 490 : 430))
              action(
                Icons.grid_4x4,
                '原始网格',
                () => change(() {
                  if (measuring) {
                    notice('测量模式使用原始采样网格。');
                    return;
                  }
                  rawStock = !(rawStock || heat);
                  heat = false;
                }),
                selected: rawStock || heat || measuring,
                short: short,
              ),
            action(
              Icons.gradient,
              job!.hasTarget ? '顶面差' : '高度',
              () => change(() {
                if (job!.info['flip'] != null && shown < job!.info['flip']) {
                  notice('当前为背面坐标系。翻面后可对照 CAD 顶面。');
                  return;
                }
                if (pitch < 0) pitch = .68;
                heat = !heat;
              }),
              selected: heat,
              short: short,
            ),
          ],
        ),
      );
    },
  );

  Future<void> chooseExchange() async {
    final j = job!;
    final resume = playing;
    setState(() => playing = false);
    final selected = await showDialog<ToolExchange>(
      context: context,
      builder: (context) => StatefulBuilder(
        builder: (context, redraw) => AlertDialog(
          title: Text('自动换刀', style: label(bold: true, size: 19)),
          content: SizedBox(
            width: 460,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  value: observeChanges,
                  title: Text('换刀时自动降至 1×', style: label(size: 14)),
                  subtitle: Text(
                    '连续加工时恢复原倍率。点选下方记录可单独回放，结束后暂停。',
                    style: label(color: muted),
                  ),
                  onChanged: (v) => redraw(() => observeChanges = v),
                ),
                const Divider(),
                Align(
                  alignment: Alignment.centerLeft,
                  child: Text(
                    '${(j.setup['drive']?['pockets'] as num?)?.toInt() ?? 8} 位圆盘刀库    ·    ${j.exchanges.length} 次交接',
                    style: label(color: aqua, bold: true),
                  ),
                ),
                const SizedBox(height: 6),
                Flexible(
                  child: ListView.builder(
                    shrinkWrap: true,
                    itemCount: j.exchanges.length,
                    itemBuilder: (_, index) {
                      final c = j.exchanges[index];
                      final old = j.tool(c.old), next = j.tool(c.next);
                      return ListTile(
                        selected: j.exchange(shown) == c,
                        contentPadding: EdgeInsets.zero,
                        leading: const Icon(
                          Icons.play_circle_outline,
                          color: blue,
                        ),
                        title: Text(
                          "T${old['id']} → T${next['id']}",
                          style: label(bold: true, size: 15, number: true),
                        ),
                        subtitle: Text(
                          '${c.from + 1} 号位 → ${c.to + 1} 号位  ·  ${cutterLabel(next)}  Ø${dimensionText(next['diameter'])}',
                          style: label(color: muted),
                        ),
                        trailing: Text(
                          'L${c.line}\n${clockText(c.start)}',
                          style: label(number: true),
                          textAlign: TextAlign.end,
                        ),
                        onTap: () => Navigator.pop(context, c),
                      );
                    },
                  ),
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: const Text('关闭'),
            ),
          ],
        ),
      ),
    );
    if (!mounted || j != job) return;
    if (selected == null) {
      setState(() => playing = resume);
      return;
    }
    change(() {
      exitPreview();
      inspecting = false;
      wide = doorPhase > 0;
      measuring = follow = fixtureOnly = heat = false;
      probe = basePoint = null;
      machine = auto = showTool = detail = true;
      cabin = !wide;
      if (wide) overviewDetail = true;
      zoom = 1;
      axisReplay = null;
      replay = selected;
      time = selected.start;
      playing = true;
    });
  }

  void jumpToBoss() => change(() {
    final j = job!;
    if (j.bossMarker < 0) return;
    playing = false;
    exitPreview();
    closeInspection();
    replay = null;
    axisReplay = null;
    probe = basePoint = null;
    wide = cabin = measuring = follow = heat = rawStock = false;
    machine = auto = showTool = detail = true;
    zoom = 1;
    speed = 16;
    time = j.lineTime(j.bossMarker + 2, 0);
    playbackFocus.requestFocus();
  });

  void replayFlip() => change(() {
    final f = job?.flipEvent;
    if (f == null) return;
    exitPreview();
    closeInspection();
    replay = null;
    axisReplay = null;
    probe = basePoint = null;
    wide = cabin = measuring = follow = heat = rawStock = false;
    machine = auto = showTool = true;
    observeChanges = true;
    zoom = 1;
    time = f.start;
    playing = true;
    frames = 0;
    watch.reset();
    playbackFocus.requestFocus();
  });

  Future<void> chooseRotation() async {
    final j = job!;
    final resume = playing;
    setState(() => playing = false);
    final chosen = await showDialog<AxisRun>(
      context: context,
      builder: (ctx) => Dialog(
        insetPadding: const EdgeInsets.all(16),
        child: SizedBox(
          width: 560,
          height: 530,
          child: RotaryPicker(
            j,
            time,
            rotaryMode,
            (v) => rotaryChoice = v,
            (r) => Navigator.pop(ctx, r),
          ),
        ),
      ),
    );
    if (!mounted || job != j) return;
    if (chosen == null) {
      setState(() => playing = resume);
      return;
    }
    playRotation(chosen);
  }

  void playRotation(AxisRun chosen, {bool contact = false}) {
    change(() {
      exitPreview();
      closeInspection();
      replay = null;
      axisReplay = chosen;
      wide = measuring = fixtureOnly = heat = rawStock = auto = trace = false;
      cabin = !contact;
      follow = contact;
      machine = showTool = detail = true;
      final (azimuth, elevation, magnification) = rotationCamera(
        job!,
        chosen,
        contact,
        report?['routing'] as Json?,
      );
      yaw = azimuth;
      pitch = elevation;
      zoom = magnification;
      probe = basePoint = null;
      time = chosen.start;
      playing = true;
    });
  }

  Widget transport(double w) {
    final small = w < 900;
    final position = shown.clamp(0.0, total);
    return Container(
      height: 62,
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: line)),
      ),
      padding: const EdgeInsets.symmetric(horizontal: 12),
      child: Row(
        children: [
          action(Icons.replay, '回到起点', () => seek(0), short: true),
          action(Icons.skip_previous, '上一程序行', () => step(-1), short: true),
          IconButton.filled(
            style: IconButton.styleFrom(
              backgroundColor: blue,
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.circular(2),
              ),
            ),
            tooltip: playing ? '暂停' : '播放',
            onPressed: play,
            icon: Icon(
              playing ? Icons.pause : Icons.play_arrow,
              size: 22,
              color: ground,
            ),
          ),
          action(Icons.skip_next, '下一程序行', () => step(1), short: true),
          if (job!.exchanges.isNotEmpty)
            action(
              Icons.change_circle_outlined,
              '换刀回放',
              chooseExchange,
              short: small,
              selected: job!.exchange(position) != null,
            ),
          if (job!.flipEvent != null)
            action(
              Icons.flip_camera_android_rounded,
              '翻面演示',
              replayFlip,
              short: w < 1040,
              selected: job!.activeFlip(position) != null,
            ),
          if (job!.rotations.isNotEmpty)
            action(
              Icons.threed_rotation,
              'A/C 轴观察',
              chooseRotation,
              short: w < 1110,
              selected: job!.rotation(position) != null,
            ),
          if (job!.bossMarker >= 0)
            action(Icons.track_changes, '凸台精修', jumpToBoss, short: w < 1100),
          const SizedBox(width: 7),
          Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                clockText(position),
                style: label(number: true, bold: true, size: 14),
              ),
              Text(
                '/ ${clockText(total)}',
                style: label(number: true, color: muted, size: 11),
              ),
            ],
          ),
          Expanded(
            // The slider always creates an OverlayPortal, even without a label.
            // Keep its traversal parent separate from neighbouring tooltips
            // so Windows receives a connected accessibility tree on resize.
            child: Semantics(
              container: true,
              label: '加工进度',
              child: Stack(
                alignment: Alignment.center,
                children: [
                  Positioned.fill(
                    child: RepaintBoundary(
                      child: CustomPaint(painter: PhaseTrack(job!)),
                    ),
                  ),
                  SliderTheme(
                    data: SliderTheme.of(context).copyWith(
                      trackHeight: 4,
                      activeTrackColor: accent,
                      thumbColor: accent,
                      inactiveTrackColor: line,
                      thumbShape: const RoundSliderThumbShape(
                        enabledThumbRadius: 6,
                      ),
                    ),
                    child: Slider(
                      value: position,
                      min: 0,
                      max: total,
                      onChangeStart: (_) {
                        scrubbing = true;
                        scrubTimeNotifier.value = time;
                      },
                      onChanged: (v) {
                        if (scrubbing) {
                          exitPreview();
                          closeInspection();
                          probe = null;
                          basePoint = null;
                          positionAt(v);
                          if (job?.exchange(time) != replay) replay = null;
                          axisReplay = null;
                          playing = false;
                          scrubTimeNotifier.value = time;
                          render();
                        } else {
                          seek(v);
                        }
                      },
                      onChangeEnd: (v) {
                        scrubbing = false;
                        seek(v);
                      },
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (!small)
            SizedBox(
              width: 56,
              child: Text(
                '${numText(position * 100 / total, 1)}%',
                style: label(bold: true, number: true, color: blue),
              ),
            ),
          PopupMenuButton<double>(
            tooltip: '播放倍速',
            initialValue: speed,
            onSelected: (s) => setState(() => speed = s),
            itemBuilder: (_) => [
              for (final v in [
                .25,
                .5,
                1.0,
                2.0,
                4.0,
                8.0,
                16.0,
                32.0,
                64.0,
                128.0,
                256.0,
                512.0,
                1024.0,
              ])
                PopupMenuItem(value: v, child: Text('$v×')),
            ],
            child: Padding(
              padding: const EdgeInsets.all(8),
              child: Row(
                children: [
                  Text(
                    playing &&
                            speed > 5 &&
                            observeChanges &&
                            job!.activeFlip(position) != null
                        ? '翻面'
                        : playing &&
                              speed > 1 &&
                              job!.rotation(
                                    position,
                                    mode: axisReplay == null
                                        ? rotaryMode
                                        : RotaryMode.all,
                                  ) !=
                                  null
                        ? '慢放'
                        : '$speed×',
                    style: label(bold: true),
                  ),
                  const Icon(Icons.expand_more, size: 15),
                ],
              ),
            ),
          ),
          action(Icons.fit_screen_outlined, '复位', reset, short: small),
          if (!previewing)
            action(
              Icons.threesixty,
              auto ? '自动镜头' : '手动环绕',
              () => change(() {
                if (auto) {
                  manual();
                } else {
                  auto = true;
                }
              }),
              selected: auto,
              short: small,
            ),
        ],
      ),
    );
  }

  Widget qualityControl(double w) {
    final last = frame?.request;
    final stage = ViewSampling.stage(last?.$7 ?? 0);
    final live = (last?.$7 ?? 0) & ViewSampling.liveFlag != 0;
    final text = stage == ViewSampling.rounds
        ? '超采样完成'
        : stage > 0
        ? '超采样 $stage/${ViewSampling.rounds}'
        : live
        ? '实时超采样'
        : '4× MSAA';
    return PopupMenuButton<QualityMode>(
      tooltip: '画质设置',
      initialValue: sampling.mode,
      onSelected: (value) {
        change(() => sampling.mode = value);
        playbackFocus.requestFocus();
      },
      itemBuilder: (_) => [
        for (final mode in QualityMode.values)
          PopupMenuItem(
            value: mode,
            height: 62,
            child: Row(
              children: [
                Icon(
                  mode == sampling.mode
                      ? Icons.check_circle
                      : Icons.circle_outlined,
                  size: 17,
                  color: mode == sampling.mode ? aqua : muted,
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(mode.title, style: label(size: 13, bold: true)),
                      const SizedBox(height: 3),
                      Text(
                        mode.description,
                        style: label(size: 11, color: muted),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              Icons.high_quality_outlined,
              size: 16,
              color: stage > 0 ? aqua : muted,
            ),
            if (w > 600) ...[
              const SizedBox(width: 5),
              Text(
                '${sampling.mode.title}  ·  $text',
                style: label(size: 11, color: stage > 0 ? aqua : ink),
              ),
            ],
            if (w > 1150 && last != null)
              Text(
                '   ${last.$1} × ${last.$2}',
                style: label(size: 11, color: muted),
              ),
            const Icon(Icons.expand_more, size: 15, color: muted),
          ],
        ),
      ),
    );
  }

  Widget status(double w) {
    final fault = frame?.alarm != null;
    final color = fault
        ? danger
        : playing
        ? aqua
        : muted;
    return Container(
      height: 27,
      color: ground,
      padding: const EdgeInsets.symmetric(horizontal: 16),
      child: Row(
        children: [
          dot(color),
          const SizedBox(width: 7),
          Text(
            inspecting
                ? '开门检查中'
                : doorPhase > 0
                ? '关门中'
                : fault
                ? '干涉停机'
                : playing
                ? '仿真运行中'
                : shown >= total
                ? '程序结束'
                : '已暂停',
            style: label(color: color, size: 11, bold: true),
          ),
          const SizedBox(width: 22),
          Expanded(
            child: Text(
              '${d[12] < 0
                  ? "主轴安装面坐标"
                  : job!.info["flip"] == null
                  ? "刀尖坐标"
                  : job!.activeFlip(shown) != null
                  ? "停机翻面 · 背面 → 正面"
                  : shown < job!.info["flip"]
                  ? "工序 1 · 背面"
                  : "工序 2 · 正面"}   /   ${machineCoords ? "MCS" : "G54"}   ·   毫米   ·   ${job!.info['cols']} × ${job!.info['rows']}'
              '${w > 1050 ? '       拖动环绕    滚轮缩放    双击复位    空格播放' : ''}',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: label(color: muted, size: 11),
            ),
          ),
          qualityControl(w),
          if (w > 740)
            Text(
              '内核 ${numText(d[30], 1)} ms    整帧 ${numText(d[31], 1)} ms    ${playing ? numText(fps) : '—'} 帧/秒',
              style: label(size: 11, color: muted),
            ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final w = MediaQuery.sizeOf(context).width;
    if (job == null) {
      return Scaffold(
        body: Center(
          child: error == null
              ? const CircularProgressIndicator()
              : SelectableText(error!),
        ),
      );
    }
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.space): play,
        const SingleActivator(LogicalKeyboardKey.arrowLeft): () => step(-1),
        const SingleActivator(LogicalKeyboardKey.arrowRight): () => step(1),
        const SingleActivator(LogicalKeyboardKey.keyR): reset,
        const SingleActivator(LogicalKeyboardKey.keyF): () =>
            change(() => full = !full),
      },
      child: Focus(
        focusNode: playbackFocus,
        autofocus: true,
        child: Scaffold(
          body: Stack(
            children: [
              AbsorbPointer(
                absorbing: busy,
                child: Column(
                  children: [
                    RepaintBoundary(child: toolbar(w)),
                    Expanded(
                      child: Row(
                        children: [
                          if (!full && w >= 940) ...[
                            SizedBox(
                              width: (w * .198).clamp(243, 355),
                              child: RepaintBoundary(
                                child:
                                    ValueListenableBuilder<
                                      (int, int, bool, int)
                                    >(
                                      valueListenable: programKeyNotifier,
                                      builder: (_, _, _) =>
                                          ProgramPanel(job!, d, seek, edit),
                                    ),
                              ),
                            ),
                            const VerticalDivider(width: 1, color: line),
                          ],
                          Expanded(
                            child: Column(
                              children: [
                                RepaintBoundary(child: sceneBar()),
                                Expanded(child: viewport()),
                              ],
                            ),
                          ),
                          if (!full && w >= 1130) ...[
                            const VerticalDivider(width: 1, color: line),
                            SizedBox(
                              width: (w * .185).clamp(238, 310),
                              child: RepaintBoundary(
                                child: ValueListenableBuilder<List<double>>(
                                  valueListenable: telemetryNotifier,
                                  builder: (_, axes, _) => Readout(
                                    job!,
                                    axes,
                                    report,
                                    machineCoords: machineCoords,
                                    toggle: () => setState(
                                      () => machineCoords = !machineCoords,
                                    ),
                                    inspectReport: inspectReport,
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ],
                      ),
                    ),
                    RepaintBoundary(
                      child: ListenableBuilder(
                        listenable: Listenable.merge([
                          frameNotifier,
                          scrubTimeNotifier,
                        ]),
                        builder: (_, _) => transport(w),
                      ),
                    ),
                    RepaintBoundary(
                      child: ValueListenableBuilder<Frame?>(
                        valueListenable: frameNotifier,
                        builder: (_, _, _) => status(w),
                      ),
                    ),
                  ],
                ),
              ),
              if (inspectingAll)
                Positioned.fill(
                  child: ColoredBox(
                    color: Colors.black38,
                    child: Center(
                      child: Card(
                        color: panel,
                        child: Padding(
                          padding: const EdgeInsets.all(24),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              const CircularProgressIndicator(color: aqua),
                              const SizedBox(height: 16),
                              Text(
                                '正在进行综合验收',
                                style: label(size: 17, bold: true),
                              ),
                              const SizedBox(height: 8),
                              Text(
                                '三向重放、局部加密和全局复算可能需要数分钟',
                                style: label(color: muted),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              if (busy)
                const Positioned(
                  left: 0,
                  right: 0,
                  top: 50,
                  child: LinearProgressIndicator(minHeight: 2),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
