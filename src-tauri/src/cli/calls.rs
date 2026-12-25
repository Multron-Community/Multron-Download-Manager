use super::*;

const MOST_AT_ONCE: usize = 500;

pub(super) fn reachable() -> Option<Connection> {
    let conn = read_state()?;
    call(&conn, "GET", "/cli/ping", None).ok().map(|_| conn)
}

#[cfg(target_os = "linux")]
#[allow(dead_code)]
pub fn hand_over(args: &[String]) -> bool {
    read_state().is_some_and(|conn| {
        call(&conn, "POST", "/cli/start", Some(&json!({ "args": args }))).is_ok()
    })
}

pub(super) fn add_in_parts(conn: &Connection, body: &mut Value) -> R<Value> {
    let items = body["items"].take();
    let items = items.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut all = json!({ "added": [], "failed": [] });
    for part in items.chunks(MOST_AT_ONCE) {
        body["items"] = json!(part);
        let mut result = call(conn, "POST", "/cli/add", Some(body))?;
        for name in ["added", "failed"] {
            if let (Some(all), Value::Array(some)) = (all[name].as_array_mut(), result[name].take())
            {
                all.extend(some);
            }
        }
    }
    Ok(all)
}
