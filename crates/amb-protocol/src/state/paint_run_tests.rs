// SPDX-License-Identifier: GPL-3.0-or-later
//! A batch of brush strokes: the result is what one command at a time gave
//! before strokes were run in place (the expected values are from that code),
//! and the work grows with the strokes, not their square.

use super::*;
use crate::masks::DABS_READ;
use serde_json::json;

fn cmd(v: serde_json::Value) -> Command {
    serde_json::from_value(v).expect("works")
}

/// A stroke of `dabs` dabs; into mask and part when given.
fn stroke(i: usize, dabs: usize, into: Option<(usize, usize)>) -> Command {
    let y = 0.1 + (i % 70) as f64 * 0.01;
    let list: Vec<[f64; 3]> = (0..dabs)
        .map(|d| [0.2 + (d % 500) as f64 * 0.001, y, 0.02])
        .collect();
    let mut v = json!({"cmd": "paint_mask", "points": [], "dabs": list, "erase": i % 5 == 4 && into.is_some()});
    if let Some((mask, part)) = into {
        v["mask"] = json!(mask);
        v["part"] = json!(part);
    }
    cmd(v)
}

/// The sync IDs are random; everything else is compared.
fn without_ids(json: &str) -> String {
    let mut out = String::new();
    let mut hex = String::new();
    for c in json.chars().chain(['\n']) {
        if c.is_ascii_hexdigit() {
            hex.push(c);
            continue;
        }
        out.push_str(if hex.len() == 32 { "ID" } else { &hex });
        hex.clear();
        out.push(c);
    }
    out
}

/// The state and what was reported, as a fingerprint.
fn told(st: &DevelopState, result: &Result<Vec<Outcome>, Error>) -> String {
    let all = json!({
        "settings": st.settings,
        "undo": st.undo,
        "redo": st.redo,
        "trimmed": st.trimmed,
        "outcomes": result.as_ref().ok(),
        "error": result.as_ref().err().map(ToString::to_string),
    });
    let text = without_ids(&all.to_string());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{} {h:016x}", text.len())
}

/// Strokes, erasers, two masks, a new one, other commands and an undo.
fn mixed(dabs: usize, count: usize) -> Vec<Command> {
    let mut out = vec![stroke(0, dabs, None), stroke(1, dabs, None)];
    for i in 2..count {
        out.push(stroke(i, dabs, Some((usize::from(i % 7 == 0), 0))));
        if i == count / 3 {
            out.push(cmd(
                json!({"cmd": "set_param", "name": "Exposure2012", "value": 1.0}),
            ));
            out.push(stroke(i, dabs, None));
        }
        if i == count / 2 {
            out.push(cmd(json!({"cmd": "undo"})));
        }
    }
    out
}

fn run(group: bool, cmds: &[Command]) -> String {
    let mut st = DevelopState::new();
    st.execute(&cmd(
        json!({"cmd": "set_param", "name": "Contrast2012", "value": 5}),
    ))
    .expect("works");
    let result = if group {
        st.execute_grouped("painted", cmds)
    } else {
        st.execute_all(cmds)
    };
    told(&st, &result)
}

#[test]
fn a_batch_of_strokes_gives_what_it_gave_before() {
    // Small: every change told and every step kept. Large: past both caps.
    let small = mixed(20, 30);
    let large = mixed(2000, 60);
    let grouped: Vec<Command> = large
        .iter()
        .filter(|c| !matches!(c, Command::Undo))
        .cloned()
        .collect();
    let mut refused = mixed(20, 30);
    let mut bad = stroke(3, 20, Some((0, 0)));
    if let Command::PaintMask { mode, .. } = &mut bad {
        *mode = Some("subtract".into());
    }
    refused.insert(25, bad);
    let got = [
        run(false, &small),
        run(false, &large),
        run(true, &grouped),
        run(false, &refused),
    ];
    assert_eq!(
        got,
        [
            "1268304 4b9ebcf83806fd54",
            "30715947 11dad1c5db2cf0c8",
            "8089648 8ebfccf213bca8a5",
            "267 e65f5ece08bbbdc4",
        ]
    );
}

#[test]
fn a_batch_of_strokes_reads_each_dab_a_few_times_at_most() {
    let read = |count: usize| {
        let mut cmds = vec![stroke(0, 10, None)];
        cmds.extend((1..count).map(|i| stroke(i, 10, Some((0, 0)))));
        DABS_READ.with(|n| n.set(0));
        DevelopState::new().execute_all(&cmds).expect("works");
        DABS_READ.with(|n| n.get())
    };
    let (few, many) = (read(100), read(300));
    assert!(
        many <= 4 * few.max(100),
        "100 strokes read {few}, 300 read {many}"
    );
}

/// Between other commands a run is short, and drawing it in place costs more
/// than one stroke at a time: none is started.
#[test]
fn strokes_between_sliders_go_one_at_a_time() {
    let mut cmds = vec![stroke(0, 10, None)];
    for i in 1..20 {
        cmds.push(stroke(i, 10, Some((0, 0))));
        cmds.push(cmd(
            json!({"cmd": "set_param", "name": "Exposure2012", "value": (i % 4) as f64}),
        ));
    }
    DABS_READ.with(|n| n.set(0));
    paint_run::RUNS.with(|n| n.set(0));
    DevelopState::new().execute_all(&cmds).expect("works");
    // One command at a time reads the dabs painted before each stroke.
    assert!(DABS_READ.with(|n| n.get()) <= 10 * (0..20).sum::<usize>());
    assert_eq!(paint_run::RUNS.with(|n| n.get()), 0);
}

/// A radius that the file rounds up counts as the file has it, so a batch
/// stops at the paint budget where one stroke at a time does.
#[test]
fn a_run_counts_a_stroke_as_it_is_stored() {
    // 2,000 dabs of this radius are under 20 frames, of the stored 0.05, 20.
    let at = |count: usize, into: bool| {
        let dabs: Vec<[f64; 3]> = (0..count).map(|_| [0.5, 0.5, 0.0499996]).collect();
        let mut v = json!({"cmd": "paint_mask", "points": [], "dabs": dabs});
        if into {
            v["mask"] = json!(0);
            v["part"] = json!(0);
        }
        cmd(v)
    };
    let mut cmds = vec![at(2000, false)];
    cmds.extend((1..250).map(|_| at(2000, true)));
    cmds.push(at(2, true));
    let refused = DevelopState::new().execute_all(&cmds);
    assert!(
        matches!(refused, Err(Error::InCommand { index: 250, .. })),
        "{:?}",
        refused.err()
    );
}
