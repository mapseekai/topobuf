#!/usr/bin/env bash
# Run from an empty data directory using a dedicated local PostGIS database.
set -euo pipefail
: "${PGDATABASE:?Set PGDATABASE to a fresh benchmark database with PostGIS enabled}"
src=$(cd "$(dirname "$0")" && pwd)
while read -r digest file; do
    if [[ ! -e "$file" ]]; then
        curl -fsSL "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/ne_10m_$file" -o "$file"
    fi
done <"$src/sources.sha256"
sha256sum -c "$src/sources.sha256"
psql -X -v ON_ERROR_STOP=1 -c 'CREATE UNLOGGED TABLE features (id bigserial PRIMARY KEY, geom geometry(Geometry,4326), props jsonb)'
python3 "$src/load.py" | psql -X -v ON_ERROR_STOP=1 \
    -c 'CREATE TEMP TABLE raw(g text,p jsonb)' -c 'COPY raw FROM STDIN WITH (FORMAT csv)' \
    -c 'INSERT INTO features(geom,props) SELECT ST_GeomFromGeoJSON(g),p FROM raw'
psql -X -v ON_ERROR_STOP=1 -f "$src/segments.sql"
for table in features segments; do
    echo "select to_jsonb(id) as id,st_asewkb(geom) as wkb,props as properties from $table order by id" >"$table.sql"
    psql -XAt -v ON_ERROR_STOP=1 -c "SELECT json_build_object('id',id,'ewkb',encode(ST_AsEWKB(geom),'hex'),'properties',props) FROM $table ORDER BY id" >"$table.ndjson"
    wc -lc "$table.ndjson"
done
