import 'package:material_ui/material_ui.dart';
import 'engine.dart';
import 'panels.dart';

/// Use the native catalog for both the CAM form and the program editor.
Widget materialDropdown(
  List<Json> catalog,
  String selected,
  ValueChanged<Json> onSelect, {
  bool custom = false,
}) => DropdownButtonFormField<String>(
  key: ValueKey(selected),
  initialValue: selected,
  isExpanded: true,
  decoration: const InputDecoration(
    labelText: '工件材质',
    isDense: true,
    border: OutlineInputBorder(),
  ),
  items: [
    for (final p in catalog)
      DropdownMenuItem(
        value: p['id'] as String,
        child: Row(
          children: [
            _Finish(p['swatch'], width: 25, height: 16),
            const SizedBox(width: 10),
            Flexible(
              child: Text(
                "${p['name']}    ${numText(p['density'], 2)} g/cm³",
                overflow: TextOverflow.ellipsis,
                style: label(size: 13),
              ),
            ),
          ],
        ),
      ),
    if (custom) const DropdownMenuItem(value: 'custom', child: Text('自定义')),
  ],
  onChanged: (id) {
    if (id != null) {
      onSelect(
        id == 'custom'
            ? {'id': 'custom'}
            : catalog.firstWhere((p) => p['id'] == id),
      );
    }
  },
);

class _Finish extends StatelessWidget {
  final int swatch;
  final double height, width;
  const _Finish(this.swatch, {this.width = double.infinity, this.height = 17});
  @override
  Widget build(BuildContext context) {
    final color = Color(0xff000000 | swatch);
    return Container(
      height: height,
      width: width,
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(2),
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [
            Color.lerp(color, Colors.black, .43)!,
            color,
            Color.lerp(color, Colors.white, .58)!,
            color,
            Color.lerp(color, Colors.black, .27)!,
          ],
          stops: const [0, .30, .43, .61, 1],
        ),
      ),
    );
  }
}

typedef StockDecision = ({Json setup, bool remount, bool inspect});

class WorkholdingDialog extends StatefulWidget {
  const WorkholdingDialog(this.job, this.initial, this.removed, {super.key});
  final Job job;
  final double initial, removed;
  @override
  State<WorkholdingDialog> createState() => _WorkholdingDialogState();
}

class _WorkholdingDialogState extends State<WorkholdingDialog> {
  Json get original => widget.job.setup;
  bool get round => original['round'] == true;
  bool get flip => widget.job.info['flip'] != null;
  late Holding holding = widget.job.holding;
  late String selected = original['material'] ?? 'custom';
  late double density = (original['density'] as num).toDouble();
  late double kc = (original['kc'] as num).toDouble();
  late final double height = (original['height'] as num).toDouble();
  late double jaw = widget.job.holding.hasJaws
      ? (original['jaw'] as num).toDouble()
      : 4.0.clamp(0, height);
  bool get remount =>
      holding != widget.job.holding ||
      (holding.hasJaws && jaw != original['jaw']);
  bool get change =>
      selected != original['material'] ||
      density != original['density'] ||
      kc != original['kc'];
  String? get invalid {
    if (!density.isFinite || density < .1 || density > 25) {
      return '密度范围为 0.1–25 g/cm³';
    }
    if (!kc.isFinite || kc < 1 || kc > 10000) return '比切削力范围为 1–10000 N/mm²';
    if (holding.hasJaws && (!jaw.isFinite || jaw <= 0 || jaw > height)) {
      return '夹爪高度应大于 0 且不超过 ${dimensionText(height)} mm';
    }
    return null;
  }

  void apply() {
    if (invalid != null) return;
    final draft = <String, dynamic>{
      ...original,
      'material': selected,
      'density': density,
      'kc': kc,
      'bonded': holding == Holding.bonded,
      'parallels': holding == Holding.rails,
      'jaw': holding.hasJaws ? jaw : 0.0,
    };
    Navigator.pop<StockDecision>(context, (
      setup: draft,
      remount: remount,
      inspect: false,
    ));
  }

  Widget number(String name, double n, ValueChanged<double> set) => SizedBox(
    width: 185,
    child: TextFormField(
      key: ValueKey(name),
      initialValue: n.isFinite ? dimensionText(n) : '',
      style: label(size: 14, number: true),
      decoration: InputDecoration(
        labelText: name,
        isDense: true,
        border: const OutlineInputBorder(),
      ),
      onChanged: (v) => setState(() => set(double.tryParse(v) ?? double.nan)),
    ),
  );

  Widget tile({
    required double width,
    required bool active,
    required VoidCallback onTap,
    required String text,
    int? swatch,
    IconData? icon,
    bool enabled = true,
  }) {
    return Semantics(
      selected: active,
      enabled: enabled,
      button: true,
      child: Material(
        color: active ? soft : wash,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(4),
          side: BorderSide(color: active ? accent : line),
        ),
        child: InkWell(
          onTap: enabled ? onTap : null,
          child: SizedBox(
            width: width,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (swatch != null) ...[
                    _Finish(swatch),
                    const SizedBox(height: 7),
                  ],
                  Row(
                    children: [
                      if (icon != null) ...[
                        Icon(
                          icon,
                          size: 17,
                          color: active
                              ? accent
                              : enabled
                              ? muted
                              : line,
                        ),
                        const SizedBox(width: 7),
                      ],
                      Expanded(
                        child: Text(
                          text,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: label(
                            size: 13,
                            bold: active,
                            color: enabled ? ink : muted,
                          ),
                        ),
                      ),
                      if (active)
                        const Icon(
                          Icons.check_circle_rounded,
                          size: 15,
                          color: accent,
                        ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget heading(IconData icon, String name, String info) => Row(
    children: [
      Icon(icon, color: accent, size: 18),
      const SizedBox(width: 8),
      Text(name, style: label(size: 14, bold: true)),
      const Spacer(),
      Flexible(
        child: Text(
          info,
          style: label(color: muted),
          overflow: TextOverflow.ellipsis,
        ),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final remaining = (widget.initial - widget.removed).clamp(
      0,
      double.infinity,
    );
    final mass = widget.initial > 0 && density.isFinite && density > 0
        ? '${numText(remaining * density / 1000, 2)} g'
        : '—';
    return Dialog(
      backgroundColor: panel,
      insetPadding: const EdgeInsets.symmetric(vertical: 16, horizontal: 16),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(8),
        side: const BorderSide(color: line),
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 692),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(22, 10, 10, 9),
              child: Row(
                children: [
                  Text('材质与装夹', style: label(size: 18, bold: true)),
                  const SizedBox(width: 16),
                  Expanded(
                    child: Text(
                      widget.job.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: label(color: muted),
                    ),
                  ),
                  IconButton(
                    onPressed: () => Navigator.pop(context),
                    icon: const Icon(Icons.close, size: 20),
                    tooltip: '取消',
                  ),
                ],
              ),
            ),
            const Divider(height: 1, color: line),
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.symmetric(
                  horizontal: 22,
                  vertical: 16,
                ),
                child: LayoutBuilder(
                  builder: (_, box) {
                    final columns = box.maxWidth >= 552 ? 4 : 2;
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        heading(Icons.layers_outlined, '工件材质', '当前余料约  $mass'),
                        const SizedBox(height: 11),
                        Wrap(
                          spacing: 8,
                          runSpacing: 8,
                          children: [
                            for (final p in [
                              ...widget.job.materials,
                              {
                                'id': 'custom',
                                'name': '自定义',
                                'swatch': 0x8c9498,
                              },
                            ])
                              tile(
                                width:
                                    (box.maxWidth - (columns - 1) * 8) /
                                    columns,
                                active: p['id'] == selected,
                                text: p['name'] as String,
                                swatch: p['swatch'] as int,
                                onTap: () => setState(() {
                                  selected = p['id'] as String;
                                  if (selected != 'custom') {
                                    density = (p['density'] as num).toDouble();
                                    kc = (p['kc'] as num).toDouble();
                                  }
                                }),
                              ),
                          ],
                        ),
                        const SizedBox(height: 14),
                        if (selected == 'custom')
                          Wrap(
                            spacing: 12,
                            runSpacing: 12,
                            children: [
                              number('密度 (g/cm³)', density, (v) => density = v),
                              number('比切削力 (N/mm²)', kc, (v) => kc = v),
                            ],
                          )
                        else
                          Text(
                            '密度  ${numText(density, 2)} g/cm³       参考比切削力  ${dimensionText(kc)} N/mm²',
                            style: label(size: 13, color: aqua),
                          ),
                        const SizedBox(height: 7),
                        Text(
                          '切换材质保留当前进度和余料，更新外观、质量及负载估算。转速和进给由原刀路指定。',
                          style: label(color: muted).copyWith(height: 1.55),
                        ),
                        const Divider(height: 30, color: line),
                        heading(
                          Icons.settings_input_component,
                          '固定方式',
                          round ? '圆柱毛坯' : '矩形包络',
                        ),
                        const SizedBox(height: 11),
                        Wrap(
                          spacing: 8,
                          runSpacing: 8,
                          children: [
                            for (final mode in Holding.values)
                              if ((!flip || mode == Holding.bonded) &&
                                  (mode != Holding.rails ||
                                      (!round && original['depth'] >= 20)))
                                tile(
                                  width: box.maxWidth >= 392
                                      ? (box.maxWidth - 8) / 2
                                      : box.maxWidth,
                                  active: holding == mode,
                                  icon: switch (mode) {
                                    Holding.bonded => Icons.album_outlined,
                                    Holding.rails => Icons.table_rows_outlined,
                                    Holding.loose =>
                                      Icons.warning_amber_rounded,
                                    Holding.jaws => Icons.center_focus_strong,
                                  },
                                  text:
                                      mode == Holding.bonded &&
                                          widget.job.hasRiser
                                      ? widget.job.fixtureName
                                      : mode.name(round),
                                  onTap: () => setState(() => holding = mode),
                                ),
                          ],
                        ),
                        const SizedBox(height: 11),
                        Text(
                          holding == widget.job.holding
                              ? widget.job.fixtureDescription
                              : holding.describe(round),
                          style: label(
                            color: holding == Holding.loose ? amber : ink,
                            size: 13,
                          ).copyWith(height: 1.5),
                        ),
                        if (holding.hasJaws) ...[
                          const SizedBox(height: 14),
                          Wrap(
                            spacing: 12,
                            runSpacing: 10,
                            crossAxisAlignment: WrapCrossAlignment.center,
                            children: [
                              number('夹爪高度 (mm)', jaw, (v) => jaw = v),
                              Text(
                                '从毛坯底面起算，最高 ${dimensionText(height)} mm',
                                style: label(color: muted),
                              ),
                            ],
                          ),
                        ],
                        if (flip) ...[
                          const SizedBox(height: 7),
                          Text(
                            '此程序包含翻面，当前翻面模型仅支持粘接底板。',
                            style: label(color: amber),
                          ),
                        ],
                        if (remount || invalid != null) ...[
                          const SizedBox(height: 9),
                          Text(
                            invalid ?? '更换装夹会恢复原始毛坯并清空校验结果。刀路保持不变，请重新检查干涉。',
                            style: label(
                              color: invalid != null ? danger : amber,
                            ).copyWith(height: 1.5),
                          ),
                        ],
                      ],
                    );
                  },
                ),
              ),
            ),
            const Divider(height: 1, color: line),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 13),
              child: Row(
                children: [
                  TextButton.icon(
                    onPressed: change || remount
                        ? null
                        : () => Navigator.pop<StockDecision>(context, (
                            setup: original,
                            remount: false,
                            inspect: true,
                          )),
                    icon: const Icon(Icons.view_in_ar, size: 18),
                    label: const Text('查看夹具'),
                  ),
                  const Spacer(),
                  TextButton(
                    onPressed: () => Navigator.pop(context),
                    child: const Text('取消'),
                  ),
                  const SizedBox(width: 10),
                  FilledButton(
                    onPressed: invalid != null || (!change && !remount)
                        ? null
                        : apply,
                    child: Text(remount ? '重新装夹并回到起点' : '应用材质'),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
