"""Linux CLI benchmark. Build release topobuf and the arc_stats example first."""
import argparse
import json
from pathlib import Path
import random
from statistics import median
import subprocess
import tempfile

from benchmark_spatial import record

CLI = Path("target/release/topobuf")
STATS = CLI.parent / "examples/arc_stats"
MODES = ["spatial", "layer", "sequential"]

# A small parent prevents Python's own resident set from inflating child ru_maxrss.
RUNNER = r"""
#include <sys/wait.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>
#include <stdio.h>
int main(int argc, char **argv) {
    struct timespec a,b;
    struct rusage usage;
    int status;
    clock_gettime(CLOCK_MONOTONIC,&a);
    pid_t child=fork();
    if (child==0) { execv(argv[1], argv+1); _exit(127); }
    if (child<0 || wait4(child,&status,0,&usage)<0 || status!=0) return 1;
    clock_gettime(CLOCK_MONOTONIC,&b);
    printf("%.3f %.3f\n", (b.tv_sec-a.tv_sec)*1000.+(b.tv_nsec-a.tv_nsec)/1e6,
        usage.ru_maxrss/1024.);
}
"""


def generate(side, overlap):
    for layer in range(3):
        ids = list(range(side**2))
        random.Random(42 + layer).shuffle(ids)
        for i in ids:
            x, y = i % side, i // side
            shift = 0 if overlap else layer * (side + 5)

            def pos(a, b):
                return [120.0 + (a + shift)*0.001, 30.0 + b*0.001]

            ring = [pos(x, y), pos(x+1, y), pos(x+1, y+1), pos(x, y+1), pos(x, y)]
            if layer == 1:
                ring.reverse()
            geom = (dict(type="LineString", coordinates=ring[:2]) if layer == 2
                    else dict(type="Polygon", coordinates=[ring]))
            yield {"type": "Feature", "topobuf:layer": f"L{layer}", "id": i,
                   "properties": {"class": (i + layer) % 13}, "geometry": geom}


def fingerprint(rows):
    return {(row["topobuf:layer"], row["id"]): record(row) for row in rows}


def benchmark(root, opts, overlap):
    rows = list(generate(opts.side, overlap))
    expected = fingerprint(rows)
    source = root / "input.geojson"
    source.write_text(json.dumps(dict(type="FeatureCollection", features=rows), separators=(",", ":")))
    out = root / "restored.geojson"
    samples = {mode: [] for mode in MODES}
    results = {}

    def run(*args):
        data = subprocess.check_output([root / "measure", CLI, *args, "--force"])
        return list(map(float, data.split()))

    for i in range(opts.runs + 1):
        k = i % len(MODES)
        for mode in MODES[k:] + MODES[:k]:
            path = root / (mode + ".topobuf")
            flags = [] if mode == "spatial" else ["--partition", mode]
            write = run("encode", source, path, "--chunk-features", str(opts.chunk), *flags)
            read = run("decode", path, out)
            if i == 0:
                decoded = json.loads(out.read_bytes())["features"]
                if len(decoded) != len(rows) or fingerprint(decoded) != expected:
                    raise AssertionError((mode, "round trip"))
                stats = json.loads(subprocess.check_output([STATS, path]))
                if bool(stats["cross"]) != (mode == "spatial" and overlap):
                    raise AssertionError((mode, stats))
                results[mode] = dict(bytes=path.stat().st_size, **stats)
            else:
                samples[mode].append(write + read)
    for mode in MODES:
        names = ["write_ms", "write_mib", "read_ms", "read_mib"]
        results[mode].update(zip(names, map(median, zip(*samples[mode]))))
        print(json.dumps(dict(overlap=overlap, mode=mode, **results[mode])), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--side", type=int, default=96)
    parser.add_argument("--chunk", type=int, default=512)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        subprocess.run(["cc", "-x", "c", "-", "-o", root / "measure"],
                       text=True, input=RUNNER, check=True)
        for shared in (True, False):
            benchmark(root, args, shared)
