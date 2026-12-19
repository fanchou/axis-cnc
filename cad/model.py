"""Build the independent fixture solids using separate OCCT processes.
python cad/model.py <text2cad.exe> <OCCT-DLL-directory> <FreeCAD-bin/python.exe>
"""

import json
import math
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

P = Path(__file__).resolve().parent
WORK = P.parent / "build" / "cad"
OUT = P / "models"
for directory in [WORK / "fixtures", P / "fixtures", OUT]:
    directory.mkdir(parents=True, exist_ok=True)
PI = math.pi


class Model:
    def __init__(self, name, title, length, width, height, disc=False):
        self.name = name
        self.title = title
        self.length, self.width, self.h = length, width, height
        self.x, self.y = (0, 0) if disc else (length / 2, width / 2)
        self.p = {}
        self.ops = []
        self.left = "stock"
        if disc:
            self.add("stock", "cylinder", size=[height], diameter=length)
        else:
            self.add("stock", "box_solid", size=[length, width, height])

    def param(self, key, val):
        self.p[key] = {"source": "assumption", "value": float(val)}
        return key

    def add(self, key, op, **kw):
        if "size" in kw:
            kw["size"] = [
                self.param(key + "_d" + str(n), d) for n, d in enumerate(kw["size"])
            ]
        for typ in ["diameter", "radius"]:
            if typ in kw:
                kw[typ] = self.param(key + "_" + typ, kw[typ])
        self.ops.append(dict(id=key, op=op, failure_policy="hard_fail", **kw))

    def cut(self, key, op, **kw):
        self.add(key, op, **kw)
        self.add("cut_" + key, "cut", operands=[self.left, key])
        self.left = "cut_" + key

    def hole(self, key, x, y, d, depth):
        self.cut(
            key,
            "cylinder",
            size=[depth + 1],
            diameter=d,
            origin=[self.x + x, self.y + y, self.h - depth],
        )

    def execute(self):
        src = {
            "schema_version": "text2cad.part_dsl.v1",
            "part_id": self.name,
            "units": "mm",
            "parameters": self.p,
            "features": self.ops,
            "outputs": {"step": "artifacts/part.step", "glb": None},
        }
        path = P / "fixtures" / (self.name + ".part.cad.json")
        path.write_text(
            json.dumps(src, ensure_ascii=False, indent=2) + "\n", encoding="utf8"
        )
        shutil.copy(path, WORK / "fixtures" / path.name)
        env = dict(os.environ)
        env["PATH"] = (
            str(Path(sys.argv[2]).resolve()) + os.pathsep + env.get("PATH", "")
        )
        exe = str(Path(sys.argv[1]).resolve())
        rc = subprocess.run(
            [exe, "kernel-fixture", self.name], cwd=WORK, env=env, capture_output=True
        )
        log = (rc.stdout + rc.stderr).decode("utf8", errors="replace")
        (WORK / (self.name + ".log")).write_text(log, encoding="utf8")
        match = re.search(r"runs[\\/]([a-z0-9-]+)", log)
        if not match or rc.returncode:
            raise ValueError(log[-800:])
        run = WORK / "runs" / match[1]
        check = json.loads((run / "validation" / "brep_report.json").read_text())
        if (
            not check["passed"]
            or check["solid_count"] != 1
            or not check["closed_shell"]
        ):
            raise ValueError(f"OCCT did not produce one valid solid: {run}")
        step = run / "artifacts" / "part.step"
        if not step.exists():
            raise ValueError((run / "validation" / "diagnosis.json").read_text()[:500])
        out = OUT / self.name
        out.mkdir(exist_ok=True)
        shutil.copy(step, out / "text2cad.step")
        shutil.copy(
            run / "validation" / "brep_report.json", out / "text2cad-check.json"
        )
        subprocess.run(
            [sys.argv[3], str(P / "model.py"), "--freecad", self.name], check=True
        )

    def inspection_points(self):
        import math

        if self.name == "jig":
            for x in [-30, 30]:
                for y in [-15, 15]:
                    yield "通孔", [(x, y), (x + 2.95, y)]
                    yield "沉台", [(x + 3.1, y), (x + 4.9, y), (x + 5.1, y)]
            for y, d in [(-11, 3), (0, 4), (11, 3)]:
                yield "槽底及槽肩", [(0, y), (0, y + d - 0.05), (0, y + d + 0.05)]
        elif self.name == "vee":
            for y in [-10, 10]:
                yield (
                    "V 槽尖及侧壁",
                    [(3, y + u) for u in [0, 0.4, 0.6, 1.5, 2.7, 3.9, 4.1]],
                )
            for x in [-24, -8, 8, 24]:
                yield "通孔及沉头", [(x + u, 0) for u in [0, 1.9, 2.2, 3.9, 4.1]]
        elif self.name == "cradle":
            for y, r in [(-14, 3), (0, 4), (14, 6)]:
                yield "半圆托槽", [(3, y + u) for u in [0, r * 0.5, r - 0.05, r + 0.05]]
            yield "销孔", [(x, -8) for x in [-24, 24]]
        elif self.name == "seal":
            for angle in [0, 0.8, 2.1]:
                yield (
                    "密封槽圆角及台阶",
                    [
                        (r * math.cos(angle), r * math.sin(angle))
                        for r in [
                            11.99,
                            12.01,
                            17.99,
                            18.01,
                            18.5,
                            19,
                            21,
                            23,
                            23.5,
                            23.99,
                            24.01,
                        ]
                    ],
                )
            yield (
                "平底孔",
                [
                    (28 * math.cos(math.pi * i / 3), 28 * math.sin(math.pi * i / 3))
                    for i in range(6)
                ],
            )
            yield "外圆及槽壁复核", [(-3.90625, -34.78125), (-23.09375, 6.53125)]
        elif self.name == "manifold":
            for x in [-28, 0, 28]:
                for y in [-16, 16]:
                    yield (
                        "钻尖与倒角",
                        [(x + u, y) for u in [0, 1, 2.45, 2.55, 2.9, 3.05]],
                    )
            for x in [-17, 17]:
                yield "沉孔台阶", [(x, y) for y in [0, 7.99, 8.01, 10.99, 11.01]]
            yield "连通槽及孔壁", [(0, 0), (0, 2.99), (0, 3.01), (15.78125, -7.90625)]

    def refine(self):
        import FreeCAD as App
        import hashlib
        import json
        import math
        import shutil
        import MeshPart
        import Part
        from FreeCAD import Vector as V

        out = OUT / self.name
        step = out / "text2cad.step"
        doc = App.newDocument(self.name)
        solid = doc.addObject("Part::Feature", "BRep")
        solid.Label = self.title + " · text2CAD"
        solid.Shape = Part.read(str(step))
        assert solid.Shape.isValid() and len(solid.Shape.Solids) == 1
        main = solid

        def subtract(label, cutter):
            nonlocal main
            tool = doc.addObject("Part::Feature", "Tool")
            tool.Shape = cutter
            tool.Label = label
            feature = doc.addObject("Part::Cut", "Cut")
            feature.Base = main
            feature.Tool = tool
            feature.Label = label + " · 切除"
            main.Visibility = False
            tool.Visibility = False
            main = feature
            doc.recompute()

        if self.name == "jig":
            for a in [-30, 30]:
                for b in [-15, 15]:
                    subtract(
                        f"Ø10 沉台 ({a},{b})",
                        Part.makeCylinder(5, 5, V(self.x + a, self.y + b, self.h - 4)),
                    )
            for y, half, r, d in [(-11, 14, 3, 2), (0, 18, 4, 5), (11, 14, 3, 2)]:
                x, cy, z = self.x, self.y + y, self.h - d
                channel = Part.makeBox(2 * half, 2 * r, d + 1, V(x - half, cy - r, z))
                for end in [-half, half]:
                    channel = channel.fuse(
                        Part.makeCylinder(r, d + 1, V(x + end, cy, z))
                    )
                subtract(f"定位槽 {y}", channel.removeSplitter())
        if self.name == "cradle":
            for y, r in [(-14, 3), (0, 4), (14, 6)]:
                subtract(
                    f"R{r} 托槽",
                    Part.makeCylinder(r, 70, V(-1, 26 + y, 16), V(1, 0, 0)),
                )
        if self.name == "vee":
            for i, x in enumerate([-24, -8, 8, 24]):
                subtract(
                    f"90° 沉头 {i + 1}",
                    Part.makeCone(1.9, 4.5, 2.6, V(self.x + x, self.y, self.h - 2.1)),
                )
        if self.name == "seal":
            # Revolve two exact circular quadrants, keeping toroidal R1 floors.
            pts = [
                V(18, 0, 17),
                V(18, 0, 14),
                V(19, 0, 13),
                V(23, 0, 13),
                V(24, 0, 14),
                V(24, 0, 17),
            ]
            k = math.sqrt(0.5)
            edges = [
                Part.makeLine(pts[0], pts[1]),
                Part.Arc(pts[1], V(19 - k, 0, 14 - k), pts[2]).toShape(),
                Part.makeLine(pts[2], pts[3]),
                Part.Arc(pts[3], V(23 + k, 0, 14 - k), pts[4]).toShape(),
                Part.makeLine(pts[4], pts[5]),
                Part.makeLine(pts[5], pts[0]),
            ]
            subtract(
                "环形密封槽 R1",
                Part.Face(Part.Wire(edges)).revolve(V(), V(0, 0, 1), 360),
            )
        if self.name == "manifold":
            for x in [-28, 0, 28]:
                for y in [-16, 16]:
                    length = 2.5 / math.tan(math.radians(59))
                    top = V(self.x + x, self.y + y, self.h - 10)
                    drill = Part.makeCone(0, 2.5, length, top - V(0, 0, length)).fuse(
                        Part.makeCylinder(2.5, 11, top)
                    )
                    subtract(f"Ø5 盲孔 118° ({x},{y})", drill)
                    subtract(
                        f"孔口倒角 ({x},{y})",
                        Part.makeCone(
                            2.25, 3.5, 1.25, V(self.x + x, self.y + y, self.h - 0.75)
                        ),
                    )
        doc.recompute()
        main.Visibility = True
        main.Label = self.title
        main.Shape.exportStep(str(out / "target.step"))
        doc.saveAs(str(WORK / (self.name + ".FCStd")))
        shutil.copy(WORK / (self.name + ".FCStd"), out / "target.FCStd")
        shape = Part.read(str(out / "target.step"))
        bb = shape.BoundBox
        assert len(shape.Solids) == 1 and shape.isValid() and shape.Solids[0].isClosed()
        assert abs(shape.Volume - main.Shape.Volume) < 0.0002
        assert (
            max(
                abs(a - b)
                for a, b in zip(
                    [bb.XLength, bb.YLength, bb.ZLength],
                    [self.length, self.width, self.h],
                )
            )
            < 0.0001
        ), bb
        # Each vertical section is evaluated on the reloaded STEP, before meshing.
        # An empty intersection is an open through-hole, not a Z = 0 surface.
        probes = []
        for feature, points in self.inspection_points():
            for x, y in points:
                a = V(self.x + x, self.y + y, -1)
                b = V(self.x + x, self.y + y, self.h + 1)
                section = shape.section(Part.makeLine(a, b))
                hits = [p.Point.z - self.h for p in section.Vertexes]
                probes.append(
                    dict(feature=feature, x=x, y=y, z=max(hits) if hits else None)
                )
        deviation = {"seal": 0.0001, "manifold": 0.00003}.get(self.name, 0.0007)
        mesh = MeshPart.meshFromShape(
            Shape=shape,
            LinearDeflection=deviation,
            AngularDeflection=0.07,
            Relative=False,
        )
        mesh.write(str(out / "target.stl"))
        assert mesh.isSolid()
        digest = lambda p: hashlib.sha256((out / p).read_bytes()).hexdigest()
        attrs = {
            "slug": self.name,
            "title": self.title,
            "size": [self.length, self.width, self.h],
            "kernel": "text2CAD / OpenCascade",
            "verified_in": "FreeCAD " + ".".join(App.Version()[:3]),
            "dsl_ops": len(self.ops),
            "source_volume": solid.Shape.Volume,
            "cad_volume": shape.Volume,
            "solids": len(shape.Solids),
            "faces": len(shape.Faces),
            "triangles": mesh.CountFacets,
            "linear_deflection": deviation,
            "angular_deflection": 0.07,
            "gauges": probes,
            "step_sha256": digest("target.step"),
            "stl_sha256": digest("target.stl"),
        }
        (out / "inspection.json").write_text(
            json.dumps(attrs, ensure_ascii=False, indent=2) + "\n", encoding="utf8"
        )
        App.closeDocument(doc.Name)
        print("OK", self.name, round(shape.Volume, 5), mesh.CountFacets, flush=True)


def jobs():
    p = Model("jig", "快换定位板", 80, 56, 14)
    for x in [-30, 30]:
        for y in [-15, 15]:
            key = "stud" + str(len(p.ops))
            p.hole(key, x, y, 6, 15)
    yield p
    p = Model("vee", "双角度光轴定位座", 68, 50, 14)
    for idx, (y, angle, tip) in enumerate([(-10, 90, 0), (10, 60, 0.5)]):
        a = tip + 5 * math.tan(math.radians(angle / 2))
        poly = [[-a, 5], [-tip, 0]] + ([[tip, 0]] if tip else []) + [[a, 5]]
        p.cut(
            "groove" + str(idx),
            "extrude_profile",
            size=[70],
            origin=[-1, 25 + y, 10],
            direction=[1, 0, 0],
            x_axis=[0, 1, 0],
            profile=poly,
        )
    for i, x in enumerate([-24, -8, 8, 24]):
        p.hole("bolt" + str(i), x, 0, 4, 15)
    yield p
    p = Model("cradle", "三规格管路托座", 68, 52, 16)
    for i, x in enumerate([-24, 24]):
        p.hole("pin" + str(i), x, -8, 4, 17)
    yield p
    p = Model("seal", "液压缸密封端盖", 70, 70, 16, True)
    p.hole("pilot", 0, 0, 24, 4)
    for i in range(6):
        p.hole(
            "bolt" + str(i), 28 * math.cos(i * PI / 3), 28 * math.sin(i * PI / 3), 5, 6
        )
    yield p
    p = Model("manifold", "双腔分配块", 76, 48, 18)
    p.cut(
        "link",
        "extrude_profile",
        profile=[[0, 0], [34, 0], [34, 6], [0, 6]],
        size=[5],
        origin=[21, 21, 14],
    )
    for i, x in enumerate([-17, 17]):
        p.hole("port" + str(i), x, 0, 16, 8)
        p.hole("land" + str(i), x, 0, 22, 3)
    yield p


if __name__ == "__main__":
    failures = []
    for job in jobs():
        if sys.argv[1] == "--freecad":
            if sys.argv[2] == job.name:
                job.refine()
                break
            continue
        if len(sys.argv) > 4 and job.name not in sys.argv[4:]:
            continue
        try:
            job.execute()
        except Exception as e:
            import traceback

            traceback.print_exc()
            failures.append(job.name)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))


