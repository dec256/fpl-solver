use serde_json::Value;
use std::{collections::HashMap, env, error::Error, thread, time::Duration};
type R<T> = Result<T, Box<dyn Error>>;
const API: &str = "https://fantasy.premierleague.com/api/";
const HORIZON: usize = 5;
const DECAY: f64 = 0.85;
const STATS: [&str; 6] = [
    "total_points",
    "minutes",
    "expected_goals",
    "expected_assists",
    "expected_goals_conceded",
    "defensive_contribution",
];

fn get(path: &str) -> R<Value> {
    let url = format!("{API}{path}");
    let mut tries = 0;
    loop {
        match ureq::get(&url).set("User-Agent", "Mozilla/5.0").call() {
            Ok(r) => return Ok(r.into_json()?),
            Err(e) if tries >= 3 => return Err(e.into()),
            Err(_) => {
                tries += 1;
                thread::sleep(Duration::from_secs(2 * tries));
            }
        }
    }
}
/// The API sends some numbers as strings.
fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or(0.0)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// Goals scored and conceded per game over a team's last 6 matches before `before`.
fn form(fx: &[Value], team: i64, before: &str) -> (f64, f64) {
    let mut m: Vec<(&str, f64, f64)> = fx
        .iter()
        .filter_map(|f| {
            let t = f["kickoff_time"].as_str()?;
            if t >= before || f["team_h_score"].is_null() {
                return None;
            }
            let (h, a) = (num(&f["team_h_score"]), num(&f["team_a_score"]));
            if f["team_h"].as_i64() == Some(team) {
                Some((t, h, a))
            } else if f["team_a"].as_i64() == Some(team) {
                Some((t, a, h))
            } else {
                None
            }
        })
        .collect();
    m.sort_by(|a, b| b.0.cmp(a.0));
    m.truncate(6);
    if m.is_empty() {
        return (1.4, 1.4);
    }
    let n = m.len() as f64;
    (
        m.iter().map(|x| x.1).sum::<f64>() / n,
        m.iter().map(|x| x.2).sum::<f64>() / n,
    )
}

/// Inputs built only from matches the caller passes as `past`.
fn features(
    past: &[Value],
    pos: usize,
    price: f64,
    home: bool,
    own: (f64, f64),
    opp: (f64, f64),
) -> Vec<f64> {
    let mut x = vec![
        pos as f64,
        price,
        home as u8 as f64,
        own.0,
        own.1,
        opp.0,
        opp.1,
    ];
    for s in STATS {
        for n in [3, 8] {
            let tail = &past[past.len().saturating_sub(n)..];
            x.push(tail.iter().map(|h| num(&h[s])).sum::<f64>() / tail.len().max(1) as f64);
        }
    }
    x
}

enum Tree {
    Leaf(f64),
    Node(usize, f64, Box<Tree>, Box<Tree>),
}
impl Tree {
    fn predict(&self, x: &[f64]) -> f64 {
        match self {
            Tree::Leaf(v) => *v,
            Tree::Node(f, t, l, r) => {
                if x[*f] <= *t {
                    l.predict(x)
                } else {
                    r.predict(x)
                }
            }
        }
    }
    fn fit(x: &[Vec<f64>], y: &[f64], idx: &[usize], cuts: &[Vec<f64>], depth: u8) -> Tree {
        let total: f64 = idx.iter().map(|&i| y[i]).sum();
        let n = idx.len() as f64;
        let leaf = total / (n + 5.0);
        if depth == 0 || idx.len() < 100 {
            return Tree::Leaf(leaf);
        }
        let mut best = (total * total / n + 1e-9, None);
        for (f, c) in cuts.iter().enumerate() {
            let mut bins = vec![(0.0, 0.0); c.len() + 1];
            for &i in idx {
                let b = c.partition_point(|&t| t < x[i][f]);
                bins[b].0 += y[i];
                bins[b].1 += 1.0;
            }
            let (mut s, mut k) = (0.0, 0.0);
            for (b, &t) in c.iter().enumerate() {
                s += bins[b].0;
                k += bins[b].1;
                if k < 40.0 || n - k < 40.0 {
                    continue;
                }
                let gain = s * s / k + (total - s) * (total - s) / (n - k);
                if gain > best.0 {
                    best = (gain, Some((f, t)));
                }
            }
        }
        let Some((f, t)) = best.1 else {
            return Tree::Leaf(leaf);
        };
        let (l, r): (Vec<usize>, Vec<usize>) = idx.iter().partition(|&&i| x[i][f] <= t);
        Tree::Node(
            f,
            t,
            Box::new(Tree::fit(x, y, &l, cuts, depth - 1)),
            Box::new(Tree::fit(x, y, &r, cuts, depth - 1)),
        )
    }
}

struct Model {
    base: f64,
    trees: Vec<Tree>,
}
impl Model {
    fn fit(x: &[Vec<f64>], y: &[f64]) -> Model {
        let cuts: Vec<Vec<f64>> = (0..x[0].len())
            .map(|f| {
                let mut v: Vec<f64> = x.iter().map(|r| r[f]).collect();
                v.sort_by(f64::total_cmp);
                let mut c: Vec<f64> = (1..24).map(|q| v[q * v.len() / 24]).collect();
                c.dedup();
                c
            })
            .collect();
        let base = y.iter().sum::<f64>() / y.len() as f64;
        let mut res: Vec<f64> = y.iter().map(|v| v - base).collect();
        let idx: Vec<usize> = (0..y.len()).collect();
        let trees = (0..250)
            .map(|_| {
                let t = Tree::fit(x, &res, &idx, &cuts, 3);
                for (r, row) in res.iter_mut().zip(x) {
                    *r -= 0.03 * t.predict(row);
                }
                t
            })
            .collect();
        Model { base, trees }
    }
    fn predict(&self, x: &[f64]) -> f64 {
        self.base + 0.03 * self.trees.iter().map(|t| t.predict(x)).sum::<f64>()
    }
}

#[derive(Clone)]
struct Player {
    id: i64,
    name: String,
    pos: usize,
    team: i64,
    price: f64,
    xp: [f64; HORIZON],
}

/// Best legal XI plus captain each week, with a small weight for the bench.
fn value(squad: &[&Player]) -> f64 {
    (0..HORIZON)
        .map(|w| {
            let mut s: Vec<(f64, usize)> = squad.iter().map(|p| (p.xp[w], p.pos)).collect();
            s.sort_by(|a, b| b.0.total_cmp(&a.0));
            let min = [0, 1, 3, 2, 1];
            let max = [0, 1, 5, 5, 3];
            let mut count = [0; 5];
            let mut used = vec![false; s.len()];
            let mut n = 0;
            for required in [true, false] {
                for (i, &(_, p)) in s.iter().enumerate() {
                    let limit = if required { min[p] } else { max[p] };
                    if !used[i] && n < 11 && count[p] < limit {
                        used[i] = true;
                        count[p] += 1;
                        n += 1;
                    }
                }
            }
            let total: f64 = s
                .iter()
                .zip(&used)
                .map(|(v, &u)| if u { v.0 } else { 0.1 * v.0 })
                .sum();
            (total + s[0].0) * DECAY.powi(w as i32)
        })
        .sum()
}

fn legal(s: &[&Player]) -> bool {
    s.iter().enumerate().all(|(i, a)| {
        s[i + 1..].iter().all(|b| a.id != b.id)
            && s.iter().filter(|b| b.team == a.team).count() <= 3
    })
}

fn main() -> R<()> {
    let args: Vec<String> = env::args().collect();
    let team_id: u64 = args
        .get(1)
        .ok_or("usage: fpl <team_id> [free_transfers]")?
        .parse()?;
    let free: usize = args.get(2).map(|s| s.parse()).transpose()?.unwrap_or(1);

    let boot = get("bootstrap-static/")?;
    let fixtures = get("fixtures/")?;
    let fx = list(&fixtures);
    let events = list(&boot["events"]);
    let gw = events
        .iter()
        .find(|e| e["is_current"] == true)
        .and_then(|e| e["id"].as_i64())
        .ok_or("season has not started")?;
    let next = events
        .iter()
        .find(|e| e["is_next"] == true)
        .and_then(|e| e["id"].as_i64())
        .ok_or("no gameweek left")?;

    eprintln!("Downloading player histories (a few minutes)...");
    let elements: Vec<&Value> = list(&boot["elements"])
        .iter()
        .filter(|e| (1..=4).contains(&e["element_type"].as_i64().unwrap_or(0)))
        .collect();
    let mut hist = HashMap::new();
    for e in &elements {
        let id = e["id"].as_i64().ok_or("bad id")?;
        hist.insert(id, get(&format!("element-summary/{id}/"))?);
        thread::sleep(Duration::from_millis(100));
    }

    // One training row per player per past match.
    let (mut x, mut y, mut round, mut base) = (vec![], vec![], vec![], vec![]);
    for e in &elements {
        let id = e["id"].as_i64().unwrap();
        let team = e["team"].as_i64().unwrap_or(0);
        let h = list(&hist[&id]["history"]);
        for i in 1..h.len() {
            let m = &h[i];
            if m["team_h_score"].is_null() {
                continue;
            }
            let t = m["kickoff_time"].as_str().unwrap_or("");
            let opp = m["opponent_team"].as_i64().unwrap_or(0);
            // Uses the current club, so early matches of transferred players are approximate.
            x.push(features(
                &h[..i],
                e["element_type"].as_u64().unwrap() as usize,
                num(&m["value"]),
                m["was_home"] == true,
                form(fx, team, t),
                form(fx, opp, t),
            ));
            y.push(num(&m["total_points"]));
            round.push(m["round"].as_i64().unwrap_or(0));
            let tail = &h[i.saturating_sub(8)..i];
            base.push(
                tail.iter().map(|r| num(&r["total_points"])).sum::<f64>() / tail.len() as f64,
            );
        }
    }
    if x.len() < 1000 {
        return Err("not enough matches played to train".into());
    }

    // Backtest on the last 4 gameweeks, then retrain on everything.
    let cut = round.iter().max().copied().unwrap_or(0) - 4;
    let (mut tx, mut ty) = (vec![], vec![]);
    for i in 0..x.len() {
        if round[i] <= cut {
            tx.push(x[i].clone());
            ty.push(y[i]);
        }
    }
    if tx.len() > 500 {
        let m = Model::fit(&tx, &ty);
        let (mut a, mut s, mut ba, mut bs, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in 0..x.len() {
            if round[i] <= cut {
                continue;
            }
            let (d, b) = (m.predict(&x[i]) - y[i], base[i] - y[i]);
            a += d.abs();
            s += d * d;
            ba += b.abs();
            bs += b * b;
            n += 1.0;
        }
        println!(
            "Backtest  model MAE {:.3} RMSE {:.3}",
            a / n,
            (s / n).sqrt()
        );
        println!("Baseline  MAE {:.3} RMSE {:.3}\n", ba / n, (bs / n).sqrt());
    }
    let model = Model::fit(&x, &y);

    let players: Vec<Player> = elements
        .iter()
        .map(|e| {
            let id = e["id"].as_i64().unwrap();
            let (team, pos) = (
                e["team"].as_i64().unwrap_or(0),
                e["element_type"].as_u64().unwrap() as usize,
            );
            let price = num(&e["now_cost"]);
            let h = list(&hist[&id]["history"]);
            let chance = e["chance_of_playing_next_round"].as_f64().unwrap_or(100.0) / 100.0;
            let mut xp = [0.0; HORIZON];
            for f in list(&hist[&id]["fixtures"]) {
                let Some(ev) = f["event"].as_i64() else {
                    continue;
                };
                let w = ev - next;
                if w < 0 || w >= HORIZON as i64 || h.is_empty() {
                    continue;
                }
                let home = f["is_home"] == true;
                let opp = f[if home { "team_a" } else { "team_h" }]
                    .as_i64()
                    .unwrap_or(0);
                let t = f["kickoff_time"].as_str().unwrap_or("9999");
                let row = features(h, pos, price, home, form(fx, team, t), form(fx, opp, t));
                // Injury doubts count fully next week and half as much afterwards.
                let avail = if e["status"] == "u" {
                    0.0
                } else if w == 0 {
                    chance
                } else {
                    (1.0 + chance) / 2.0
                };
                xp[w as usize] += model.predict(&row).max(0.0) * avail; // sums double gameweeks
            }
            Player {
                id,
                name: e["web_name"].as_str().unwrap_or("?").to_string(),
                pos,
                team,
                price,
                xp,
            }
        })
        .collect();

    // A Free Hit squad reverts, so look one week further back.
    let mut picks = get(&format!("entry/{team_id}/event/{gw}/picks/"))?;
    if picks["active_chip"] == "freehit" {
        picks = get(&format!("entry/{team_id}/event/{}/picks/", gw - 1))?;
    }
    let bank = num(&picks["entry_history"]["bank"]);
    let squad: Vec<&Player> = list(&picks["picks"])
        .iter()
        .filter_map(|p| players.iter().find(|q| Some(q.id) == p["element"].as_i64()))
        .collect();
    if squad.len() != 15 {
        return Err("could not load a 15-player squad".into());
    }

    // Shortlist the 30 best per position, then try every 1 and 2 transfer move.
    let score = |p: &Player| {
        (0..HORIZON)
            .map(|w| p.xp[w] * DECAY.powi(w as i32))
            .sum::<f64>()
    };
    let mut pool: Vec<Vec<&Player>> = vec![vec![]; 5];
    for p in &players {
        pool[p.pos].push(p);
    }
    for v in &mut pool {
        v.sort_by(|a, b| score(b).total_cmp(&score(a)));
        v.truncate(30);
    }

    let now = value(&squad);
    let hit = |n: usize| 4.0 * n.saturating_sub(free) as f64;
    let mut moves: Vec<(f64, Vec<(usize, &Player)>)> = vec![];
    for i in 0..15 {
        for &a in &pool[squad[i].pos] {
            let money = bank + squad[i].price - a.price;
            let mut s = squad.clone();
            s[i] = a;
            if money >= 0.0 && legal(&s) {
                moves.push((value(&s) - now - hit(1), vec![(i, a)]));
            }
            for j in i + 1..15 {
                for &b in &pool[squad[j].pos] {
                    if money + squad[j].price - b.price < 0.0 {
                        continue;
                    }
                    let mut s2 = s.clone();
                    s2[j] = b;
                    if squad.iter().any(|p| p.id == a.id || p.id == b.id) || !legal(&s2) {
                        continue;
                    }
                    moves.push((value(&s2) - now - hit(2), vec![(i, a), (j, b)]));
                }
            }
        }
    }
    moves.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!(
        "GW{next}, {HORIZON}-week horizon, bank £{:.1}m, {free} free transfer(s)",
        bank / 10.0
    );
    if moves.first().map_or(true, |m| m.0 <= 0.5) {
        println!("Recommendation: hold your transfer.");
    }
    for (gain, m) in moves.iter().filter(|m| m.0 > 0.0).take(5) {
        let text: Vec<String> = m
            .iter()
            .map(|(i, p)| format!("{} -> {}", squad[*i].name, p.name))
            .collect();
        println!("  +{gain:.1} pts  {}", text.join(", "));
    }
    Ok(())
}
