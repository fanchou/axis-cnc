"""Round trip the complete double-sided blisk project through the release engine.

Run with FreeCAD's Python after building AXIS-CNC-v5.26.0. Use the unmodified
integrated inspection command. Presentation views never set the CAD flag.
"""
import FreeCAD
import math
from verify_axis522 import ROOT, Replay, json_save, read, digest, frame, png

OUT = ROOT / "reports" / "axis526"
APP = ROOT / "build" / "AXIS-CNC-v5.26.0"
DLL = APP / "cnc_engine.dll"
CAMERA = (.48, .38, .82)
EXAMPLES = (25,)


def finish_camera(idx):
    return (.68, .83, 1.20)


def check(a, idx):
    job = a(op="example", id=idx)
    slug, name = job["catalog"][idx][:2]
    print(idx, name, job["total"], flush=True)
    assert job["model"] and job["design"] and job["ended"]
    assert job["setup"]["round"] and len(job["setup"]["tools"]) == 4
    assert [(c["old"], c["new"]) for c in job["changes"]] == [(0, 1), (1, 2), (2, 3)]
    assert job["code"].strip().endswith("M30")
    project = OUT / "projects" / (slug + ".axis")
    geometry = a(op="geometry")
    assert geometry["stl"] and geometry["surface"]
    json_save(project, dict(code=job["code"], setup=job["setup"], geometry=geometry))
    w, h = 1280, 768

    def still(suffix, t, flags, camera):
        im, s, _ = frame(a, w, h, t, flags | (1 << 26), *camera)
        assert not (flags & (1 << 19)) and abs(s[10] - t) < .001
        png(OUT / f"{slug}-{suffix}.png", w, h, im[:h].tobytes())
        return s

    blank = still("blank", 0, 516, CAMERA)
    assert blank[16] == 0 and blank[17] > 0
    result = a(op="inspect_all")
    json_save(OUT / (slug + "-inspection.json"), result)
    axis, fine, process = result["rotary"], result["refine"], result["process"]
    print("inspection", result["qualified"], "A", axis["a_range_deg"], "C",
          axis["c_travel_deg"], "estimated flex", process["flex_um"], flush=True)
    assert result["qualified"] and not result["unavailable"]
    assert result["alarm"] is None and fine["alarm"] is None
    assert result["removed"] / blank[17] > .4
    assert process["ratio"] < 1 and process["flex_um"] < 20
    assert {t["id"] for t in process["tools"] if t["volume"] > 0} == {1, 2, 3, 4}
    assert axis["a_range_deg"][1] >= 87 and axis["c_travel_deg"] > 3500
    assert axis["joint_removed_mm3"] > 230000 and axis["engaged_segment_seconds"] > 1100
    assert fine["pct"] < .5 and fine["fine"] < .101
    for data in (result, fine):
        sup = data["support"]
        assert sup["bodies"] == 1 and not sup["loose"] and not sup["unsupported"]
        assert data["profile"]["deep"] == 0
        assert data["solid"]["missing_mm3"] == 0
        assert data["surface_band"]["outside"] == data["surface_band"]["unresolved"] == [0, 0]

    # Exercise a fresh load with just the exported project, without a library ID.
    a(op="example", id=0)
    loaded = a(op="load", **read(project))
    assert loaded["design"] and loaded["model"] == job["model"]
    for key in ("timeline", "changes", "code", "segments"):
        assert loaded[key] == job[key], key
    win = job["flip_window"]
    assert win["end"] - win["start"] >= 29.99
    turn = still("flip", (win["start"]+win["end"])*.5, 516, (.83, .40, .72))
    assert turn[1] == -100 and turn[2] == 25 and turn[19] == 0
    for i, c in enumerate(job["changes"]):
        t = c["edges"][3]
        _, s, _ = frame(a, 768, 432, t, 517, -.82, .34, 1.)
        assert s[16] > 0 and abs(s[10] - t) < .001
        if i == 2:
            still("change", t, 517, (-.82, .34, 1.))
    runs = [r for r in job["timeline"]["runs"] if r[4:6] == [3, 1]]
    assert len(runs) == 48
    samples = []
    for run in runs:
        for f in (.51, .58, .65, .72):
            t = run[0] + (run[1] - run[0]) * f
            _, s, _ = frame(a, 768, 432, t, 516, *CAMERA)
            rates = list(a.dll.cnc_data(a.ptr)[48:53])
            assert all(math.isfinite(k) for k in rates)
            assert s[19] == 1
            if s[18] <= 0 or s[16] <= (samples[-1]["removed"] if samples else 0):
                continue
            samples.append(dict(time=t, xyzac=s[:5], rates=rates, removed=s[16], cm3_min=s[18]))
            break
        else:
            raise AssertionError(f'no cutting contact sampled in {run}')
    assert sum(all(abs(k) > 1e-6 for k in f["rates"]) for f in samples) >= len(samples)*.9
    replay = a(op="verify")
    assert replay["alarm"] is None and abs(replay["removed"] - result["removed"]) < .001
    t = samples[-2]["time"]
    cut = still("cut", t, 516, CAMERA)
    raw = still("raw", t, 4 | (1 << 22), CAMERA)
    assert cut[:5] == raw[:5] == samples[-2]["xyzac"]
    assert abs(raw[16] - samples[-2]["removed"]) < .001 and raw[16] == cut[16]
    end = still("part", job["total"], 32, finish_camera(idx))
    assert abs(end[16] - replay["removed"]) < .001 and end[2] == 25 and abs(end[3]) < .001
    print("reloaded", name, end[16], round(end[16]/blank[17]*100, 3), flush=True)
    return dict(id=idx, name=name, file=project.name, sha256=digest(project),
                duration=job["total"], segments=job["segments"], joint_runs=runs,
                rotary=axis, changes=job["changes"], samples=samples,
                initial_mm3=blank[17], removed_mm3=result["removed"],
                removed_pct=result["removed"]/blank[17]*100, replay_removed_mm3=end[16],
                qualified=result["qualified"], support=result["support"], alarm=result["alarm"],
                load=process["ratio"], deflection_um=process["flex_um"],
                fine_pitch=fine["fine"], delta_pct=fine["pct"],
                inspection=slug+"-inspection.json")


def main():
    (OUT / "projects").mkdir(parents=True, exist_ok=True)
    a = Replay(DLL)
    try:
        cases = [check(a, idx) for idx in EXAMPLES]
        suite = a(op="suite")
        json_save(OUT / "suite.json", suite)
        assert len(suite["cases"]) == 26 and all(c["ok"] for c in suite["cases"])
        json_save(OUT / "checks.json", dict(engine=digest(DLL), examples=cases))
    finally:
        a.close()


if __name__ == "__main__":
    main()
