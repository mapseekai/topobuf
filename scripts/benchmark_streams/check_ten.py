"""Check every little-endian EWKB record by ID, outside timed writer runs."""
from array import array
import json
import mmap
from pathlib import Path
import sys

offsets = array('Q', [0])
with Path('ten.ndjson').open('rb') as source:
    for record in source:
        offsets.append(offsets[-1] + len(record))
    assert len(offsets) == 10_000_001
    seen = bytearray(len(offsets))
    with mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as data, open(sys.argv[1], 'rb') as rows:
        assert json.loads(next(rows))['type'] == 'TopoBufContext'
        for line in rows:
            decoded = json.loads(line)
            i = decoded['id']
            assert 1 <= i <= 10_000_000 and not seen[i]
            seen[i] = 1
            original = json.loads(data[offsets[i-1]:offsets[i]])
            assert i == original['id'] and decoded['properties'] == original['properties']
            assert decoded['wkb'] == original['ewkb'], i
            assert decoded['layer'] == ('default/LineString' if i % 2 else 'default/Point')
    assert sum(seen) == 10_000_000
    print('Verified 10000000 distinct IDs, layers, properties and EWKB byte sequences')
