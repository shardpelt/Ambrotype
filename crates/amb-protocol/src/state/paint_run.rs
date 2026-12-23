// SPDX-License-Identifier: GPL-3.0-or-later
//! A batch's run of brush strokes into parts that are there, drawn into the
//! mask list in place. One command at a time copies the list and reads every
//! dab in it for each stroke, so a batch took the square of its strokes. The
//! history and the reported changes come out the same: only those that are
//! kept are built, afterwards, by taking strokes off the list again.

use super::*;
use amb_presets::masks::MASK_TAG;

/// Strokes in a row that make a run. A run copies the list a few times
/// whatever its length, so a short one costs more than the strokes on their
/// own: 600 strokes of 20 dabs with a slider change after every third take
/// 4.2 s in runs and 3.2 s one by one; after every fourth, 3.6 and 3.7 s.
const MIN_RUN: usize = 4;

// The runs started, to hold that a short one costs nothing.
#[cfg(test)]
thread_local!(pub(super) static RUNS: std::cell::Cell<usize> = Default::default());

/// The mask and part a command strokes into, when both are named.
fn target(cmd: &Command) -> Option<(usize, usize)> {
    match cmd {
        Command::PaintMask { mask, part, .. } => Some(((*mask)?, (*part)?)),
        _ => None,
    }
}

impl DevelopState {
    /// Run the strokes at the front of `cmds` that go into brush parts
    /// already there; returns how many (0: run the first as any command).
    /// On an error, with the stroke's place in `cmds`, the state is left half
    /// changed and the batch puts its saved copy back.
    pub(super) fn paint_run(
        &mut self,
        cmds: &[Command],
        grouped: bool,
        outcomes: &mut Vec<Outcome>,
        told: &mut usize,
    ) -> Result<usize, (usize, Error)> {
        let Some(Value::Seq(list)) = self.settings.get_mut(MASK_TAG) else {
            return Ok(0);
        };
        let fits = |list: &mut Vec<Value>, cmd| {
            target(cmd).filter(|&(m, p)| masks::part_strokes_mut(list, m, p).is_some())
        };
        // Looked at before anything is copied or read.
        let ahead = cmds.iter().take(MIN_RUN);
        if ahead.take_while(|c| fits(list, c).is_some()).count() < MIN_RUN {
            return Ok(0);
        }
        #[cfg(test)]
        RUNS.with(|n| n.set(n.get() + 1));
        let start = list.clone();
        let mut used = masks::painted_all(list);
        let mut bytes = 32 + list.iter().map(value_bytes).sum::<usize>();
        // Each stroke's place, what was pulled into range, and the size of
        // its change (the list before and after).
        let mut done = Vec::new();
        for cmd in cmds {
            let Some((mask, part)) = fits(list, cmd) else {
                break;
            };
            let Command::PaintMask {
                mode,
                points,
                size,
                feather,
                flow,
                density,
                erase,
                dabs,
                auto_mask,
                ..
            } = cmd
            else {
                break;
            };
            let stroke = masks::Stroke {
                points,
                dabs: dabs.as_deref(),
                size: *size,
                feather: *feather,
                flow: *flow,
                density: *density,
                erase: *erase,
                auto: *auto_mask,
            };
            let mut clamped = Vec::new();
            // A brush stroke adds no AI part, so `refuse_ai` has nothing to see.
            used += masks::paint_into(
                list,
                used,
                Some(mask),
                Some(part),
                mode.as_deref(),
                &stroke,
                &mut clamped,
            )
            .map_err(|e| (done.len(), e))?;
            let added = masks::part_strokes_mut(list, mask, part)
                .and_then(|s| s.last())
                .map_or(0, value_bytes);
            let change = MASK_TAG.len() + 2 * bytes + added;
            bytes += added;
            done.push(((mask, part), clamped, change));
        }
        let count = done.len();
        *told += done.iter().map(|d| d.2).sum::<usize>();
        // Past the cap, only the last outcome tells the list's change.
        let each = *told <= MAX_OUTCOME_BYTES;
        // How many of the newest steps the history can hold.
        let mut room = MAX_HISTORY_BYTES;
        let fitting = done
            .iter()
            .zip(&cmds[..count])
            .rev()
            .take_while(|(d, cmd)| {
                let fits = room.checked_sub(cmd.label().len() + d.2);
                room = fits.unwrap_or(0);
                fits.is_some()
            })
            .count();
        let build = match (each, grouped) {
            (true, _) => count,
            (false, true) => 0,
            (false, false) => fitting,
        };
        let steps = done.iter().rev().take(build).map(|d| d.0);
        let changes = taken_off(list, steps);
        // The whole run's change, for a group's step and the last outcome.
        let whole = Change {
            name: MASK_TAG.to_string(),
            before: Some(Value::Seq(start)),
            after: Some(Value::Seq(list.clone())),
        };
        if grouped {
            let label = cmds[0].label();
            self.undo
                .push(HistoryEntry::settings_step(label, vec![whole.clone()]));
        } else {
            // A step that doesn't fit drops all the older ones.
            if fitting < count {
                self.undo.clear();
                self.trimmed = true;
            }
            let kept = changes.len() - fitting.min(changes.len());
            for (change, cmd) in changes[kept..].iter().zip(&cmds[count - fitting..count]) {
                self.undo.push(HistoryEntry::settings_step(
                    cmd.label(),
                    vec![change.clone()],
                ));
            }
        }
        self.redo.clear();
        let mut changes = changes.into_iter();
        for (i, ((_, clamped, _), cmd)) in done.into_iter().zip(cmds).enumerate() {
            let mut diff = Vec::new();
            if each {
                diff.extend(changes.next());
            } else if i + 1 == count {
                diff.push(whole.clone());
                tell_once(outcomes, &mut diff);
            }
            outcomes.push(Outcome {
                command: cmd.label(),
                diff,
                clamped,
                notes: Vec::new(),
            });
        }
        Ok(count)
    }
}

/// The changes of the strokes at `steps` (mask and part, newest first), built
/// by taking them off `list` again; oldest first.
fn taken_off(list: &[Value], steps: impl Iterator<Item = (usize, usize)>) -> Vec<Change> {
    let mut now = list.to_vec();
    let mut changes: Vec<Change> = steps
        .map(|(mask, part)| {
            let after = Value::Seq(now.clone());
            if let Some(strokes) = masks::part_strokes_mut(&mut now, mask, part) {
                strokes.pop();
            }
            Change {
                name: MASK_TAG.to_string(),
                before: Some(Value::Seq(now.clone())),
                after: Some(after),
            }
        })
        .collect();
    changes.reverse();
    changes
}
