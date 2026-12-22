CREATE UNLOGGED TABLE segments (
    id bigserial PRIMARY KEY,
    geom geometry(Geometry,4326),
    props jsonb
);
INSERT INTO segments(geom,props)
SELECT d.geom, f.props || jsonb_build_object('segment',d.path[1])
FROM features f CROSS JOIN LATERAL ST_DumpSegments(f.geom) d
WHERE f.props->>'source'='railroads'
ORDER BY f.id,d.path;

INSERT INTO segments(geom,props)
SELECT geom,props FROM features
WHERE props->>'source' IN ('airports','ports','lakes','rivers_lake_centerlines')
ORDER BY id;
ANALYZE segments;
