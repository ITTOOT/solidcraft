# ittoot-db

SQL sources for the ITTOOT bridge: PostgreSQL, SQL Server and MySQL, listed and tabulated read-only. Native only.

The bridge lists the tables of a plant database and shows them as pages of text; it never writes to the database. Identifiers are quoted per engine, and a table is only read if it came from the server's own listing.

## Public API

- `Engine`: `Postgres`, `SqlServer` or `MySql`, with `default_port()` and `label()`.
- `DbConfig`: engine, host, port (the engine's default when unset), database, user, password, `windows_auth` and `encrypt` (SQL Server), timeout. `DbConfig::new(engine, host, database)` fills in the rest.
- `open(&DbConfig) -> Result<Box<dyn SqlSource>>`: signs in to the server.
- `SqlSource`: `server_version()`, `tables()` (a `Vec<TableInfo>`) and `read(table, limit, offset)` (a `Grid`).
- `TableInfo`: schema and name; `display()` gives `schema.name`.
- `Grid`: one page of a table, its column names and rows, every value as text.
- `quote_ident(engine, name)`: a name quoted so it cannot end the statement it sits in.

Errors are `ittoot_bridge::Error`.
