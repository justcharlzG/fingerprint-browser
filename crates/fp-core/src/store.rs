use crate::models::*;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::Mutex;

pub struct Store {
    conn: Mutex<Connection>,
}

fn env_from_row(r: &Row) -> rusqlite::Result<Environment> {
    let custom_args: String = r.get("custom_args")?;
    Ok(Environment {
        id: r.get("id")?,
        name: r.get("name")?,
        group_name: r.get("group_name")?,
        note: r.get("note")?,
        kind: r.get("kind")?,
        browser_app_id: r.get("browser_app_id")?,
        user_data_dir: r.get("user_data_dir")?,
        custom_args: serde_json::from_str(&custom_args).unwrap_or_default(),
        startup_url: r.get("startup_url")?,
        proxy_node_id: r.get("proxy_node_id")?,
        seed: r.get("seed")?,
        screen_width: r.get("screen_width")?,
        screen_height: r.get("screen_height")?,
        timezone: r.get("timezone")?,
        language: r.get("language")?,
        exit_country: r.get("exit_country")?,
        created_at: r.get("created_at")?,
        last_launched_at: r.get("last_launched_at")?,
        running: false,
        dock_icon: r.get("dock_icon")?,
        dock_label: r.get("dock_label")?,
        dock_pinned: r.get::<_, Option<i64>>("dock_pinned")?.unwrap_or(0) != 0,
    })
}

fn app_from_row(r: &Row) -> rusqlite::Result<BrowserApp> {
    Ok(BrowserApp {
        id: r.get("id")?,
        name: r.get("name")?,
        app_path: r.get("app_path")?,
        executable_path: r.get("executable_path")?,
        kind: r.get("kind")?,
        version: r.get("version")?,
        sha256: r.get("sha256")?,
    })
}

fn pool_from_row(r: &Row) -> rusqlite::Result<ProxyPool> {
    Ok(ProxyPool {
        id: r.get("id")?,
        name: r.get("name")?,
        kind: r.get("kind")?,
        subscription_url: r.get("subscription_url")?,
        updated_at: r.get("updated_at")?,
    })
}

impl Store {
    pub fn open(data_dir: &Path) -> Result<Store, String> {
        std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        let conn = Connection::open(data_dir.join("app.db")).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS browser_apps(
               id TEXT PRIMARY KEY, name TEXT NOT NULL, app_path TEXT NOT NULL,
               executable_path TEXT NOT NULL, kind TEXT NOT NULL,
               version TEXT, sha256 TEXT);
             CREATE TABLE IF NOT EXISTS environments(
               id TEXT PRIMARY KEY, name TEXT NOT NULL, group_name TEXT NOT NULL DEFAULT '',
               note TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL,
               browser_app_id TEXT NOT NULL, user_data_dir TEXT NOT NULL,
               custom_args TEXT NOT NULL DEFAULT '[]', startup_url TEXT,
               proxy_node_id TEXT, seed INTEGER, screen_width INTEGER,
               screen_height INTEGER, timezone TEXT, language TEXT,
               exit_country TEXT, created_at INTEGER NOT NULL,
               last_launched_at INTEGER, dock_icon TEXT, dock_label TEXT,
               dock_pinned INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS proxy_pools(
               id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL,
               subscription_url TEXT, updated_at INTEGER);
             CREATE TABLE IF NOT EXISTS proxy_nodes(
               id TEXT PRIMARY KEY, pool_id TEXT NOT NULL, name TEXT NOT NULL,
               protocol TEXT NOT NULL, host TEXT NOT NULL, port INTEGER NOT NULL,
               username TEXT, country TEXT, last_exit_ip TEXT,
               last_latency_ms INTEGER, last_checked_at INTEGER,
               last_check_ok INTEGER);
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .map_err(|e| e.to_string())?;
        // Migrations for databases created before these columns existed;
        // "duplicate column" errors on fresh/current DBs are expected.
        for col in ["dock_icon", "dock_label"] {
            let _ = conn.execute(
                &format!("ALTER TABLE environments ADD COLUMN {col} TEXT"),
                [],
            );
        }
        let _ = conn.execute(
            "ALTER TABLE environments ADD COLUMN dock_pinned INTEGER NOT NULL DEFAULT 0",
            [],
        );
        Ok(Store {
            conn: Mutex::new(conn),
        })
    }

    // ---- settings kv ----
    pub fn get_kv(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }
    pub fn set_kv(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---- browser apps ----
    pub fn list_browser_apps(&self) -> Result<Vec<BrowserApp>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT * FROM browser_apps ORDER BY name")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], app_from_row)
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }
    pub fn get_browser_app(&self, id: &str) -> Result<Option<BrowserApp>, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT * FROM browser_apps WHERE id=?1",
            params![id],
            app_from_row,
        )
        .optional()
        .map_err(|e| e.to_string())
    }
    pub fn find_browser_app_by_path(&self, app_path: &str) -> Option<BrowserApp> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT * FROM browser_apps WHERE app_path=?1",
            params![app_path],
            app_from_row,
        )
        .optional()
        .ok()
        .flatten()
    }
    pub fn insert_browser_app(&self, a: &BrowserApp) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO browser_apps(id,name,app_path,executable_path,kind,version,sha256) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![a.id, a.name, a.app_path, a.executable_path, a.kind, a.version, a.sha256],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn upsert_browser_app(&self, a: &BrowserApp) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO browser_apps(id,name,app_path,executable_path,kind,version,sha256) VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(id) DO UPDATE SET name=?2, app_path=?3, executable_path=?4, kind=?5, version=?6, sha256=?7",
            params![a.id, a.name, a.app_path, a.executable_path, a.kind, a.version, a.sha256],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn update_browser_app_sha(&self, id: &str, sha: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE browser_apps SET sha256=?2 WHERE id=?1",
            params![id, sha],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn delete_browser_app(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let used: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM environments WHERE browser_app_id=?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if used > 0 {
            return Err(format!("该浏览器应用仍被 {used} 个环境使用，不能删除"));
        }
        conn.execute("DELETE FROM browser_apps WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---- environments ----
    pub fn list_environments(&self) -> Result<Vec<Environment>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT * FROM environments ORDER BY group_name, name")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], env_from_row)
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }
    pub fn get_environment(&self, id: &str) -> Result<Option<Environment>, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT * FROM environments WHERE id=?1",
            params![id],
            env_from_row,
        )
        .optional()
        .map_err(|e| e.to_string())
    }
    pub fn insert_environment(&self, e: &Environment) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO environments(id,name,group_name,note,kind,browser_app_id,user_data_dir,custom_args,startup_url,proxy_node_id,seed,screen_width,screen_height,timezone,language,exit_country,created_at,last_launched_at,dock_icon,dock_label,dock_pinned)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)",
            params![
                e.id, e.name, e.group_name, e.note, e.kind, e.browser_app_id, e.user_data_dir,
                serde_json::to_string(&e.custom_args).unwrap(), e.startup_url, e.proxy_node_id,
                e.seed, e.screen_width, e.screen_height, e.timezone, e.language,
                e.exit_country, e.created_at, e.last_launched_at, e.dock_icon, e.dock_label,
                e.dock_pinned as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn update_environment(&self, e: &Environment) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE environments SET name=?2,group_name=?3,note=?4,browser_app_id=?5,custom_args=?6,startup_url=?7,proxy_node_id=?8,dock_icon=?9,dock_label=?10,dock_pinned=?11 WHERE id=?1",
            params![
                e.id, e.name, e.group_name, e.note, e.browser_app_id,
                serde_json::to_string(&e.custom_args).unwrap(), e.startup_url, e.proxy_node_id,
                e.dock_icon, e.dock_label, e.dock_pinned as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn touch_launched(&self, id: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE environments SET last_launched_at=?2 WHERE id=?1",
            params![id, now_ms()],
        );
    }
    pub fn delete_environment(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM environments WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---- proxy pools / nodes ----
    pub fn list_proxy_pools(&self) -> Result<Vec<ProxyPool>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT * FROM proxy_pools ORDER BY name")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], pool_from_row)
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }
    pub fn get_proxy_pool(&self, id: &str) -> Result<Option<ProxyPool>, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT * FROM proxy_pools WHERE id=?1",
            params![id],
            pool_from_row,
        )
        .optional()
        .map_err(|e| e.to_string())
    }
    pub fn insert_proxy_pool(&self, p: &ProxyPool) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_pools(id,name,kind,subscription_url,updated_at) VALUES(?1,?2,?3,?4,?5)",
            params![p.id, p.name, p.kind, p.subscription_url, p.updated_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn touch_pool(&self, id: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE proxy_pools SET updated_at=?2 WHERE id=?1",
            params![id, now_ms()],
        );
    }
    pub fn delete_proxy_pool(&self, id: &str) -> Result<Vec<String>, String> {
        let node_ids = self
            .list_proxy_nodes(Some(id))?
            .into_iter()
            .map(|n| n.id)
            .collect::<Vec<_>>();
        let conn = self.conn.lock().unwrap();
        conn.execute("UPDATE environments SET proxy_node_id=NULL WHERE proxy_node_id IN (SELECT id FROM proxy_nodes WHERE pool_id=?1)", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM proxy_nodes WHERE pool_id=?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM proxy_pools WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(node_ids)
    }

    pub fn list_proxy_nodes(&self, pool_id: Option<&str>) -> Result<Vec<ProxyNode>, String> {
        let conn = self.conn.lock().unwrap();
        let sql = if pool_id.is_some() {
            "SELECT * FROM proxy_nodes WHERE pool_id=?1 ORDER BY name"
        } else {
            "SELECT * FROM proxy_nodes ORDER BY name"
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mapper = |r: &Row| -> rusqlite::Result<ProxyNode> {
            Ok(ProxyNode {
                id: r.get("id")?,
                pool_id: r.get("pool_id")?,
                name: r.get("name")?,
                protocol: r.get("protocol")?,
                host: r.get("host")?,
                port: r.get("port")?,
                username: r.get("username")?,
                country: r.get("country")?,
                last_exit_ip: r.get("last_exit_ip")?,
                last_latency_ms: r.get("last_latency_ms")?,
                last_checked_at: r.get("last_checked_at")?,
                last_check_ok: r.get::<_, Option<i64>>("last_check_ok")?.map(|v| v != 0),
                bound_env_ids: vec![],
            })
        };
        let mut nodes: Vec<ProxyNode> = match pool_id {
            Some(pid) => stmt
                .query_map(params![pid], mapper)
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect(),
            None => stmt
                .query_map([], mapper)
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect(),
        };
        drop(stmt);
        for n in &mut nodes {
            let mut s = conn
                .prepare("SELECT id FROM environments WHERE proxy_node_id=?1")
                .map_err(|e| e.to_string())?;
            n.bound_env_ids = s
                .query_map(params![n.id], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
        }
        Ok(nodes)
    }
    pub fn get_proxy_node(&self, id: &str) -> Result<Option<ProxyNode>, String> {
        Ok(self
            .list_proxy_nodes(None)?
            .into_iter()
            .find(|n| n.id == id))
    }
    pub fn insert_proxy_node(&self, n: &ProxyNode) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_nodes(id,pool_id,name,protocol,host,port,username,country,last_exit_ip,last_latency_ms,last_checked_at,last_check_ok)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                n.id, n.pool_id, n.name, n.protocol, n.host, n.port, n.username, n.country,
                n.last_exit_ip, n.last_latency_ms, n.last_checked_at,
                n.last_check_ok.map(|b| b as i64)
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn update_node_name_country(&self, id: &str, name: &str, country: Option<&str>) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE proxy_nodes SET name=?2, country=COALESCE(?3,country) WHERE id=?1",
            params![id, name, country],
        );
    }
    pub fn update_node_check(
        &self,
        id: &str,
        exit_ip: Option<&str>,
        country: Option<&str>,
        latency_ms: Option<i64>,
        ok: bool,
    ) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE proxy_nodes SET last_exit_ip=?2, country=COALESCE(?3,country), last_latency_ms=?4, last_checked_at=?5, last_check_ok=?6 WHERE id=?1",
            params![id, exit_ip, country, latency_ms, now_ms(), ok as i64],
        );
    }
    pub fn delete_proxy_node(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE environments SET proxy_node_id=NULL WHERE proxy_node_id=?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM proxy_nodes WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}
