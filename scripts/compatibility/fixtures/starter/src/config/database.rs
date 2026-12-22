use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);
    database.default = "sqlite".into();
    database
        .add_connection(
            "sqlite",
            ConnectionConfig::new("sqlite://database/testing.sqlite?mode=rwc").initialize(
                "PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000; PRAGMA synchronous = NORMAL;",
            ),
        )
        .apply_env(env);
    database
}
