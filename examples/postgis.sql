-- Custom query contract: wkb BYTEA, id JSONB, properties JSONB.
SELECT
    ST_AsEWKB(geom) AS wkb,
    to_jsonb(gid) AS id,
    jsonb_build_object('name', name, 'material', material) AS properties
FROM public.parcels
ORDER BY gid;
