"""End-to-end FFI smoke & performance test for the shipped native library
(libcnc_engine.dylib on macOS, cnc_engine.dll on Windows).
Verifies GPU zero-readback (Metal IOSurface / DX12 DXGI), supersampling modes,
384x216 detail inset, and 5-axis simulation commands."""

import ctypes
import json
import sys
import time
from pathlib import Path


def main() -> int:
    if len(sys.argv) < 2:
        print("Usage: verify_native_gpu.py <path-to-dylib-or-dll>", file=sys.stderr)
        return 2

    lib_path = Path(sys.argv[1]).resolve()
    if not lib_path.is_file():
        print(f"ERROR: native library not found: {lib_path}", file=sys.stderr)
        return 1

    lib = ctypes.CDLL(str(lib_path))
    lib.cnc_create.restype = ctypes.c_void_p
    lib.cnc_destroy.argtypes = [ctypes.c_void_p]
    lib.cnc_enable_gpu.argtypes = [ctypes.c_void_p]
    lib.cnc_enable_gpu.restype = ctypes.c_uint32
    lib.cnc_frame_gpu.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.c_double,
        ctypes.c_float,
        ctypes.c_float,
        ctypes.c_float,
        ctypes.c_uint32,
    ]
    lib.cnc_frame_gpu.restype = ctypes.c_uint32
    lib.cnc_gpu_handles.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_size_t),
        ctypes.POINTER(ctypes.c_size_t),
        ctypes.POINTER(ctypes.c_uint32),
        ctypes.POINTER(ctypes.c_uint32),
        ctypes.POINTER(ctypes.c_uint32),
    ]
    lib.cnc_command.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t]
    lib.cnc_command.restype = ctypes.c_char_p

    ptr = lib.cnc_create()
    if not ptr:
        print("ERROR: cnc_create() returned null (no GPU adapter available)", file=sys.stderr)
        return 1

    try:
        # 1. Verify native cutting kernel command (load built-in 5-axis sample).
        payload = json.dumps({"op": "example", "id": "cam-track"}).encode("utf-8")
        raw_reply = lib.cnc_command(ptr, payload, len(payload))
        reply = json.loads(raw_reply.decode("utf-8"))
        if "error" in reply:
            print(f"ERROR: cnc_command failed: {reply['error']}", file=sys.stderr)
            return 1
        print(
            f"Loaded example cam-track: total={reply.get('total'):.2f}s, "
            f"segments={reply.get('segments')}, cols={reply.get('cols')}x{reply.get('rows')}"
        )

        # 2. Verify zero-readback GPU presentation init.
        gpu_ok = lib.cnc_enable_gpu(ptr)
        if gpu_ok == 0:
            print("ERROR: cnc_enable_gpu() returned 0", file=sys.stderr)
            return 1

        # 3. Warm up + benchmark 1080p zero-readback frames (1x, 2x live, 4-round stationary + inset).
        flags_1x = 0x1F  # includes detail inset bit (16)
        assert lib.cnc_frame_gpu(ptr, 1920, 1080, 1.0, 0.7, 0.5, 1.0, flags_1x) == 1

        t0 = time.perf_counter()
        iters = 20
        for i in range(iters):
            ok = lib.cnc_frame_gpu(
                ptr, 1920, 1080, 1.0 + i * 0.05, 0.7 + i * 0.03, 0.5, 1.0, flags_1x
            )
            assert ok == 1, f"cnc_frame_gpu failed on iter {i}"
        ms_1x = (time.perf_counter() - t0) * 1000.0 / iters

        # 2x live supersampling + 384x216 inset (warm up 2x targets first)
        flags_live = 0x1F | (1 << 26)
        assert lib.cnc_frame_gpu(ptr, 1280, 720, 1.0, 0.8, 0.5, 1.0, flags_live) == 1
        t1 = time.perf_counter()
        for i in range(10):
            ok = lib.cnc_frame_gpu(
                ptr, 1280, 720, 1.0, 0.8 + i * 0.02, 0.5, 1.0, flags_live
            )
            assert ok == 1, f"2x live supersampling failed on iter {i}"
        ms_live = (time.perf_counter() - t1) * 1000.0 / 10.0

        # 4-round stationary supersampling accumulation
        for r in range(1, 5):
            ok = lib.cnc_frame_gpu(ptr, 1280, 720, 2.0, 0.8, 0.5, 1.0, 0x1F | (r << 23))
            assert ok == 1, f"stationary round {r} failed"

        h_main = ctypes.c_size_t(0)
        h_inset = ctypes.c_size_t(0)
        w = ctypes.c_uint32(0)
        h = ctypes.c_uint32(0)
        has_inset = ctypes.c_uint32(0)
        lib.cnc_gpu_handles(
            ptr,
            ctypes.byref(h_main),
            ctypes.byref(h_inset),
            ctypes.byref(w),
            ctypes.byref(h),
            ctypes.byref(has_inset),
        )
        assert h_main.value != 0, "main GPU handle is 0"
        assert h_inset.value != 0, "inset GPU handle is 0"
        assert (w.value, h.value) == (1280, 720), f"unexpected dims: {(w.value, h.value)}"

        print(
            f"GPU zero-readback verified on {sys.platform}: "
            f"1080p 1x={ms_1x:.2f}ms ({1000.0/max(ms_1x,0.01):.0f} FPS), "
            f"720p 2x-live+inset={ms_live:.2f}ms ({1000.0/max(ms_live,0.01):.0f} FPS), "
            f"handles=(main=0x{h_main.value:x}, inset=0x{h_inset.value:x})"
        )
        return 0
    finally:
        lib.cnc_destroy(ptr)


if __name__ == "__main__":
    raise SystemExit(main())
