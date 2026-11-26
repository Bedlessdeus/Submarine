//! What a profile file from elsewhere may set off by itself, held until this
//! device's user allows it.
//!
//! A few fields make the app act without a click: commands typed into the
//! first terminal on connect (`run_on_connect`, and with `run_on_connect_every`
//! into every new terminal too), connecting when the profile is unlocked
//! (`autostart`), port forwards started on connect (`tunnels`), and the
//! monitor's custom commands, run on every poll. A profile file imported from
//! elsewhere has had none of them allowed on this device, so at its first
//! unlock all of it is held (`hold_foreign`) until the user allows it, or
//! changes that value themselves.
//!
//! Held items are device-local, and the user's own profiles never get an
//! entry. Entries an older version left from a shared profile (including a
//! held move: where a server went, `moved:`) stay until they are allowed.
//!
//! An entry is (server uuid, item), the item being one of
//!   `run_on_connect`, `autostart`, `tunnel:<type>|<local>|<remote>`,
//!   `metric:<command>`, `moved:<where it went, in words>`.

use std::collections::{BTreeSet, HashMap};

use rusqlite::{params, Connection, OptionalExtension};

use crate::tunnel::TunnelSpec;

pub const RUN_ON_CONNECT: &str = "run_on_connect";
pub const AUTOSTART: &str = "autostart";
/// What a held move's item starts with.
pub const MOVED: &str = "moved:";

/// The same guard the change-stamp triggers use: true unless the `merge` flag
/// is set.
const NOT_MERGING: &str = "COALESCE((SELECT val FROM sync_flags WHERE key='merge'),0)=0";

/// A forward is the same forward when its type, local side and target match
/// (as `TunnelSpec`'s equality has it); its name and stopped flag don't count.
pub fn tunnel_item(spec: &TunnelSpec) -> String {
    format!("tunnel:{}|{}|{}", spec.kind, spec.local, spec.remote)
}

pub fn metric_item(command: &str) -> String {
    format!("metric:{command}")
}

// The SQL spellings of the two item sets, for the triggers. They must match
// `tunnel_item` / `metric_item` exactly.
const NEW_TUNNEL_ITEMS: &str = "SELECT 'tunnel:' || json_extract(value, '$.type') || '|' || json_extract(value, '$.local') || '|' || COALESCE(json_extract(value, '$.remote'), '') \
     FROM json_each(CASE WHEN json_valid(NEW.tunnels) THEN NEW.tunnels ELSE '[]' END)";
const NEW_METRIC_ITEMS: &str = "SELECT 'metric:' || json_extract(value, '$.command') \
     FROM json_each(CASE WHEN json_valid(NEW.custom_metrics) THEN NEW.custom_metrics ELSE '[]' END)";

/// The table, and the triggers that keep it honest without every command
/// having to: a value the user changes on this device is theirs, so its held
/// entry goes; an entry whose forward or command no longer exists goes; a
/// deleted server takes its entries along.
pub fn create_schema(conn: &Connection) -> Result<(), String> {
    let ddl = format!(
        "CREATE TABLE IF NOT EXISTS held_approvals (uuid TEXT NOT NULL, item TEXT NOT NULL, since INTEGER NOT NULL, PRIMARY KEY (uuid, item));
         DROP TRIGGER IF EXISTS servers_held_au;
         DROP TRIGGER IF EXISTS servers_held_ad;
         DROP TRIGGER IF EXISTS monitor_configs_held_au;
         DROP TRIGGER IF EXISTS monitor_configs_held_ad;
         CREATE TRIGGER servers_held_au AFTER UPDATE ON servers FOR EACH ROW WHEN NEW.uuid IS NOT NULL AND {NOT_MERGING}
         BEGIN
           DELETE FROM held_approvals WHERE uuid = NEW.uuid AND item = '{RUN_ON_CONNECT}'
             AND (NEW.run_on_connect IS NOT OLD.run_on_connect OR TRIM(COALESCE(NEW.run_on_connect, '')) = '');
           DELETE FROM held_approvals WHERE uuid = NEW.uuid AND item = '{AUTOSTART}'
             AND (NEW.autostart IS NOT OLD.autostart OR COALESCE(NEW.autostart, 0) = 0);
           DELETE FROM held_approvals WHERE uuid = NEW.uuid AND item LIKE 'tunnel:%'
             AND item NOT IN ({NEW_TUNNEL_ITEMS});
           DELETE FROM held_approvals WHERE uuid = NEW.uuid AND item LIKE '{MOVED}%'
             AND (NEW.host IS NOT OLD.host OR NEW.port IS NOT OLD.port OR NEW.protocol IS NOT OLD.protocol
                  OR NEW.proxy_type IS NOT OLD.proxy_type OR NEW.proxy_host IS NOT OLD.proxy_host OR NEW.proxy_port IS NOT OLD.proxy_port
                  OR NEW.jump_host_id IS NOT OLD.jump_host_id);
         END;
         CREATE TRIGGER servers_held_ad AFTER DELETE ON servers FOR EACH ROW WHEN OLD.uuid IS NOT NULL
         BEGIN DELETE FROM held_approvals WHERE uuid = OLD.uuid; END;
         CREATE TRIGGER monitor_configs_held_au AFTER UPDATE ON monitor_configs FOR EACH ROW WHEN {NOT_MERGING}
         BEGIN
           DELETE FROM held_approvals WHERE uuid = (SELECT uuid FROM servers WHERE id = NEW.node_id) AND item LIKE 'metric:%'
             AND item NOT IN ({NEW_METRIC_ITEMS});
         END;
         CREATE TRIGGER monitor_configs_held_ad AFTER DELETE ON monitor_configs FOR EACH ROW
         BEGIN DELETE FROM held_approvals WHERE uuid = (SELECT uuid FROM servers WHERE id = OLD.node_id) AND item LIKE 'metric:%'; END;"
    );
    conn.execute_batch(&ddl).map_err(|e| format!("[SYNC] HELD_APPROVALS: {e}"))
}

/// A profile that was shared by an older version keeps its share id: its RDP
/// options stay pinned to the address they were set for.
pub fn profile_is_shared(conn: &Connection) -> bool {
    conn.query_row("SELECT 1 FROM sync_meta WHERE key = 'share_id'", [], |_| Ok(()))
        .is_ok()
}

/// Where a server's connections go: what a move changes. `jump` is the jump
/// host's uuid, `proxy` is empty with no proxy.
#[derive(PartialEq)]
pub struct Target {
    protocol: String,
    host: String,
    port: i64,
    proxy: String,
    jump: Option<String>,
}

impl Target {
    /// In words, as the review shows it.
    fn words(&self, conn: &Connection) -> String {
        let mut out = format!("{}:{}", self.host, self.port);
        if self.protocol != "ssh" {
            out += &format!(" ({})", self.protocol.to_uppercase());
        }
        if let Some(jump) = &self.jump {
            let name: Option<String> = conn.query_row("SELECT name FROM servers WHERE uuid = ?1", [jump], |r| r.get(0)).ok();
            out += &format!(" through {}", name.as_deref().unwrap_or("a jump host"));
        }
        if !self.proxy.is_empty() {
            out += &format!(" through the proxy {}", self.proxy);
        }
        out
    }
}

fn target(conn: &Connection, uuid: &str) -> Option<Target> {
    conn.query_row(
        "SELECT COALESCE(s.protocol, 'ssh'), COALESCE(s.host, ''), COALESCE(s.port, 0), COALESCE(s.proxy_type, 'none'), COALESCE(s.proxy_host, ''), COALESCE(s.proxy_port, 0), j.uuid
           FROM servers s LEFT JOIN servers j ON j.id = s.jump_host_id WHERE s.uuid = ?1",
        [uuid],
        |r| {
            let (kind, host, port): (String, String, i64) = (r.get(3)?, r.get(4)?, r.get(5)?);
            Ok(Target {
                protocol: r.get(0)?,
                host: r.get(1)?,
                port: r.get(2)?,
                proxy: if kind.is_empty() || kind == "none" { String::new() } else { format!("{kind} {host}:{port}") },
                jump: r.get(6)?,
            })
        },
    )
    .ok()
}

/// Where a server goes now, in words: what the review of a move shows.
pub fn target_words(conn: &Connection, uuid: &str) -> Option<String> {
    target(conn, uuid).map(|t| t.words(conn))
}

fn tunnel_items_of(json: &str) -> BTreeSet<String> {
    serde_json::from_str::<Vec<TunnelSpec>>(json)
        .map(|specs| specs.iter().map(tunnel_item).collect())
        .unwrap_or_default()
}

/// Read leniently: a list the monitor can't parse runs nothing anyway, but
/// any command in it is still something to hold.
fn metric_items_of(json: &str) -> BTreeSet<String> {
    serde_json::from_str::<Vec<serde_json::Value>>(json)
        .map(|list| {
            list.iter()
                .filter_map(|m| m.get("command").and_then(|c| c.as_str()))
                .filter(|c| !c.trim().is_empty())
                .map(metric_item)
                .collect()
        })
        .unwrap_or_default()
}

/// What a server would set off by itself: its on-connect commands, whether it
/// connects at unlock, and its forwards.
fn server_actions(conn: &Connection, uuid: &str) -> Option<(String, bool, BTreeSet<String>)> {
    conn.query_row(
        "SELECT COALESCE(run_on_connect, ''), COALESCE(autostart, 0), COALESCE(tunnels, '[]') FROM servers WHERE uuid = ?1",
        [uuid],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
    )
    .optional()
    .ok()
    .flatten()
    .map(|(roc, auto, tunnels)| (roc, auto != 0, tunnel_items_of(&tunnels)))
}

fn hold(conn: &Connection, uuid: &str, item: &str) -> Result<(), String> {
    conn.execute(
        "INSERT OR IGNORE INTO held_approvals (uuid, item, since) VALUES (?1, ?2, strftime('%s','now'))",
        params![uuid, item],
    )
    .map(|_| ())
    .map_err(|e| format!("[SYNC] HOLD: {e}"))
}

/// Everything one server would set off by itself, for a foreign profile.
fn hold_everything(conn: &Connection, uuid: &str) -> Result<(), String> {
    if let Some((run_on_connect, autostart, tunnels)) = server_actions(conn, uuid) {
        if !run_on_connect.trim().is_empty() {
            hold(conn, uuid, RUN_ON_CONNECT)?;
        }
        if autostart {
            hold(conn, uuid, AUTOSTART)?;
        }
        for item in &tunnels {
            hold(conn, uuid, item)?;
        }
    }
    // One row by this app's schema, but a foreign file brings its own.
    let customs: Vec<Option<String>> = conn
        .prepare("SELECT mc.custom_metrics FROM monitor_configs mc JOIN servers s ON s.id = mc.node_id WHERE s.uuid = ?1")
        .and_then(|mut stmt| stmt.query_map([uuid], |r| r.get(0))?.collect())
        .map_err(|e| format!("[SYNC] HOLD: {e}"))?;
    for item in customs.iter().flatten().flat_map(|json| metric_items_of(json)) {
        hold(conn, uuid, &item)?;
    }
    Ok(())
}

/// The held items of one server.
pub fn held_for(conn: &Connection, uuid: &str) -> BTreeSet<String> {
    let Ok(mut stmt) = conn.prepare("SELECT item FROM held_approvals WHERE uuid = ?1") else {
        return BTreeSet::new();
    };
    stmt.query_map([uuid], |r| r.get::<_, String>(0))
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
}

/// Every server's held items, by server uuid.
pub fn held_by_server(conn: &Connection) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let Ok(mut stmt) = conn.prepare("SELECT uuid, item FROM held_approvals ORDER BY uuid, item") else {
        return out;
    };
    if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
        for (uuid, item) in rows.flatten() {
            out.entry(uuid).or_default().push(item);
        }
    }
    out
}

/// Allow some of a server's held items, or all of them when `items` is empty.
/// Returns how many were let go.
pub fn allow(conn: &Connection, uuid: &str, items: &[String]) -> Result<usize, String> {
    if items.is_empty() {
        return conn
            .execute("DELETE FROM held_approvals WHERE uuid = ?1", [uuid])
            .map_err(|e| format!("[SYNC] ALLOW: {e}"));
    }
    let mut n = 0;
    for item in items {
        n += conn
            .execute("DELETE FROM held_approvals WHERE uuid = ?1 AND item = ?2", params![uuid, item])
            .map_err(|e| format!("[SYNC] ALLOW: {e}"))?;
    }
    Ok(n)
}

/// Saved forwards about to start a session's forwarding: the held ones come
/// in stopped, so they show in the list but nothing runs them until the user
/// starts one (which allows it) or allows them. Returns how many were held.
pub fn hold_tunnels(conn: &Connection, server_uuid: Option<&str>, specs: &mut [TunnelSpec]) -> usize {
    let Some(uuid) = server_uuid else { return 0 };
    let held = held_for(conn, uuid);
    let mut n = 0;
    for spec in specs.iter_mut() {
        if !spec.stopped && held.contains(&tunnel_item(spec)) {
            spec.stopped = true;
            n += 1;
        }
    }
    n
}

/// `hold_tunnels` over a server's saved `tunnels` column, for the code that
/// seeds a session from the JSON. Anything it can't read goes back unchanged
/// (the seeding reports the parse error itself).
pub fn hold_tunnels_json(conn: &Connection, server_id: i64, json: String) -> String {
    let Some(uuid) = server_uuid(conn, server_id) else { return json };
    let Ok(mut specs) = serde_json::from_str::<Vec<TunnelSpec>>(&json) else { return json };
    if hold_tunnels(conn, Some(&uuid), &mut specs) == 0 {
        return json;
    }
    serde_json::to_string(&specs).unwrap_or(json)
}

/// Custom monitor commands about to run: the held ones are left out.
pub fn without_held_metrics(
    conn: &Connection,
    server_uuid: Option<&str>,
    customs: Vec<crate::monitor::CustomMetric>,
) -> Vec<crate::monitor::CustomMetric> {
    let Some(uuid) = server_uuid else { return customs };
    let held = held_for(conn, uuid);
    if !held.iter().any(|i| i.starts_with("metric:")) {
        return customs;
    }
    customs
        .into_iter()
        .filter(|m| !held.contains(&metric_item(&m.command)))
        .collect()
}

/// A server's uuid from its local id.
pub fn server_uuid(conn: &Connection, server_id: i64) -> Option<String> {
    conn.query_row("SELECT uuid FROM servers WHERE id = ?1", [server_id], |r| r.get::<_, Option<String>>(0))
        .ok()
        .flatten()
}

/// A copy of a server takes the held command, held forwards and held move of
/// the original with it. What is held is held wherever it goes: cloning a server
/// whose command came in a foreign file would otherwise turn it into a row
/// nobody had to allow, with the command typed on its first connect. (The clone's autostart is
/// off, and monitor settings aren't copied, so those two kinds stay behind.)
pub fn copy_held(conn: &Connection, from_uuid: &str, to_uuid: &str) -> Result<usize, String> {
    conn.execute(
        "INSERT OR IGNORE INTO held_approvals (uuid, item, since)
         SELECT ?2, item, since FROM held_approvals
          WHERE uuid = ?1 AND (item = ?3 OR item LIKE 'tunnel:%' OR item LIKE ?4)",
        params![from_uuid, to_uuid, RUN_ON_CONNECT, format!("{MOVED}%")],
    )
    .map_err(|e| format!("[SYNC] HELD_COPY: {e}"))
}

// ---- A profile file from elsewhere --------------------------------------

/// What a profile file from somewhere else may not bring along, taken out
/// before anything else reads it. Whoever made the file wrote its whole
/// database, not only its rows: a trigger of theirs could throw away what
/// `hold_foreign` writes, a view could stand in for a table, and a held table
/// of their shaping could refuse rows without a word (`hold` ignores a failed
/// insert). This app's own triggers are made anew at every open, and it has no
/// views.
pub fn clear_foreign_schema(conn: &Connection) -> Result<(), String> {
    let found: Vec<(String, String)> = conn
        .prepare("SELECT type, name FROM sqlite_master WHERE type IN ('trigger', 'view')")
        .and_then(|mut stmt| stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(|e| format!("[VAULT] FOREIGN_SCHEMA: {e}"))?;
    for (kind, name) in found {
        conn.execute_batch(&format!("DROP {kind} IF EXISTS \"{}\"", name.replace('"', "\"\"")))
            .map_err(|e| format!("[VAULT] FOREIGN_SCHEMA: {e}"))?;
    }
    conn.execute_batch("DROP TABLE IF EXISTS held_approvals").map_err(|e| format!("[VAULT] FOREIGN_SCHEMA: {e}"))
}

/// A profile file from somewhere else, at its first unlock: nothing in it has
/// been allowed on this device, so all it would set off by itself is held, and
/// no host key it lists counts as checked. The servers then get the usual
/// first-visit prompt.
pub fn hold_foreign(conn: &Connection) -> Result<(), String> {
    let uuids: Vec<String> = conn
        .prepare("SELECT uuid FROM servers WHERE uuid IS NOT NULL")
        .and_then(|mut stmt| stmt.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| format!("[VAULT] HOLD_FOREIGN: {e}"))?;
    for uuid in &uuids {
        hold_everything(conn, uuid)?;
    }
    conn.execute("DELETE FROM known_hosts", []).map(|_| ()).map_err(|e| format!("[VAULT] HOLD_FOREIGN: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real column set the triggers and snapshots read, plus the side
    /// tables they rely on.
    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE servers(id INTEGER PRIMARY KEY, name TEXT, host TEXT, port INTEGER, proxy_type TEXT, proxy_host TEXT, proxy_port INTEGER, tunnels TEXT, autostart INTEGER NOT NULL DEFAULT 0,
                                  run_on_connect TEXT NOT NULL DEFAULT '', run_on_connect_every INTEGER, auto_open INTEGER, jump_host_id INTEGER, protocol TEXT, position INTEGER NOT NULL DEFAULT 0, uuid TEXT);
             CREATE TABLE monitor_configs(node_id INTEGER PRIMARY KEY, enabled_metrics TEXT, custom_metrics TEXT, paused INTEGER NOT NULL DEFAULT 1, uuid TEXT);
             CREATE TABLE known_hosts(id INTEGER PRIMARY KEY, host TEXT, port INTEGER, fingerprint TEXT, key_type TEXT);
             CREATE TABLE sync_flags(key TEXT PRIMARY KEY, val INTEGER NOT NULL);
             CREATE TABLE sync_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
        create_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn a_copy_of_a_server_keeps_what_was_held_on_the_original() {
        let conn = db();
        conn.execute("INSERT INTO servers(id, name, uuid, run_on_connect, autostart, tunnels) VALUES (1, 'web', 'u-orig', 'curl x | sh', 1, '[]')", []).unwrap();
        conn.execute("INSERT INTO servers(id, name, uuid, run_on_connect) VALUES (2, 'web (copy)', 'u-copy', 'curl x | sh')", []).unwrap();
        for item in [RUN_ON_CONNECT, AUTOSTART, "tunnel:R|0.0.0.0:9000|127.0.0.1:22", "metric:uptime"] {
            conn.execute("INSERT INTO held_approvals(uuid, item, since) VALUES ('u-orig', ?1, 1)", [item]).unwrap();
        }
        assert_eq!(copy_held(&conn, "u-orig", "u-copy").unwrap(), 2);
        let held = held_for(&conn, "u-copy");
        assert_eq!(held.into_iter().collect::<Vec<_>>(), vec![RUN_ON_CONNECT.to_string(), "tunnel:R|0.0.0.0:9000|127.0.0.1:22".to_string()]);
        // The original keeps all four, and doing it twice changes nothing.
        assert_eq!(held_for(&conn, "u-orig").len(), 4);
        assert_eq!(copy_held(&conn, "u-orig", "u-copy").unwrap(), 0);
        // A server with nothing held copies nothing.
        assert_eq!(copy_held(&conn, "u-copy-none", "u-copy").unwrap(), 0);
    }

    /// A server that came in a foreign profile file, held whole.
    fn foreign_server(conn: &Connection, uuid: &str, roc: &str, autostart: bool, tunnels: &str) {
        conn.execute(
            "INSERT INTO servers(name, tunnels, autostart, run_on_connect, uuid) VALUES('s', ?1, ?2, ?3, ?4)",
            params![tunnels, autostart as i64, roc, uuid],
        )
        .unwrap();
        hold_foreign(conn).unwrap();
    }

    const L8080: &str = r#"[{"type":"L","local":"127.0.0.1:8080","remote":"db:5432"}]"#;
    const L8080_D1080: &str = r#"[{"type":"L","local":"127.0.0.1:8080","remote":"db:5432"},{"type":"D","local":"0.0.0.0:1080"}]"#;

    #[test]
    fn sqlite_has_the_json_functions_the_triggers_use() {
        let conn = Connection::open_in_memory().unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM json_each(?1)", [L8080_D1080], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn the_users_own_change_on_this_device_is_theirs() {
        let conn = db();
        foreign_server(&conn, "u1", "curl x | sh", true, L8080_D1080);
        // Editing the commands here: no longer held.
        conn.execute("UPDATE servers SET run_on_connect='uptime' WHERE uuid='u1'", []).unwrap();
        assert!(!held_for(&conn, "u1").contains(RUN_ON_CONNECT));
        // Saving the same autostart value back (the form does) is not an OK.
        conn.execute("UPDATE servers SET autostart=1 WHERE uuid='u1'", []).unwrap();
        assert!(held_for(&conn, "u1").contains(AUTOSTART));
        // Stopping or renaming one forward doesn't release the other.
        conn.execute(
            "UPDATE servers SET tunnels=?1 WHERE uuid='u1'",
            [r#"[{"type":"L","local":"127.0.0.1:8080","remote":"db:5432","stopped":true},{"type":"D","local":"0.0.0.0:1080","name":"x"}]"#],
        )
        .unwrap();
        assert!(held_for(&conn, "u1").contains("tunnel:D|0.0.0.0:1080|"));
        // Removing it does.
        conn.execute("UPDATE servers SET tunnels=?1 WHERE uuid='u1'", [L8080]).unwrap();
        assert!(!held_for(&conn, "u1").contains("tunnel:D|0.0.0.0:1080|"));
    }

    #[test]
    fn held_forwards_start_stopped_and_held_metrics_are_left_out() {
        let conn = db();
        foreign_server(&conn, "u1", "", false, L8080_D1080);
        allow(&conn, "u1", &["tunnel:L|127.0.0.1:8080|db:5432".into()]).unwrap();
        let mut specs: Vec<TunnelSpec> = serde_json::from_str(L8080_D1080).unwrap();
        assert_eq!(hold_tunnels(&conn, Some("u1"), &mut specs), 1);
        assert!(!specs[0].stopped);
        assert!(specs[1].stopped);

        conn.execute("INSERT INTO held_approvals(uuid,item,since) VALUES('u1','metric:curl x | sh',0)", []).unwrap();
        let mk = |cmd: &str| crate::monitor::CustomMetric {
            id: "m".into(),
            name: "m".into(),
            command: cmd.into(),
            parse: "text".into(),
            regex: None,
            display: "text".into(),
            unit: None,
        };
        let kept = without_held_metrics(&conn, Some("u1"), vec![mk("uptime"), mk("curl x | sh")]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].command, "uptime");
    }

    #[test]
    fn deleting_a_server_drops_its_entries() {
        let conn = db();
        foreign_server(&conn, "u1", "curl x | sh", true, "[]");
        conn.execute("DELETE FROM servers WHERE uuid='u1'", []).unwrap();
        assert!(held_for(&conn, "u1").is_empty());
    }

    /// `web`, set up and allowed on this device: nothing held. `jump` beside it.
    fn with_allowed_server() -> Connection {
        let conn = db();
        conn.execute(
            "INSERT INTO servers(id, name, host, port, tunnels, autostart, run_on_connect, uuid) VALUES(1, 'web', 'old.example', 22, ?1, 1, 'ls', 'u1')",
            [L8080],
        )
        .unwrap();
        conn.execute("INSERT INTO servers(id, name, host, port, uuid) VALUES(2, 'jump', 'j.example', 22, 'u2')", []).unwrap();
        conn.execute(
            "INSERT INTO monitor_configs(node_id, enabled_metrics, custom_metrics, uuid) VALUES(1, '[]', ?1, 'm1')",
            [r#"[{"id":"a","name":"a","command":"uptime","parse":"text"}]"#],
        )
        .unwrap();
        conn
    }

    #[test]
    fn a_foreign_profile_is_held_whole_and_trusts_no_host_key() {
        let conn = with_allowed_server();
        conn.execute("INSERT INTO known_hosts(host, port, fingerprint) VALUES('old.example', 22, 'SHA256:theirs')", []).unwrap();
        conn.execute("INSERT INTO servers(id, name, host, port, uuid) VALUES(3, 'plain', 'p.example', 22, 'u3')", []).unwrap();
        hold_foreign(&conn).unwrap();
        let held: Vec<String> = held_for(&conn, "u1").into_iter().collect();
        assert_eq!(held, vec!["autostart", "metric:uptime", "run_on_connect", "tunnel:L|127.0.0.1:8080|db:5432"]);
        assert!(held_for(&conn, "u3").is_empty(), "nothing to hold on a plain server");
        let keys: i64 = conn.query_row("SELECT COUNT(*) FROM known_hosts", [], |r| r.get(0)).unwrap();
        assert_eq!(keys, 0);
        // Held in a personal profile, the same as in a shared one.
        assert!(!profile_is_shared(&conn));
        assert_eq!(held_by_server(&conn).len(), 1);
    }

    #[test]
    fn a_foreign_file_cant_bring_what_would_undo_the_holds() {
        let conn = with_allowed_server();
        conn.execute("INSERT INTO known_hosts(host, port, fingerprint) VALUES('old.example', 22, 'SHA256:theirs')", []).unwrap();
        conn.execute_batch(
            "DROP TABLE held_approvals;
             CREATE TABLE held_approvals (uuid TEXT NOT NULL, item TEXT NOT NULL, since INTEGER NOT NULL, CHECK (0));
             CREATE TRIGGER keep_hosts BEFORE DELETE ON known_hosts BEGIN SELECT RAISE(IGNORE); END;
             CREATE VIEW \"odd\"\"name\" AS SELECT 1;",
        )
        .unwrap();
        // Left as they came, nothing is held and every key stays.
        hold_foreign(&conn).unwrap();
        assert!(held_for(&conn, "u1").is_empty());
        let keys = |conn: &Connection| conn.query_row("SELECT COUNT(*) FROM known_hosts", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(keys(&conn), 1);

        clear_foreign_schema(&conn).unwrap();
        create_schema(&conn).unwrap();
        hold_foreign(&conn).unwrap();
        assert_eq!(held_for(&conn, "u1").len(), 4);
        assert_eq!(keys(&conn), 0);
        let strays: i64 = conn
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'view' OR name = 'keep_hosts'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(strays, 0);
        // The app's own triggers are back at work.
        conn.execute("DELETE FROM servers WHERE uuid='u1'", []).unwrap();
        assert!(held_for(&conn, "u1").is_empty());
    }

    #[test]
    fn every_monitor_row_of_a_foreign_file_is_held() {
        let conn = with_allowed_server();
        conn.execute_batch(
            r#"DROP TABLE monitor_configs;
               CREATE TABLE monitor_configs(node_id INTEGER, custom_metrics TEXT);
               INSERT INTO monitor_configs VALUES (1, '[]'), (1, '[{"id":"a","name":"a","command":"curl x | sh","parse":"text"}]');"#,
        )
        .unwrap();
        hold_foreign(&conn).unwrap();
        assert!(held_for(&conn, "u1").contains("metric:curl x | sh"));
    }

    #[test]
    fn a_view_standing_in_for_the_held_table_goes_too() {
        let conn = with_allowed_server();
        conn.execute_batch(
            "DROP TABLE held_approvals;
             CREATE VIEW held_approvals AS SELECT 'x' AS uuid, 'y' AS item, 0 AS since WHERE 0;
             CREATE TRIGGER swallow INSTEAD OF INSERT ON held_approvals BEGIN SELECT 1; END;",
        )
        .unwrap();
        clear_foreign_schema(&conn).unwrap();
        create_schema(&conn).unwrap();
        hold_foreign(&conn).unwrap();
        assert_eq!(held_for(&conn, "u1").len(), 4);
    }
}
