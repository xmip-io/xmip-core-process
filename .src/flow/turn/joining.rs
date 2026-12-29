//! What a join holds of the paths into it, and the paths that arrive as one.

use super::super::Act;
use super::Turn;
use crate::instance::{Owner, Standing};

impl Turn<'_> {
    pub(super) fn combine(&mut self, index: usize, node: u32) {
        self.state.tokens[index].standing = Standing::Work;
        self.state
            .timers
            .retain(|timer| timer.owner != Owner::Node(node));
        self.acts.push(Act::Combine {
            node,
            // The sole token is now waiting for the result. Its act owns
            // the list until completion. Parallel tokens may still need it.
            messages: if self.state.tokens.len() == 1 {
                std::mem::take(&mut self.state.batch)
            } else {
                self.state.batch.clone()
            },
        });
    }
}
