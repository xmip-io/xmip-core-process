//! What a Work Process unit is to the runtime: a [`Flow`], advanced one
//! turn at a time (ADR-0066, amendment 2026-10-22).
//!
//! A turn takes the Instance as the Ledger holds it and one [`Event`] — a
//! Message of its key arrived, work it asked for done or failed, a time
//! due — and answers the [`Act`]s the runtime carries out: work to do on a
//! Message, a Message to publish, when it is next due, how it ended. The
//! runtime writes the Instance back with all of it in one hand-on; between
//! turns nothing holds a thread (`runtime-model.md` section 22).
//!
//! A unit compiled from a design is a [`Compiled`] program; a unit written
//! by hand implements [`Flow`] itself. Either is opened as
//! `node::unit::Opener<dyn Flow>`, linked or loaded through the C ABI
//! ([`crate::export`]), and the runtime never knows which, nor which design
//! format a program was drawn in.

mod completion;
#[cfg(test)]
mod tests;
mod turn;

pub use turn::{LOOPS, NO_BRANCH, NO_VALUE};

use expression::{Computed, Expression};

use crate::instance::{Instance, Outcome};
use crate::program::{Program, Step, Work, computed};

/// A Work Process unit, advanced a turn at a time.
pub trait Flow: Send + Sync {
    /// An expected finish supported by the remaining path, or none where it is unknown.
    /// Read-only; a next timer alone does not establish a completion time.
    fn expected_completion(&self, _instance: &Instance, _now_unix_nanos: i128) -> Option<i128> {
        None
    }
    /// What the runtime reads before a turn: its name, the correlation
    /// sets it follows and every name its decisions read.
    fn declared(&self) -> &Declared;

    /// Whether a successful Debatch at this node simply publishes each
    /// child in order before the next acts. In that case the caller may
    /// supply an empty Done and publish the children itself on acceptance.
    /// Other flows always receive their complete event.
    fn publishes_debatch(&self, _node: u32) -> bool {
        false
    }

    /// Advance with previous Batch IDs held in the checkpoint. Ordinary
    /// flows receive the full Instance. A streaming Combine consumes the
    /// checkpoint's members before the IDs in the act.
    ///
    /// # Errors
    /// As for [`Flow::advance`].
    fn advance_checkpoint(
        &self,
        instance: &mut Instance,
        checkpoint: &mut crate::form::Checkpoint,
        event: &Event,
        now: i128,
    ) -> Result<Vec<Act>, Refused> {
        checkpoint.expand(instance);
        self.advance(instance, event, now)
    }

    /// One turn of `instance` on `event`, at `now_unix_nanos`.
    ///
    /// # Errors
    /// The event is not one the Instance can take now ([`Refused`]); the
    /// Instance is left as it was.
    fn advance(
        &self,
        instance: &mut Instance,
        event: &Event,
        now_unix_nanos: i128,
    ) -> Result<Vec<Act>, Refused>;
}

/// What a [`Flow`] declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub name: String,
    /// The Correlations it follows, by name, in the order of the
    /// numbers its steps give them.
    pub sets: Vec<String>,
    /// Every name read of a Message, and of its Journey, before it is
    /// handed on.
    pub reads: Vec<String>,
}

/// What happens to an Instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A Message of its key: its first, which starts it, or one a step
    /// waits for.
    Arrived(Arrival),
    /// The work a step asked for is done: what it made, the Message the
    /// flow goes on with first, a split's parts all of them.
    Done { node: u32, made: Vec<Arrival> },
    /// The work failed: thrown as an error of `code`.
    Threw {
        node: u32,
        code: String,
        reason: String,
    },
    /// Its time came: every timer due by now fires.
    Due,
}

/// A Message as a turn sees it: its identifier, the values read of it and
/// of its Journey, each by its name as an expression writes it, and
/// its key in each Correlation it has every key part of, by the set's
/// number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub message: u128,
    pub values: Vec<(String, String)>,
    pub keys: Vec<(u32, String)>,
}

/// What the runtime carries out after a turn.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Do `work` on `message`, and answer [`Event::Done`] or
    /// [`Event::Threw`] for `node`.
    Work {
        node: u32,
        work: Work,
        message: u128,
    },
    /// Make one Message of `messages`, their Sections in order, and answer
    /// [`Event::Done`] for `node`.
    Combine { node: u32, messages: Vec<u128> },
    /// Publish `message` back through routing.
    Publish { message: u128 },
    /// The Instance ended.
    Ended(Outcome),
}

/// Why a turn did not take its event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A Message came and no step waits for one: it waits its turn in the
    /// Ledger, before every later Message of its key.
    NotWaiting,
    /// The Instance has ended.
    Ended,
    /// The event does not fit the Instance: said in words.
    Unfit(String),
}

/// A unit compiled from a design: its program, its conditions and the
/// values it keeps and assigns compiled once as it opens.
#[derive(Debug)]
pub struct Compiled {
    program: Program,
    declared: Declared,
    conditions: Vec<Vec<Expression>>,
    computations: Vec<Vec<Computed>>,
}

impl Compiled {
    /// `program` checked, its conditions and the values it keeps and assigns
    /// compiled.
    ///
    /// # Errors
    /// Every problem [`Program::check`] finds.
    pub fn new(program: Program) -> Result<Self, Vec<String>> {
        program.check()?;
        let mut conditions = Vec::with_capacity(program.nodes.len());
        let mut computations = Vec::with_capacity(program.nodes.len());
        for node in &program.nodes {
            let (condition, computation) = match &node.step {
                Step::Decide { branches, .. } => (
                    branches
                        .iter()
                        .map(|branch| Expression::parse(&branch.condition))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|why| vec![format!("'{}': {why}", node.id)])?,
                    Vec::new(),
                ),
                Step::Keep { values, .. } => {
                    let from = values.iter().map(|keep| keep.from.as_str());
                    (Vec::new(), compiled(&node.id, from)?)
                }
                Step::Call {
                    work: Work::Assign(assignments),
                    ..
                } => (Vec::new(), compiled(&node.id, computed(assignments))?),
                _ => (Vec::new(), Vec::new()),
            };
            conditions.push(condition);
            computations.push(computation);
        }
        let declared = Declared {
            name: program.name.clone(),
            sets: program.sets.clone(),
            reads: program.reads(),
        };
        Ok(Self {
            program,
            declared,
            conditions,
            computations,
        })
    }

    /// Its program.
    #[must_use]
    pub const fn program(&self) -> &Program {
        &self.program
    }
}

/// Each of `values`, which the node `id` computes, compiled.
fn compiled<'a>(
    id: &str,
    values: impl Iterator<Item = &'a str>,
) -> Result<Vec<Computed>, Vec<String>> {
    values
        .map(Computed::parse)
        .collect::<Result<_, _>>()
        .map_err(|why| vec![format!("'{id}': {why}")])
}

impl Flow for Compiled {
    fn publishes_debatch(&self, node: u32) -> bool {
        self.program.node(node).is_some_and(|node| {
            matches!(
                node.step,
                Step::Call {
                    work: Work::Debatch(_),
                    ..
                }
            )
        })
    }

    fn expected_completion(&self, instance: &Instance, now_unix_nanos: i128) -> Option<i128> {
        completion::expected(&self.program, instance, now_unix_nanos)
    }
    fn declared(&self) -> &Declared {
        &self.declared
    }

    fn advance(
        &self,
        instance: &mut Instance,
        event: &Event,
        now_unix_nanos: i128,
    ) -> Result<Vec<Act>, Refused> {
        self.advance_with(instance, event, now_unix_nanos, 0)
    }

    fn advance_checkpoint(
        &self,
        instance: &mut Instance,
        checkpoint: &mut crate::form::Checkpoint,
        event: &Event,
        now: i128,
    ) -> Result<Vec<Act>, Refused> {
        if checkpoint.count() != 0
            && !turn::collecting(&self.program, instance, event, checkpoint.count())
        {
            checkpoint.expand(instance);
        }
        self.advance_with(instance, event, now, checkpoint.count())
    }
}

impl Compiled {
    fn advance_with(
        &self,
        instance: &mut Instance,
        event: &Event,
        now_unix_nanos: i128,
        previous: usize,
    ) -> Result<Vec<Act>, Refused> {
        if instance.ended.is_some() {
            return Err(Refused::Ended);
        }
        let turns = instance.turns.checked_add(1).ok_or_else(|| {
            Refused::Unfit("the Instance has taken every turn its count holds".to_string())
        })?;
        // A lone Batch may append or combine without running another step.
        // An empty timeout can advance the flow, and competing timers can
        // interrupt it, so both still require the usual rollback state.
        let collecting = turn::collecting(&self.program, instance, event, previous);
        let state = if collecting {
            std::mem::take(instance)
        } else {
            instance.clone()
        };
        let compiled = (self.conditions.as_slice(), self.computations.as_slice());
        let mut turn = turn::Turn::new(&self.program, compiled, state, now_unix_nanos, previous);
        if let Err(why) = turn.take(event, now_unix_nanos) {
            if collecting {
                *instance = turn.into_state();
            }
            return Err(why);
        }
        turn.run(now_unix_nanos);
        let (state, acts) = turn.finish()?;
        *instance = state;
        instance.turns = turns;
        Ok(acts)
    }
}
