//! What a program's expressions read, and what is wrong with one: the
//! names its conditions, the values it keeps and those it assigns are
//! written with (ADR-0046, ADR-0066).

use std::fmt::Display;

use assign::{Assignment, AssignmentValue};
use expression::{Computed, Expression, JOURNEY, MESSAGE, Name, STREAM, WORK_PROCESS};

use super::{Program, Step, Work};

impl Program {
    /// Every name its conditions, the values it keeps and those it assigns
    /// read of a Message and its Journey, each once, in the order first
    /// read: what the runtime reads before it hands a Message on. A value
    /// the Instance keeps is its own, never read of either.
    #[must_use]
    pub fn reads(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut read = |name: &Name| {
            if name.root() != WORK_PROCESS && !names.iter().any(|known| known == name.text()) {
                names.push(name.text().to_string());
            }
        };
        for node in &self.nodes {
            match &node.step {
                Step::Decide { branches, .. } => {
                    let parsed = branches
                        .iter()
                        .filter_map(|branch| Expression::parse(&branch.condition).ok());
                    for expression in parsed {
                        expression.names().into_iter().for_each(&mut read);
                    }
                }
                Step::Keep { values, .. } => {
                    let parsed = values
                        .iter()
                        .filter_map(|keep| Computed::parse(&keep.from).ok());
                    for computed in parsed {
                        computed.names().into_iter().for_each(&mut read);
                    }
                }
                Step::Call {
                    work: Work::Assign(assignments),
                    ..
                } => {
                    for computed in computed(assignments).filter_map(|c| Computed::parse(c).ok()) {
                        computed.names().into_iter().for_each(&mut read);
                    }
                }
                _ => {}
            }
        }
        names
    }

    /// What is wrong with an expression a step `does` something with, in
    /// words: that it does not parse, or what it names that is not there.
    pub(super) fn wrong<R>(
        &self,
        does: &str,
        read: Result<R, impl Display>,
        names: impl Fn(&R) -> Vec<&Name>,
    ) -> Vec<String> {
        match read {
            Ok(read) => self.unread(&names(&read)),
            Err(why) => vec![format!("{does} that {why}")],
        }
    }

    /// What of `names` a Work Process cannot read, each in words: a value
    /// it does not declare, or what neither a Message, its Stream nor its
    /// Journey holds.
    fn unread(&self, names: &[&Name]) -> Vec<String> {
        names
            .iter()
            .filter_map(|name| match name.root() {
                STREAM | MESSAGE | JOURNEY => None,
                WORK_PROCESS => {
                    let key = name.key();
                    let kept = key.is_some_and(|key| self.values.iter().any(|own| *own == key));
                    (!kept).then(|| format!("reads {name}, which the design does not declare"))
                }
                _ => Some(format!(
                    "reads {name}; what a Work Process reads is {STREAM}, {MESSAGE}, {JOURNEY} \
                     and its own values, {WORK_PROCESS}.<name>"
                )),
            })
            .collect()
    }
}

/// What `assignments` compute, in order.
pub(crate) fn computed(assignments: &[Assignment]) -> impl Iterator<Item = &str> {
    assignments
        .iter()
        .filter_map(|assignment| match &assignment.value {
            AssignmentValue::Computed(from) => Some(from.as_str()),
            AssignmentValue::Literal(_) | AssignmentValue::Context(_) => None,
        })
}
