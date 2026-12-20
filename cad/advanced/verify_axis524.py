"""Replay the three cylindrical NC jobs through the Windows release DLL.

Run with FreeCAD's Python, as for verify_axis522. The measurements below
are NC/stock checks, not a CAD tolerance or machine certification.
"""
import FreeCAD
import math
from verify_axis522 import ROOT, Replay, json_save, read, digest, frame, png

OUT = ROOT / "reports" / "axis524"
APP = ROOT / "build" / "AXIS-CNC-v5.24.0"
DLL = APP / "cnc_engine.dll"
CAMERA = (-.82, .34, .58)
EXAMPLES = (22, 23, 24)


def check(a, idx):
    j = a(op="example", id=idx)
    slug, name = j["catalog"][idx][:2]
    project = OUT / "projects" / (slug + ".axis")
    json_save(project, dict(code=j["code"], setup=j["setup"], geometry=a(op="geometry")))
    result = a(op="verify")
    axis = result["rotary"]
    assert result["alarm"] is None and result["process"]["ratio"] < 1
    assert axis["a_range_deg"][1] >= 89.99 and axis["c_travel_deg"] > 275
    assert axis["joint_removed_mm3"] > result["removed"] * .85
    assert axis["engaged_segment_seconds"] > 12
    fine = a(op="refine")
    assert fine["alarm"] is None and fine["peak_load"] < 1
    assert fine["pct"] < .5 and fine["fine"] < .101
    for check in (result, fine):
        support = check["support"]
        assert support["bodies"] == 1 and not support["loose"] and not support["unsupported"]

    loaded = a(op="load", **read(project))
    assert loaded["timeline"] == j["timeline"] and loaded["code"] == j["code"]
    runs = [r for r in j["timeline"]["runs"] if r[4:6] == [3, 1]]
    assert len(runs) == {22: 1, 23: 2, 24: 6}[idx]
    summary = []
    for run in runs:
        for f in (.07, .23, .46, .68, .87):
            t = run[0] + (run[1] - run[0]) * f
            _, s, _ = frame(a, 768, 432, t, 516, *CAMERA)
            speeds = list(a.dll.cnc_data(a.ptr)[48:53])
            assert all(math.isfinite(x) for x in speeds)
            assert s[18] > 0 and s[19] == 1 and s[16] > (summary[-1]["removed"] if summary else 0)
            summary.append(dict(time=t, xyzac=s[:5], rates=speeds, removed=s[16], cm3_min=s[18]))
    assert sum(all(abs(k) > 1e-6 for k in f["rates"]) for f in summary) >= len(summary)*.9
    v = a(op="verify")
    assert v["alarm"] is None and abs(v["removed"] - result["removed"]) < .001

    # Rewind from the final state to a real simultaneous cut. Compare the
    # surface view, raw columns and the same time reached from the beginning.
    w, h = 1280, 720
    t = summary[-2]["time"]
    def still(suffix, when, flags, camera):
        pixels, state, _ = frame(a, w, h, when, flags, *camera)
        png(OUT / f"{slug}-{suffix}.png", w, h, pixels[:h].tobytes())
        return state
    cut = still("cut", t, 516 | (1 << 26), CAMERA)
    raw = still("raw", t, 4 | (1 << 22), CAMERA)
    assert cut[:5] == raw[:5] == summary[-2]["xyzac"]
    assert abs(raw[16] - summary[-2]["removed"]) < .001 and raw[16] == cut[16]
    end = still("part", j["total"], 32 | (1 << 26), (.72, .54, 1.12))
    assert abs(end[16] - v["removed"]) < .001
    print(name, axis["a_range_deg"], "C", round(axis["c_travel_deg"], 3),
          "volume", round(v["removed"], 3), "delta %", round(fine["pct"], 5), flush=True)
    return dict(name=name, file=project.name, sha256=digest(project), duration=j["total"],
                segments=j["segments"], joint_runs=runs, rotary=axis, samples=summary,
                removed_mm3=result["removed"], support=result["support"], alarm=result["alarm"],
                load=result["process"]["ratio"], deflection_um=result["process"].get("flex_um"),
                refine=fine, replay_removed_mm3=end[16])


def main():
    (OUT / "projects").mkdir(parents=True, exist_ok=True)
    a = Replay(DLL)
    try:
        cases = [check(a, idx) for idx in EXAMPLES]
        json_save(OUT / "checks.json", dict(engine=digest(DLL), examples=cases))
    finally:
        a.close()


if __name__ == "__main__":
    main()
