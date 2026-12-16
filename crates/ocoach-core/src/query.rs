//! osu!-style search queries: `stars>5 ar>=9 bpm<200 tag=streams camellia`.
//!
//! Parsed into a parameterised SQL `WHERE` clause; values never end up in
//! the SQL text. Errors carry byte spans so the UI can underline them.

use crate::contract::QueryError;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Text(String),
}

#[derive(Clone, Debug, Default)]
pub struct Compiled {
    pub where_sql: String,
    pub params: Vec<Value>,
    pub errors: Vec<QueryError>,
}

const NUMERIC: &[(&str, &str)] = &[
    ("stars", "b.stars"),
    ("star", "b.stars"),
    ("sr", "b.stars"),
    ("ar", "b.ar"),
    ("cs", "b.cs"),
    ("od", "b.od"),
    ("hp", "b.hp"),
    ("bpm", "b.bpm"),
    ("length", "b.length_ms / 1000.0"),
    ("len", "b.length_ms / 1000.0"),
    ("objects", "b.object_count"),
    ("plays", "(SELECT COUNT(*) FROM score s WHERE s.beatmap_md5 = b.md5)"),
    ("acc", "(SELECT MAX(s.accuracy) FROM score s WHERE s.beatmap_md5 = b.md5)"),
    // days since you last played the map (never played = very large)
    (
        "days",
        "((strftime('%s', 'now') * 1000.0 - COALESCE((SELECT MAX(s.played_at) FROM score s WHERE s.beatmap_md5 = b.md5), 0)) / 86400000.0)",
    ),
];

fn op_sql(op: &str) -> Option<&'static str> {
    Some(match op {
        ">" => ">",
        ">=" => ">=",
        "<" => "<",
        "<=" => "<=",
        "=" | "==" | ":" => "=",
        "!=" => "!=",
        _ => return None,
    })
}

/// Splits on whitespace, keeping quoted phrases together. Returns (start, end, token).
fn tokens(s: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let start = i;
        let mut tok = String::new();
        let mut quoted = false;
        while i < b.len() && (quoted || !b[i].is_ascii_whitespace()) {
            let ch = s[i..].chars().next().unwrap();
            if ch == '"' {
                quoted = !quoted;
            } else {
                tok.push(ch);
            }
            i += ch.len_utf8();
        }
        out.push((start, i, tok));
    }
    out
}

fn split_op(tok: &str) -> Option<(&str, &str, &str)> {
    for op in [">=", "<=", "!=", "==", ">", "<", "=", ":"] {
        if let Some(pos) = tok.find(op) {
            if pos == 0 {
                return None;
            }
            return Some((&tok[..pos], op, &tok[pos + op.len()..]));
        }
    }
    None
}

pub fn compile(text: &str) -> Compiled {
    let mut c = Compiled::default();
    let mut clauses: Vec<String> = Vec::new();
    for (start, end, tok) in tokens(text) {
        let err = |msg: String| QueryError { message: msg, start: start as u32, end: end as u32 };
        match split_op(&tok) {
            Some((key, op, val)) => {
                let key_l = key.to_ascii_lowercase();
                if let Some(&(_, col)) = NUMERIC.iter().find(|(k, _)| *k == key_l) {
                    let Some(sql_op) = op_sql(op) else {
                        c.errors.push(err(format!("unknown operator {op}")));
                        continue;
                    };
                    let parsed = parse_number(&key_l, val);
                    match parsed {
                        Some(n) => {
                            if sql_op == "=" && key_l.starts_with("star") || key_l == "sr" && sql_op == "=" {
                                // stars=5 means 5.00 to 5.99, like osu!
                                clauses.push(format!("({col} >= ? AND {col} < ?)"));
                                c.params.push(Value::Num(n));
                                c.params.push(Value::Num(n + 1.0));
                            } else {
                                clauses.push(format!("{col} {sql_op} ?"));
                                c.params.push(Value::Num(n));
                            }
                        }
                        None => c.errors.push(err(format!("\"{val}\" is not a number"))),
                    }
                } else {
                    match key_l.as_str() {
                        "status" => {
                            clauses.push("b.status = ?".into());
                            c.params.push(Value::Text(val.to_ascii_lowercase()));
                        }
                        "tag" | "skill" => {
                            clauses.push("EXISTS (SELECT 1 FROM map_tag t WHERE t.md5 = b.md5 AND t.tag = ?)".into());
                            c.params.push(Value::Text(val.replace('_', " ").to_ascii_lowercase()));
                        }
                        "artist" | "creator" | "mapper" | "title" | "diff" | "version" => {
                            let col = match key_l.as_str() {
                                "artist" => "b.artist",
                                "creator" | "mapper" => "b.creator",
                                "title" => "b.title",
                                _ => "b.version",
                            };
                            clauses.push(format!("{col} LIKE ? ESCAPE '\\'"));
                            c.params.push(Value::Text(format!("%{}%", like_escape(val))));
                        }
                        "played" => match val.to_ascii_lowercase().as_str() {
                            "yes" | "true" | "1" => clauses.push("EXISTS (SELECT 1 FROM score s WHERE s.beatmap_md5 = b.md5)".into()),
                            "no" | "false" | "0" => clauses.push("NOT EXISTS (SELECT 1 FROM score s WHERE s.beatmap_md5 = b.md5)".into()),
                            _ => c.errors.push(err("played= takes yes or no".into())),
                        },
                        "rank" | "grade" => {
                            // best grade at least this good
                            let set = match val.to_ascii_uppercase().as_str() {
                                "SS" | "X" => Some("'X','XH'"),
                                "S" => Some("'S','SH','X','XH'"),
                                "A" => Some("'A','S','SH','X','XH'"),
                                "B" => Some("'B','A','S','SH','X','XH'"),
                                "C" => Some("'C','B','A','S','SH','X','XH'"),
                                _ => None,
                            };
                            match set {
                                Some(set) => clauses
                                    .push(format!("EXISTS (SELECT 1 FROM score s WHERE s.beatmap_md5 = b.md5 AND s.grade IN ({set}))")),
                                None => c.errors.push(err("rank= takes SS, S, A, B or C".into())),
                            }
                        }
                        "client" | "in" => match val.to_ascii_lowercase().as_str() {
                            "stable" => clauses.push("b.in_stable = 1".into()),
                            "lazer" => clauses.push("b.in_lazer = 1".into()),
                            "both" => clauses.push("b.in_stable = 1 AND b.in_lazer = 1".into()),
                            _ => c.errors.push(err("client= takes stable, lazer or both".into())),
                        },
                        _ => c.errors.push(err(format!("unknown filter \"{key}\""))),
                    }
                }
            }
            None => {
                clauses.push(
                    "(b.title LIKE ? ESCAPE '\\' OR b.artist LIKE ? ESCAPE '\\' OR b.creator LIKE ? ESCAPE '\\' OR b.version LIKE ? ESCAPE '\\' OR b.tags_text LIKE ? ESCAPE '\\')"
                        .into(),
                );
                let p = format!("%{}%", like_escape(&tok));
                for _ in 0..5 {
                    c.params.push(Value::Text(p.clone()));
                }
            }
        }
    }
    c.where_sql = if clauses.is_empty() { "1".into() } else { clauses.join(" AND ") };
    c
}

fn parse_number(key: &str, val: &str) -> Option<f64> {
    if key.starts_with("len") {
        // length accepts 90, 90s, 1:30, 2m
        if let Some((m, s)) = val.split_once(':') {
            return Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?);
        }
        if let Some(m) = val.strip_suffix('m') {
            return m.parse::<f64>().ok().map(|x| x * 60.0);
        }
        return val.trim_end_matches('s').parse().ok();
    }
    val.parse().ok().filter(|x: &f64| x.is_finite())
}

fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_filters_and_text() {
        let c = compile("stars>5 ar>=9.3 bpm<200 tag=streams \"blue zenith\" len<2:30");
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        assert!(c.where_sql.contains("b.stars > ?"));
        assert!(c.where_sql.contains("b.ar >= ?"));
        assert!(c.where_sql.contains("map_tag"));
        assert_eq!(c.params[0], Value::Num(5.0));
        assert!(c.params.contains(&Value::Text("%blue zenith%".into())));
        assert!(c.params.contains(&Value::Num(150.0)));
    }

    #[test]
    fn reports_errors_with_spans() {
        let c = compile("stars>abc foo=1");
        assert_eq!(c.errors.len(), 2);
        assert_eq!((c.errors[0].start, c.errors[0].end), (0, 9));
        assert_eq!(c.errors[1].start, 10);
    }

    #[test]
    fn stars_equals_is_a_range() {
        let c = compile("stars=5");
        assert_eq!(c.params, vec![Value::Num(5.0), Value::Num(6.0)]);
    }

    #[test]
    fn escapes_like() {
        let c = compile("100%");
        assert_eq!(c.params[0], Value::Text("%100\\%%".into()));
        assert_eq!(compile("").where_sql, "1");
    }

    #[test]
    fn rank_and_recency() {
        let c = compile("rank=S days<7 acc>=98");
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        assert!(c.where_sql.contains("'S','SH','X','XH'"));
        assert!(c.where_sql.contains("strftime"));
        assert_eq!(compile("rank=Q").errors.len(), 1);
    }
}
