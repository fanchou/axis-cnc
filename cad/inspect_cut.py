"""Re-import the simulator output in FreeCAD. Pass the cut STL directory and comparison report."""

# FreeCAD bootstraps the embedded interpreter. Import it before binding
# pathlib and json in the main module.
import FreeCAD  # noqa: F401, I001
import json
import sys
from pathlib import Path
import Mesh
import numpy as np
import Part

out = Path(sys.argv[1])
report = json.loads(Path(sys.argv[2]).read_text(encoding="utf8"))
rows = []
for part in report:
    slug = part["cad"]["slug"]
    target = Part.read(
        str(Path(__file__).resolve().parent / "models" / slug / "target.step")
    )
    mesh = Mesh.Mesh(str(out / (slug + "-cut.stl")))
    geom = part["production_plan"]
    # Mesh.Volume uses a low-precision reduction for dense files. Retain
    # the original value and independently sum the signed tetrahedra in f64.
    facets = np.fromfile(
        str(out / (slug + "-cut.stl")),
        offset=84,
        dtype=[("n", "3f"), ("v", "(3,3)f"), ("attr", "u2")],
    )
    vertices = facets["v"].astype(np.float64)
    assert mesh.CountFacets == len(vertices)
    volume = (
        np.einsum(
            "ij,ij->i", vertices[:, 0], np.cross(vertices[:, 1], vertices[:, 2])
        ).sum()
        / 6.0
    )
    delta = volume - geom["simulated_mm3"]
    row = dict(
        slug=slug,
        closed=mesh.isSolid(),
        triangles=mesh.CountFacets,
        source=part["cad"]["step_sha256"],
        freecad_mesh_mm3=mesh.Volume,
        reloaded_mm3=volume,
        step_mm3=target.Volume,
        stl_minus_sim=delta,
        stl_minus_step=volume - target.Volume,
    )
    print("CUT", row, flush=True)
    rows.append(row)
    del mesh, target, facets, vertices
(out / "freecad.json").write_text(json.dumps(rows, indent=2), encoding="utf8")
if not all(it["closed"] and abs(it["stl_minus_sim"]) < 0.05 for it in rows):
    raise SystemExit("At least one cut result requires inspection")


