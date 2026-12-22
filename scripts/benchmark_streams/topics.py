"""Separate NDJSON check with explicitly named thematic layers."""
import json
import subprocess as sp
import sys
from run import measure, MODES

query = """
SELECT json_build_object(
    'id', id, 'ewkb', encode(ST_AsEWKB(geom),'hex'), 'properties', props,
    'layer', (props->>'source') || '/' || substr(ST_GeometryType(geom),4))
FROM features ORDER BY id
"""
with open('topics.ndjson', 'wb') as f:
    sp.run(['psql','-XAt','-v','ON_ERROR_STOP=1','-c',query], stdout=f, check=True)
for mode in MODES:
    measure('ndjson', sys.argv[1], 'topics', 115004, mode, 1)
    path = f'topics.ndjson.{mode}.topobuf'
    info = json.loads(sp.check_output(['topobuf','inspect',path,'--verify']))
    layers = info['metadata']['layers']
    assert len(layers) == 15 and sum(l['feature_count'] for l in layers)==115004
    stats = json.loads(sp.check_output(['arc_stats',path]))
    print(json.dumps(dict(mode=mode, layers=len(layers), **stats)),flush=True)
