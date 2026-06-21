-- Convert all TIMESTAMP columns to TIMESTAMPTZ so the Rust models decode them as
-- DateTime<Utc> and emit offset-bearing RFC3339. Guarded + idempotent: each column is only
-- ALTERed if still `timestamp without time zone`; the stored naive value is treated as UTC
-- (no shift), and columns already `timestamptz` are left untouched.
DO $$
DECLARE r record;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('mcp_client','created_at'),
    ('mcp_client','updated_at'),
    ('mcp_dcr_attempt','attempted_at'),
    ('mcp_jwks_cache','fetched_at'),
    ('mcp_asm_cache','fetched_at'),
    ('mcp_session','created_at'),
    ('mcp_session','expires_at')
  ) AS t(tbl, col) LOOP
    IF (SELECT data_type FROM information_schema.columns
        WHERE table_name = r.tbl AND column_name = r.col) = 'timestamp without time zone' THEN
      EXECUTE format(
        'ALTER TABLE %I ALTER COLUMN %I TYPE timestamptz USING %I AT TIME ZONE ''UTC''',
        r.tbl, r.col, r.col);
    END IF;
  END LOOP;
END $$;
