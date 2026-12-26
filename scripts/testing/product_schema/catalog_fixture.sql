\set ON_ERROR_STOP on
\set QUIET on
\pset tuples_only on
\pset format unaligned
BEGIN;
DO $$
DECLARE
    n integer;
BEGIN
    SELECT count(*) INTO n
    FROM pg_catalog.pg_class AS c
    JOIN pg_catalog.pg_namespace AS ns ON ns.oid = c.relnamespace
    WHERE ns.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        AND c.relkind IN ('r', 'p', 'v', 'm', 'S');
    IF n <> 0 THEN
        RAISE EXCEPTION 'catalog_fixture: disposable empty database required, found % user relation(s)', n;
    END IF;
END
$$;
CREATE TABLE public.erpx_probe_parent (
    a integer NOT NULL,
    b integer NOT NULL,
    CONSTRAINT erpx_probe_parent_pk PRIMARY KEY (a, b)
) PARTITION BY RANGE (a);
CREATE TABLE public.erpx_probe_parent_default
    PARTITION OF public.erpx_probe_parent DEFAULT;
CREATE TABLE public.erpx_probe_child (
    id integer NOT NULL,
    parent_a integer NOT NULL,
    parent_b integer NOT NULL,
    CONSTRAINT erpx_probe_child_pk PRIMARY KEY (id),
    CONSTRAINT erpx_probe_child_parent_fk FOREIGN KEY (parent_a, parent_b) REFERENCES public.erpx_probe_parent (a, b)
);
CREATE TABLE public.erpx_probe_external (
    id integer NOT NULL,
    child_id integer NOT NULL,
    CONSTRAINT erpx_probe_external_pk PRIMARY KEY (id),
    CONSTRAINT erpx_probe_external_child_fk FOREIGN KEY (child_id) REFERENCES public.erpx_probe_child (id)
);
CREATE VIEW public.erpx_probe_view AS SELECT id, parent_a, parent_b FROM public.erpx_probe_child;
CREATE MATERIALIZED VIEW public.erpx_probe_matview AS SELECT id, parent_a FROM public.erpx_probe_view;
DO $$
DECLARE
    po oid;
    lo oid;
    co oid;
    eo oid;
    vo oid;
    mo oid;
    n integer;
BEGIN
    po := 'public.erpx_probe_parent'::regclass::oid;
    lo := 'public.erpx_probe_parent_default'::regclass::oid;
    co := 'public.erpx_probe_child'::regclass::oid;
    eo := 'public.erpx_probe_external'::regclass::oid;
    vo := 'public.erpx_probe_view'::regclass::oid;
    mo := 'public.erpx_probe_matview'::regclass::oid;
    SELECT count(*) INTO n
    FROM pg_catalog.pg_class AS c
    JOIN pg_catalog.pg_namespace AS ns ON ns.oid = c.relnamespace
    WHERE ns.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        AND c.relkind IN ('r', 'p', 'v', 'm');
    IF n <> 6 THEN
        RAISE EXCEPTION 'catalog_fixture: expected 6 probe relations, got %', n;
    END IF;
    IF (SELECT c.relkind FROM pg_catalog.pg_class AS c WHERE c.oid = po) <> 'p'
        OR (SELECT c.relkind FROM pg_catalog.pg_class AS c WHERE c.oid = lo) <> 'r'
        OR (SELECT c.relkind FROM pg_catalog.pg_class AS c WHERE c.oid = co) <> 'r'
        OR (SELECT c.relkind FROM pg_catalog.pg_class AS c WHERE c.oid = eo) <> 'r'
        OR (SELECT c.relkind FROM pg_catalog.pg_class AS c WHERE c.oid = vo) <> 'v'
        OR (SELECT c.relkind FROM pg_catalog.pg_class AS c WHERE c.oid = mo) <> 'm' THEN
        RAISE EXCEPTION 'catalog_fixture: probe relation kinds mismatch';
    END IF;
    IF NOT (SELECT c.relispartition FROM pg_catalog.pg_class AS c WHERE c.oid = lo)
        OR NOT EXISTS (
            SELECT 1 FROM pg_catalog.pg_inherits AS i
            WHERE i.inhrelid = lo AND i.inhparent = po
        ) THEN
        RAISE EXCEPTION 'catalog_fixture: probe partition leaf mismatch';
    END IF;
    SELECT count(*) INTO n
    FROM pg_catalog.pg_constraint AS k
    WHERE k.contype = 'f' AND k.conparentid = 0 AND k.conrelid IN (po, co, eo);
    IF n <> 2 THEN
        RAISE EXCEPTION 'catalog_fixture: expected 2 probe foreign keys, got %', n;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint AS k
        WHERE k.conname = 'erpx_probe_child_parent_fk' AND k.conparentid = 0 AND k.conrelid = co AND k.confrelid = po
    ) THEN
        RAISE EXCEPTION 'catalog_fixture: missing fk erpx_probe_child_parent_fk on erpx_probe_child -> erpx_probe_parent';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint AS k
        WHERE k.conname = 'erpx_probe_external_child_fk' AND k.conparentid = 0 AND k.conrelid = eo AND k.confrelid = co
    ) THEN
        RAISE EXCEPTION 'catalog_fixture: missing fk erpx_probe_external_child_fk on erpx_probe_external -> erpx_probe_child';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_constraint AS k
        JOIN pg_catalog.pg_constraint AS p ON p.oid = k.conparentid
        WHERE k.contype = 'f'
            AND k.conparentid <> 0
            AND k.conrelid = co
            AND k.confrelid = lo
            AND p.conname = 'erpx_probe_child_parent_fk'
            AND p.conparentid = 0
            AND p.conrelid = co
            AND p.confrelid = po
    ) THEN
        RAISE EXCEPTION 'catalog_fixture: missing generated fk clone for erpx_probe_child_parent_fk on erpx_probe_child -> erpx_probe_parent_default';
    END IF;
    SELECT count(*) INTO n
    FROM (
        SELECT DISTINCT rw.ev_class, d.refobjid
        FROM pg_catalog.pg_rewrite AS rw
        JOIN pg_catalog.pg_depend AS d
            ON d.objid = rw.oid
            AND d.classid = 'pg_rewrite'::regclass
            AND d.refclassid = 'pg_class'::regclass
        WHERE rw.rulename = '_RETURN'
            AND rw.ev_class IN (vo, mo)
            AND d.refobjid <> rw.ev_class
    ) AS e;
    IF n <> 2 THEN
        RAISE EXCEPTION 'catalog_fixture: expected 2 probe view edges, got %', n;
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_rewrite AS rw
        JOIN pg_catalog.pg_depend AS d
            ON d.objid = rw.oid
            AND d.classid = 'pg_rewrite'::regclass
            AND d.refclassid = 'pg_class'::regclass
        WHERE rw.rulename = '_RETURN' AND rw.ev_class = vo AND d.refobjid = co
    ) THEN
        RAISE EXCEPTION 'catalog_fixture: missing view edge erpx_probe_view -> erpx_probe_child';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_rewrite AS rw
        JOIN pg_catalog.pg_depend AS d
            ON d.objid = rw.oid
            AND d.classid = 'pg_rewrite'::regclass
            AND d.refclassid = 'pg_class'::regclass
        WHERE rw.rulename = '_RETURN' AND rw.ev_class = mo AND d.refobjid = vo
    ) THEN
        RAISE EXCEPTION 'catalog_fixture: missing view edge erpx_probe_matview -> erpx_probe_view';
    END IF;
END
$$;
\ir catalog.sql
ROLLBACK;
