WITH RECURSIVE up(oid, anc, depth) AS (
    SELECT c.oid, c.oid, 0
    FROM pg_catalog.pg_class AS c
    WHERE c.relispartition
    UNION ALL
    SELECT u.oid, i.inhparent, u.depth + 1
    FROM up AS u
    JOIN pg_catalog.pg_inherits AS i ON i.inhrelid = u.anc
    WHERE EXISTS (
        SELECT 1
        FROM pg_catalog.pg_class AS pc
        WHERE pc.oid = u.anc AND pc.relispartition
    )
),
roots AS (
    SELECT DISTINCT ON (oid) oid, anc AS root
    FROM up
    ORDER BY oid, depth DESC
)
SELECT pg_catalog.json_build_object('kind', r.kind, 'source', r.source, 'target', r.target, 'name', r.name)::text
FROM (
    SELECT 'table' AS kind,
        CASE WHEN n.nspname = 'public' THEN c.relname::text ELSE n.nspname::text || '.' || c.relname::text END AS source,
        CASE WHEN n.nspname = 'public' THEN c.relname::text ELSE n.nspname::text || '.' || c.relname::text END AS target,
        CASE WHEN n.nspname = 'public' THEN c.relname::text ELSE n.nspname::text || '.' || c.relname::text END AS name
    FROM pg_catalog.pg_class AS c
    JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace
    WHERE n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        AND n.nspname !~ '^pg_(toast_)?temp(_[0-9]+)?$'
        AND NOT c.relispartition
        AND c.relkind IN ('r', 'p', 'f')
    UNION
    SELECT 'fk',
        CASE WHEN sn.nspname = 'public' THEN s.relname::text ELSE sn.nspname::text || '.' || s.relname::text END,
        CASE WHEN tn.nspname = 'public' THEN t.relname::text ELSE tn.nspname::text || '.' || t.relname::text END,
        k.conname::text
    FROM pg_catalog.pg_constraint AS k
    JOIN pg_catalog.pg_class AS s0 ON s0.oid = k.conrelid
    LEFT JOIN roots AS rs ON rs.oid = s0.oid
    JOIN pg_catalog.pg_class AS s ON s.oid = COALESCE(rs.root, s0.oid)
    JOIN pg_catalog.pg_namespace AS sn ON sn.oid = s.relnamespace
    JOIN pg_catalog.pg_class AS t0 ON t0.oid = k.confrelid
    LEFT JOIN roots AS rt ON rt.oid = t0.oid
    JOIN pg_catalog.pg_class AS t ON t.oid = COALESCE(rt.root, t0.oid)
    JOIN pg_catalog.pg_namespace AS tn ON tn.oid = t.relnamespace
    WHERE k.contype = 'f'
        AND k.conparentid = 0
        AND sn.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        AND sn.nspname !~ '^pg_(toast_)?temp(_[0-9]+)?$'
        AND tn.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        AND tn.nspname !~ '^pg_(toast_)?temp(_[0-9]+)?$'
        AND s0.relkind IN ('r', 'p')
        AND t0.relkind IN ('r', 'p')
    UNION
    SELECT 'view',
        CASE WHEN vn.nspname = 'public' THEN v.relname::text ELSE vn.nspname::text || '.' || v.relname::text END,
        CASE WHEN tn.nspname = 'public' THEN t.relname::text ELSE tn.nspname::text || '.' || t.relname::text END,
        CASE WHEN vn.nspname = 'public' THEN v.relname::text ELSE vn.nspname::text || '.' || v.relname::text END
    FROM pg_catalog.pg_rewrite AS rw
    JOIN pg_catalog.pg_class AS v ON v.oid = rw.ev_class
    JOIN pg_catalog.pg_namespace AS vn ON vn.oid = v.relnamespace
    JOIN pg_catalog.pg_depend AS d ON d.objid = rw.oid
        AND d.classid = 'pg_catalog.pg_rewrite'::pg_catalog.regclass
        AND d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass
    JOIN pg_catalog.pg_class AS t0 ON t0.oid = d.refobjid
    LEFT JOIN roots AS rt ON rt.oid = t0.oid
    JOIN pg_catalog.pg_class AS t ON t.oid = COALESCE(rt.root, t0.oid)
    JOIN pg_catalog.pg_namespace AS tn ON tn.oid = t.relnamespace
    WHERE rw.rulename = '_RETURN'
        AND d.refobjid <> rw.ev_class
        AND vn.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        AND vn.nspname !~ '^pg_(toast_)?temp(_[0-9]+)?$'
        AND tn.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        AND tn.nspname !~ '^pg_(toast_)?temp(_[0-9]+)?$'
        AND v.relkind IN ('v', 'm')
        AND t0.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
) AS r
ORDER BY r.kind, r.source, r.target, r.name;
