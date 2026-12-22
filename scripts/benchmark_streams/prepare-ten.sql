CREATE UNLOGGED TABLE edge_vertex AS
SELECT row_number() over () AS id, src.id AS parent, s.geom
FROM (SELECT id,geom FROM features ORDER BY id) src
CROSS JOIN LATERAL ST_DumpSegments(src.geom) s
LIMIT 5000000;
ALTER TABLE edge_vertex ADD PRIMARY KEY (id);
ANALYZE edge_vertex;
SELECT count(*) FROM edge_vertex;
