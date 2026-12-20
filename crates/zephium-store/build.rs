// Build the two common product references with the same bundled SQLite.
// The target still checks every schema object, including implicit indexes.
#[path = "src/product_schema.rs"]
mod product_schema;
use product_schema::{BASE, EMPTY_PROFILE, LATEST, PRODUCT_STEPS, RETIRE};
use rusqlite::Connection;
use std::{env, fs, path::PathBuf};

fn reference(db: &Connection, file: &str, version: i64) -> rusqlite::Result<()> {
    let actual: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    assert_eq!(actual, version);
    let mut statement = db.prepare(
        "SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name, tbl_name",
    )?;
    let rows = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join(file), format!("&{rows:?}")).unwrap();
    Ok(())
}

fn main() -> rusqlite::Result<()> {
    let mut db = Connection::open_in_memory()?;
    let tx = db.transaction()?;
    tx.execute_batch(EMPTY_PROFILE)?;
    tx.execute_batch(BASE)?;
    tx.execute_batch(RETIRE)?;
    tx.pragma_update(None, "user_version", 56)?;
    reference(&tx, "base.rs", 56)?;
    for (_, sql) in PRODUCT_STEPS {
        tx.execute_batch(sql)?;
    }
    reference(&tx, "current.rs", LATEST)
}
