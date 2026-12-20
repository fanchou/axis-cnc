import 'dart:convert';
import 'package:material_ui/material_ui.dart';
import 'engine.dart';
import 'panels.dart';
import 'workholding.dart';

/// A draft never changes the running simulation until the native parser accepts it.
class JobEditor extends StatefulWidget {
  final Engine engine;
  final Json setup;
  final List<Json> materials;
  final String code, name;
  final String? stl;
  final int tab;
  final bool custom, keepTarget;
  const JobEditor({
    super.key,
    required this.engine,
    required this.setup,
    this.materials = const [],
    required this.code,
    required this.name,
    this.stl,
    this.tab = 0,
    this.custom = false,
    this.keepTarget = false,
  });
  @override
  State<JobEditor> createState() => _JobEditorState();
}

class _JobEditorState extends State<JobEditor> {
  late final Json setup = jsonDecode(jsonEncode(widget.setup));
  late final TextEditingController text = TextEditingController(
    text: widget.code,
  );
  final cam = <String, dynamic>{
    'tool': 0,
    'stepover': 2.0,
    'stepdown': 2.0,
    'feed': 900.0,
    'rpm': 9000.0,
  };
  late final fine = <String, dynamic>{
    'tool': tools.length > 1 ? 1 : 0,
    'stepover': (setup['pitch'] as num).clamp(0.25, 1.0),
    'stepdown': 2.0,
    'feed': 750.0,
    'rpm': 11000.0,
  };
  late bool finish = tools.length > 1 && tools[1]['ball'] == true;
  final scroll = ScrollController();
  List get tools => setup['tools'];
  bool get isCam => widget.stl != null;
  String? error;
  bool sending = false;
  int presetRevision = 0;
  late bool retain = widget.custom || widget.keepTarget;
  @override
  void initState() {
    super.initState();
    final drive = setup['drive'] as Json;
    drive['pockets'] ??= 8;
    for (final t in tools.cast<Json>()) {
      t['shank'] ??= 0.0;
      t['taper'] ??= 0.0;
    }
  }

  @override
  void dispose() {
    text.dispose();
    scroll.dispose();
    super.dispose();
  }

  Future<void> submit() async {
    setState(() {
      sending = true;
      error = null;
    });
    try {
      if (setup['round']) setup['depth'] = setup['width'];
      for (final map in <Json>[
        setup,
        ...tools.cast<Json>(),
        setup['drive'] as Json,
        setup['tolerance'] as Json,
        if (isCam) cam,
        if (isCam && finish) fine,
      ]) {
        if (map.values.contains(null)) throw '请补全数值，刀号和刃数应为整数';
      }
      final response = await widget.engine.command(
        isCam
            ? {
                'op': 'cam',
                'path': widget.stl,
                'setup': setup,
                ...cam,
                if (finish) 'finish': fine,
              }
            : {
                'op': 'load',
                'setup': setup,
                'code': text.text,
                'retain': retain,
                'keep_target': retain && widget.keepTarget,
              },
      );
      if (mounted) Navigator.pop(context, Job(response, widget.name));
    } catch (e) {
      if (!mounted) return;
      setState(() {
        error = e.toString();
        sending = false;
      });
      final bad = RegExp('第 ([0-9]+) 行').firstMatch(error!);
      if (bad != null && !isCam) {
        var start = 0;
        for (int i = 1; i < int.parse(bad[1]!); i++) {
          start = text.text.indexOf('\n', start) + 1;
        }
        final end = text.text.indexOf('\n', start);
        text.selection = TextSelection(
          baseOffset: start,
          extentOffset: end < 0 ? text.text.length : end,
        );
        if (scroll.hasClients) {
          scroll.jumpTo(
            ((int.parse(bad[1]!) - 4) * 20.0).clamp(
              0.0,
              scroll.position.maxScrollExtent,
            ),
          );
        }
      }
    }
  }

  Widget field(
    Json data,
    String key,
    String name, {
    bool integer = false,
    double width = 168,
  }) => SizedBox(
    width: width,
    child: TextFormField(
      key: ValueKey((
        identityHashCode(data),
        key,
        key == 'kc' || key == 'density' ? presetRevision : 0,
      )),
      initialValue: data[key] is double
          ? double.parse(
              (data[key] as double).toStringAsPrecision(7),
            ).toString()
          : data[key]?.toString(),
      style: label(size: 14, number: true),
      decoration: InputDecoration(
        labelText: name,
        labelStyle: label(color: muted, size: 12),
        border: const OutlineInputBorder(),
        isDense: true,
      ),
      onChanged: (v) {
        final n = integer ? int.tryParse(v) : double.tryParse(v);
        data[key] = n?.isFinite == true ? n : null;
        if ((key == 'density' || key == 'kc') &&
            setup['material'] != 'custom') {
          setState(() => setup['material'] = 'custom');
        }
        if (const {'diameter', 'tip', 'angle', 'corner'}.contains(key)) {
          setState(() {});
        }
      },
    ),
  );
  Widget info(String s) =>
      Text(s, style: label(color: muted).copyWith(height: 1.6));
  Widget section(String name) => Text(name, style: label(size: 14, bold: true));
  Widget settings() => SingleChildScrollView(
    padding: const EdgeInsets.all(20),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 18,
      children: [
        section('装夹与坐标'),
        if (widget.custom || widget.keepTarget)
          CheckboxListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(
              widget.custom
                  ? '保留已导入的 STL 毛坯（取消后使用规则毛坯）'
                  : '保留 STL 上表面参考（修改网格后需由原始 STL 重新采样）',
              style: label(),
            ),
            value: retain,
            onChanged: (v) => setState(() => retain = v!),
          ),
        if (!retain || !widget.custom)
          SegmentedButton<bool>(
            segments: const [
              ButtonSegment(value: false, label: Text('矩形毛坯')),
              ButtonSegment(value: true, label: Text('圆柱毛坯')),
            ],
            selected: {setup['round']},
            onSelectionChanged: (v) => setState(() {
              setup['round'] = v.first;
              if (v.first) setup['parallels'] = false;
            }),
          ),
        Wrap(
          spacing: 14,
          runSpacing: 15,
          children: [
            if (!retain || !widget.custom)
              field(setup, 'width', setup['round'] ? '直径 (mm)' : 'X 长度 (mm)'),
            if ((!retain || !widget.custom) && !setup['round'])
              field(setup, 'depth', 'Y 宽度 (mm)'),
            if (!retain || !widget.custom) field(setup, 'height', 'Z 高度 (mm)'),
            if (setup['bonded'] != true) field(setup, 'jaw', '夹爪高度 (mm)'),
            if (!retain || !widget.custom) field(setup, 'pitch', '采样间距 (mm)'),
            field(setup, 'rapid', '快移 (mm/min)'),
            field(setup, 'accel', '等效加速度 (mm/s²)'),
            field(setup['drive'], 'a_deg_s', 'A 轴限速 (°/s)'),
            field(setup['drive'], 'c_deg_s', 'C 轴限速 (°/s)'),
          ],
        ),
        Wrap(
          spacing: 16,
          runSpacing: 10,
          children: [
            FilterChip(
              label: Text(
                setup['drive']['full_tilt'] == true
                    ? '粘接底板  10 mm'
                    : '粘接底板  6 mm',
              ),
              selected: setup['bonded'] == true,
              onSelected: (v) => setState(() {
                setup['bonded'] = v;
                if (v) {
                  setup['jaw'] = 0.0;
                  setup['parallels'] = false;
                } else {
                  setup['jaw'] = 4.0.clamp(
                    0.0,
                    (setup['height'] as num? ?? 4).clamp(0, 80),
                  );
                }
              }),
            ),
            FilterChip(
              label: const Text('V5-290L 全摆角  ±90°'),
              selected: setup['drive']['full_tilt'] == true,
              onSelected: (v) =>
                  setState(() => setup['drive']['full_tilt'] = v),
            ),
            if (setup['bonded'] == true && setup['drive']['full_tilt'] == true)
              FilterChip(
                label: const Text('增高座  +26 mm'),
                selected: setup['drive']['riser_26'] == true,
                onSelected: (v) =>
                    setState(() => setup['drive']['riser_26'] = v),
              ),
            if (setup['bonded'] != true &&
                !setup['round'] &&
                !(widget.custom && retain))
              FilterChip(
                label: const Text('平行垫铁  8 mm'),
                selected: setup['parallels'] == true,
                onSelected: (v) => setState(() => setup['parallels'] = v),
              ),
            FilterChip(
              label: const Text('精细圆弧插补'),
              selected: setup['precise_arcs'] == true,
              onSelected: (v) => setState(() => setup['precise_arcs'] = v),
            ),
          ],
        ),
        if (setup['bonded'] == true)
          info(
            '以底面实际接触区域作为理想粘接支撑，未校核粘接强度。AXIS_FLIP_X 仅用于仿真，需停主轴、关冷却、A0 C0 并退至 Z20 以上。',
          ),
        if (setup['parallels'] == true)
          info('方坯底面抬高 8 mm。两根 5 mm 宽的垫铁沿 X 轴贴近两侧边缘，贯通加工请避开垫铁与工作台。'),
        if (setup['precise_arcs'] == true)
          info('圆弧细分目标弦高 0.0001 mm。运动段会增加，实际精度还受网格、模型和坐标舍入影响。'),
        info(
          '工件坐标原点在毛坯顶面中心，向下切削使用负 Z。起点为 X0 Y0 Z25 A0 C0。转台先绕 C 再绕 A。标准机型 ±40°，全摆角仿真机型 ±90°。夹爪从底面起算，设为 0 可关闭。\n毛坯外接圆 ≤ Ø196 mm。间距 0.025–1 mm，最多 160 万点，刀径至少为间距的 4 倍。',
        ),
        section('主轴驱动与换刀'),
        Wrap(
          spacing: 14,
          runSpacing: 15,
          children: [
            field(setup['drive'], 'rpm_per_second', '升降速 (r/min)/s'),
            field(setup['drive'], 'change_seconds', '交接时间 (s)'),
            field(setup['drive'], 'power_kw', '功率限值 (kW)'),
            field(setup['drive'], 'torque_nm', '扭矩限值 (N·m)'),
            field(setup['drive'], 'pockets', '刀库位数 (8–16)', integer: true),
          ],
        ),
        info(
          '交接时间不含退刀与返回。8–16 位圆盘刀库依次接刀、转位、装刀，低于机构最短时间的设置会自动延长。功率与扭矩限值用于估算负载预警。',
        ),
        section('目标上表面公差'),
        Wrap(
          spacing: 14,
          runSpacing: 14,
          children: [
            field(setup['tolerance'], 'rough_stock_mm', '粗加工留量 (mm)'),
            field(setup['tolerance'], 'over_mm', '最大过切 (mm)'),
            field(setup['tolerance'], 'left_mm', '最大欠切 (mm)'),
          ],
        ),
        info(
          '粗加工留量用于带精加工的 STL 刀路。有目标 STL 时按网格中心的 Z 偏差统计超差点。公差均填非负数。默认值只供示例使用，请按零件图调整。',
        ),
        section('材料与负载估算'),
        if (widget.materials.isNotEmpty)
          SizedBox(
            width: 350,
            child: materialDropdown(
              widget.materials,
              setup['material'] ?? 'custom',
              (p) => setState(() {
                setup['material'] = p['id'];
                if (p['id'] != 'custom') {
                  setup['density'] = p['density'];
                  setup['kc'] = p['kc'];
                  presetRevision++;
                }
              }),
              custom: true,
            ),
          ),
        Wrap(
          spacing: 14,
          runSpacing: 14,
          children: [
            field(setup, 'density', '密度 (g/cm³)'),
            field(setup, 'kc', '比切削力 (N/mm²)'),
          ],
        ),
        info('质量由剩余体积与密度换算。比切削力用于估算功率和等效切向力，未计算振动、热变形、磨损或刀具挠曲。'),
      ],
    ),
  );
  Widget library() => SingleChildScrollView(
    padding: const EdgeInsets.all(20),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 16,
      children: [
        info(
          '首把刀具为初始装刀。钻头只允许轴向切入，钻孔 Z 为尖端位置。麻花钻、V 形刀和圆鼻刀要求 A 轴为零。\n刀号 1–9999，刃数 1–16，直径 ≤ 25 mm，半径 ≤ 刃长 ≤ 伸出量 ≤ 110 mm。',
        ),
        for (final (i, t) in tools.indexed)
          Container(
            decoration: BoxDecoration(
              color: wash,
              borderRadius: BorderRadius.circular(3),
            ),
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 12,
              children: [
                Row(
                  children: [
                    CustomPaint(
                      size: const Size(36, 56),
                      painter: CutterIcon(t),
                    ),
                    const SizedBox(width: 14),
                    DropdownButton<String>(
                      value: cutterType(t),
                      items: [
                        for (final entry in cutterTypes.entries)
                          DropdownMenuItem(
                            value: entry.key,
                            child: Text(entry.value),
                          ),
                      ],
                      onChanged: (v) => setState(() {
                        if (v == null) return;
                        tools[i] = <String, dynamic>{
                          ...t as Json,
                          'ball': v == 'ball',
                          'profile': v == 'ball' ? 'standard' : v,
                          'angle': v == 'drill'
                              ? 118.0
                              : v == 'v'
                              ? 90.0
                              : 0.0,
                          'tip': 0.0,
                          'corner': v == 'bull'
                              ? ((t['diameter'] ?? 4.0) / 4).clamp(0.01, 1.0)
                              : 0.0,
                          if (v == 'drill') 'teeth': 2,
                        };
                      }),
                    ),
                    const Spacer(),
                    IconButton(
                      tooltip: '移除刀具',
                      onPressed: tools.length > 1
                          ? () => setState(() {
                              tools.removeAt(i);
                              cam['tool'] = 0;
                              fine['tool'] = tools.length > 1 ? 1 : 0;
                            })
                          : null,
                      icon: const Icon(Icons.delete_outline),
                    ),
                  ],
                ),
                Wrap(
                  spacing: 12,
                  runSpacing: 15,
                  children: [
                    field(t, 'id', '刀号 T', integer: true, width: 82),
                    field(t, 'diameter', '直径 (mm)', width: 108),
                    field(t, 'teeth', '刃数', integer: true, width: 80),
                    field(t, 'flute', '刃长 (mm)', width: 112),
                    field(t, 'length', '伸出量 (mm)', width: 118),
                    field(t, 'holder', '夹头直径 (mm)', width: 127),
                    if (t['profile'] == null ||
                        t['profile'] == 'standard' ||
                        t['ball'] == true) ...[
                      field(t, 'shank', '刀柄直径 (mm)', width: 127),
                      field(t, 'taper', '锥度半角 (°)', width: 118),
                    ],
                    if (t['profile'] == 'drill' || t['profile'] == 'v')
                      field(
                        t,
                        'angle',
                        t['profile'] == 'v' ? '夹角 (°)' : '钻尖顶角 (°)',
                        width: 128,
                      ),
                    if (t['profile'] == 'v')
                      field(t, 'tip', '平尖直径 (mm)', width: 140),
                    if (t['profile'] == 'bull')
                      field(t, 'corner', '刀尖圆角 R (mm)', width: 150),
                  ],
                ),
              ],
            ),
          ),
        OutlinedButton.icon(
          onPressed: () => setState(() {
            var id = 1;
            while (tools.any((t) => t['id'] == id)) {
              id++;
            }
            tools.add({...tools.first as Json, 'id': id});
          }),
          icon: const Icon(Icons.add),
          label: const Text('添加刀具'),
        ),
      ],
    ),
  );
  List<Widget> passFields(Json params) => [
    DropdownButton<int>(
      value: params['tool'],
      items: [
        for (final (i, t) in tools.indexed)
          DropdownMenuItem(
            value: i,
            child: Text("T${t['id']}   ${cutterLabel(t)}   Ø${t['diameter']}"),
          ),
      ],
      onChanged: (v) => setState(() => params['tool'] = v),
    ),
    Wrap(
      spacing: 14,
      runSpacing: 15,
      children: [
        field(params, 'stepover', '行距 (mm)'),
        field(params, 'stepdown', '每层切深 (mm)'),
        field(params, 'feed', '进给 (mm/min)'),
        field(params, 'rpm', '转速 (r/min)'),
      ],
    ),
  ];
  Widget generate() => SingleChildScrollView(
    padding: const EdgeInsets.all(20),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 17,
      children: [
        section('三轴分层粗加工 · STL 上表面'),
        info(
          '按毫米读取 STL，自动对齐 XY 中心与 Z 顶面，保持原始尺寸。以模型最低点为保留底层。请在“毛坯与机床”设置覆盖模型的毛坯并预留夹持层。',
        ),
        ...passFields(cam),
        Row(
          children: [
            Switch(
              value: finish,
              onChanged: (value) => setState(() => finish = value),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                '追加交叉精加工，按粗加工余料沿 Y 方向补切',
                style: label(size: 13, bold: true),
              ),
            ),
          ],
        ),
        if (finish) ...passFields(fine),
        info(
          '平底刀会沿模型外接矩形清根。精加工可另选小直径刀具和更小行距。此策略只处理沿 Z 轴可达的上表面，不会自动翻面、切断底层或清除倒扣。完成后可点击“全程校验”计算上表面最大过切与欠切，并切换“余量”查看分布。',
        ),
      ],
    ),
  );
  Widget editor() => Padding(
    padding: const EdgeInsets.all(16),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 9,
      children: [
        info(
          'G54 毛坯顶面中心 · XYZ 为刀尖坐标 · A/C 为转台角度 · F 每分钟进给 · S 转速\n支持 G0–4、G17–21、G80–83、G90/91、G90.1/91.1、G94、G98/99、M3–9、M2/30。未支持的指令会阻止加载。',
        ),
        Expanded(
          child: TextField(
            controller: text,
            scrollController: scroll,
            expands: true,
            maxLines: null,
            textAlignVertical: TextAlignVertical.top,
            style: label(number: true, size: 14).copyWith(height: 1.43),
            decoration: const InputDecoration(
              border: OutlineInputBorder(),
              filled: true,
              fillColor: wash,
            ),
          ),
        ),
        if (widget.code.isNotEmpty)
          TextButton(onPressed: () => text.clear(), child: const Text('清空草稿')),
      ],
    ),
  );
  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !sending,
    child: Dialog(
      insetPadding: const EdgeInsets.all(22),
      backgroundColor: panel,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(3)),
      child: SizedBox(
        width: 830,
        height: 700,
        child: DefaultTabController(
          length: 3,
          initialIndex: widget.tab,
          child: Column(
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(22, 15, 10, 0),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        widget.name,
                        style: label(bold: true, size: 17),
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    IconButton(
                      tooltip: '关闭',
                      onPressed: sending ? null : () => Navigator.pop(context),
                      icon: const Icon(Icons.close),
                    ),
                  ],
                ),
              ),
              TabBar(
                tabs: [
                  Tab(text: isCam ? '生成刀路' : '程序编辑'),
                  const Tab(text: '毛坯与机床'),
                  const Tab(text: '刀具库'),
                ],
              ),
              Expanded(
                child: AbsorbPointer(
                  absorbing: sending,
                  child: TabBarView(
                    children: [
                      isCam ? generate() : editor(),
                      settings(),
                      library(),
                    ],
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.all(16),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        error ?? (sending ? '正在计算…' : '应用后将重置仿真，原文件保持不变。'),
                        maxLines: 3,
                        style: label(color: error == null ? muted : danger),
                      ),
                    ),
                    const SizedBox(width: 12),
                    TextButton(
                      onPressed: sending ? null : () => Navigator.pop(context),
                      child: const Text('取消'),
                    ),
                    FilledButton(
                      onPressed: sending ? null : submit,
                      child: Text(isCam ? '生成并加载' : '应用并加载'),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
