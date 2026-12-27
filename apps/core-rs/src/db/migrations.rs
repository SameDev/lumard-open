use rusqlite::Connection;

/// Uses the numbered SQL files in packages/database/drizzle/*.sql
/// (0000_initial.sql = migration id 1, 0001_project_files.sql =
/// migration id 2, ...). Embedded at compile time so the Rust core always ships
/// with the exact migrations it was built against.
struct Migration {
    id: i64,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        id: 1,
        sql: include_str!("../../../../packages/database/drizzle/0000_initial.sql"),
    },
    Migration {
        id: 2,
        sql: include_str!("../../../../packages/database/drizzle/0001_project_files.sql"),
    },
    Migration {
        id: 3,
        sql: include_str!("../../../../packages/database/drizzle/0002_workspace_records.sql"),
    },
    Migration {
        id: 4,
        sql: include_str!("../../../../packages/database/drizzle/0003_confirmation_actions.sql"),
    },
    Migration {
        id: 5,
        sql: include_str!("../../../../packages/database/drizzle/0004_task_sources.sql"),
    },
    Migration {
        id: 6,
        sql: include_str!("../../../../packages/database/drizzle/0005_message_attachments.sql"),
    },
    Migration {
        id: 7,
        sql: include_str!("../../../../packages/database/drizzle/0006_routine_schedule.sql"),
    },
    Migration {
        id: 8,
        sql: include_str!("../../../../packages/database/drizzle/0007_memories_fts.sql"),
    },
    Migration {
        id: 9,
        sql: include_str!("../../../../packages/database/drizzle/0008_session_summary.sql"),
    },
    Migration {
        id: 10,
        sql: include_str!("../../../../packages/database/drizzle/0009_routine_event_trigger.sql"),
    },
    Migration {
        id: 11,
        sql: include_str!("../../../../packages/database/drizzle/0010_memory_source_session.sql"),
    },
    Migration {
        id: 12,
        sql: include_str!("../../../../packages/database/drizzle/0011_reminders.sql"),
    },
    Migration {
        id: 13,
        sql: include_str!("../../../../packages/database/drizzle/0012_memory_provenance.sql"),
    },
    Migration {
        id: 14,
        sql: include_str!("../../../../packages/database/drizzle/0013_intent_samples.sql"),
    },
    Migration {
        id: 15,
        sql: include_str!("../../../../packages/database/drizzle/0014_intent_samples_heads.sql"),
    },
    Migration {
        id: 16,
        sql: include_str!("../../../../packages/database/drizzle/0015_project_repos.sql"),
    },
    Migration {
        id: 17,
        sql: include_str!("../../../../packages/database/drizzle/0016_project_group.sql"),
    },
    Migration {
        id: 18,
        sql: include_str!("../../../../packages/database/drizzle/0017_adaptive_memories.sql"),
    },
    Migration {
        id: 19,
        sql: include_str!("../../../../packages/database/drizzle/0018_focus_sessions.sql"),
    },
    Migration {
        id: 20,
        sql: include_str!("../../../../packages/database/drizzle/0019_routine_alerts.sql"),
    },
    Migration {
        id: 21,
        sql: include_str!("../../../../packages/database/drizzle/0020_intent_review.sql"),
    },
    Migration {
        id: 22,
        sql: include_str!("../../../../packages/database/drizzle/0021_notification_feedback.sql"),
    },
    Migration {
        id: 23,
        sql: include_str!("../../../../packages/database/drizzle/0022_message_feedback.sql"),
    },
    Migration {
        id: 24,
        sql: include_str!("../../../../packages/database/drizzle/0023_turn_traces.sql"),
    },
    Migration {
        id: 25,
        sql: include_str!("../../../../packages/database/drizzle/0024_knowledge_index.sql"),
    },
];

/// Applies each missing migration transactionally and records it in the
/// _lumard_migrations table.
pub fn run(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _lumard_migrations (id INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)",
    )?;

    for migration in MIGRATIONS {
        let already_applied: Option<i64> = conn
            .query_row(
                "SELECT id FROM _lumard_migrations WHERE id = ?1",
                [migration.id],
                |row| row.get(0),
            )
            .ok();
        if already_applied.is_some() {
            continue;
        }

        conn.execute_batch("BEGIN")?;
        let result = (|| -> rusqlite::Result<()> {
            conn.execute_batch(migration.sql)?;
            conn.execute(
                "INSERT INTO _lumard_migrations (id, applied_at) VALUES (?1, ?2)",
                rusqlite::params![migration.id, chrono::Utc::now().to_rfc3339()],
            )?;
            Ok(())
        })();

        match result {
            Ok(()) => conn.execute_batch("COMMIT")?,
            Err(err) => {
                conn.execute_batch("ROLLBACK")?;
                return Err(err);
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        run(&conn).unwrap();
        conn
    }

    #[test]
    fn embeds_every_sql_file_in_order() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/database/drizzle");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
            .collect();
        files.sort();

        assert_eq!(files.len(), MIGRATIONS.len());
        for (index, (file, migration)) in files.iter().zip(MIGRATIONS).enumerate() {
            assert_eq!(migration.id, index as i64 + 1);
            assert_eq!(std::fs::read_to_string(file).unwrap(), migration.sql);
        }
    }

    #[test]
    fn migrates_an_empty_database() {
        let conn = migrated();
        for table in [
            "sessions",
            "tasks",
            "memories",
            "routines",
            "reminders",
            "notification_feedback",
            "message_feedback",
        ] {
            let count: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "{table}");
        }
        let applied: i64 = conn
            .query_row("SELECT COUNT(*) FROM _lumard_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(applied, MIGRATIONS.len() as i64);
    }

    #[test]
    fn keeps_the_routine_schedule_columns() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO routines (id, name, prompt, daily_at, created_at, updated_at) VALUES ('r1', 'Briefing', 'Veja minha agenda', '08:00', 'now', 'now')",
            [],
        )
        .unwrap();
        let (enabled, daily_at): (bool, String) = conn
            .query_row(
                "SELECT enabled, daily_at FROM routines WHERE id = 'r1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(enabled);
        assert_eq!(daily_at, "08:00");
    }

    #[test]
    fn running_again_applies_nothing_new() {
        let conn = migrated();
        run(&conn).unwrap();
        let applied: i64 = conn
            .query_row("SELECT COUNT(*) FROM _lumard_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(applied, MIGRATIONS.len() as i64);
    }
}
