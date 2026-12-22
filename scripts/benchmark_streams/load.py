"""Read the 11 Natural Earth sources in manifest order. Emit PostgreSQL COPY CSV."""
import csv
import json
from pathlib import Path
import sys

out = csv.writer(sys.stdout)
for entry in Path(__file__).with_name('sources.sha256').read_text().splitlines():
    path = Path(entry.split()[1])
    rows = json.loads(path.read_bytes())['features']
    for i, row in enumerate(rows):
        p = {k.lower(): v for k, v in row['properties'].items()}
        props = dict(source=path.stem, row=i, name=p.get('name'), kind=p.get('featurecla'))
        out.writerow([json.dumps(row['geometry'], separators=(',', ':')),
                      json.dumps(props, ensure_ascii=False)])
