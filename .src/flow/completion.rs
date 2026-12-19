//! Completion supported by the actual remaining program, not by a deadline alone.

use crate::instance::{Instance, Owner, Standing};
use crate::program::{Ending, Program, Step};

/// A deliberately narrow model: all remaining flows are terminal timers.
/// Scheduling and availability remain assumptions; external work is never guessed.
pub(super) fn expected(program: &Program, instance: &Instance, now: i128) -> Option<i128> {
    if instance.ended.is_some()
        || instance.tokens.is_empty()
        || !instance.joins.is_empty()
        || !instance.batch.is_empty()
        || instance.timers.len() != instance.tokens.len()
        || instance
            .timers
            .iter()
            .any(|timer| matches!(timer.owner, Owner::Scope(_)))
    {
        return None;
    }
    let mut finish = now;
    for token in &instance.tokens {
        if token.standing != Standing::Timer {
            return None;
        }
        let current = program.nodes.get(usize::try_from(token.at).ok()?)?;
        let Step::Timer { next, .. } = current.step else {
            return None;
        };
        let next = program.nodes.get(usize::try_from(next).ok()?)?;
        if current.scope.is_some()
            || next.scope.is_some()
            || !matches!(
                next.step,
                Step::End {
                    ending: Ending::Flow
                }
            )
        {
            return None;
        }
        let mut timers = instance
            .timers
            .iter()
            .filter(|timer| timer.owner == Owner::Node(token.at));
        let due = timers.next()?.due_unix_nanos;
        if due <= now || timers.next().is_some() {
            return None;
        }
        finish = finish.max(due);
    }
    Some(finish)
}

#[cfg(test)]
mod tests;
