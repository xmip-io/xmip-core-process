//! Choosing an outgoing branch and applying end events.
use super::kept::Reading;
use super::{Ending, NO_BRANCH, Outcome, Turn};
use expression::Truth;

impl Turn<'_> {
    pub(super) fn decide(
        &mut self,
        index: usize,
        node: u32,
        branches: &[crate::program::Branch],
        otherwise: Option<u32>,
        now: i128,
    ) {
        let compiled = &self.conditions[usize::try_from(node).unwrap_or(usize::MAX)];
        let reading = Reading {
            program: self.program,
            instance: &self.state,
        };
        let taken = branches
            .iter()
            .zip(compiled)
            .find(|(_, condition)| condition.evaluate(&reading) == Truth::True)
            .map(|(branch, _)| branch.next)
            .or(otherwise);
        if let Some(next) = taken {
            self.go(index, next, now);
        } else {
            let reason = format!(
                "no condition of '{}' holds and it has no default flow",
                self.id(node)
            );
            self.throw(node, NO_BRANCH, &reason);
        }
    }

    pub(super) fn end(&mut self, index: usize, node: u32, ending: &Ending) {
        match ending {
            Ending::Flow => {
                self.state.tokens.remove(index);
            }
            Ending::Terminate => {
                self.state.tokens.clear();
                self.state.timers.clear();
                self.state.joins.clear();
                self.state.ended = Some(Outcome::Completed);
            }
            Ending::Error { code } => {
                let reason = format!("the error end '{}' threw it", self.id(node));
                self.throw(node, code, &reason);
            }
        }
    }
}
