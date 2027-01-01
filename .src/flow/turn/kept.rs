//! What a turn's decisions and the values it computes read, and a
//! [`Step::Keep`](crate::program::Step::Keep) taken (ADR-0066, amendments
//! 2026-11-25 and 2026-12-31).
//!
//! `workprocess.Accepted` is read from the values the Instance keeps across
//! every Message; `message.Lines`, `stream.…` and `journey.…` from the
//! current Message. So a decision reads `workprocess.Accepted >=
//! workprocess.Ordered as f64` over values counted Message by Message.

use assign::AssignmentValue;
use expression::{Name, Names, Value, WORK_PROCESS};
use xcore::ScalarValue;

use super::{NO_VALUE, Turn};
use crate::instance::Instance;
use crate::program::{Keep, Work};

/// What an Instance's decisions and values read: its own values, and what
/// was read of the current Message and its Journey.
pub(super) struct Reading<'a>(pub(super) &'a Instance);

impl Names for Reading<'_> {
    fn value(&self, name: &Name) -> Option<&str> {
        if name.root() == WORK_PROCESS {
            self.0.value(&name.key()?)
        } else {
            self.0.read_value(name.text())
        }
    }

    fn absent(&self, name: &Name) -> String {
        if name.root() == WORK_PROCESS {
            format!("the Instance keeps no {name} yet")
        } else {
            format!("the current Message carries no {name}")
        }
    }
}

impl Turn<'_> {
    /// The values `keeps` sets at `node`, in order, each computed over the
    /// Instance as those before it left it, and the flow at `index` gone
    /// on to `next`; a value that cannot be computed throws [`NO_VALUE`]
    /// with why, for the scopes to catch.
    pub(super) fn keep(&mut self, (index, node): (usize, u32), keeps: &[Keep], next: u32) {
        let program = self.program;
        let computations = self.computations;
        let compiled = &computations[usize::try_from(node).unwrap_or(usize::MAX)];
        for (keep, computed) in keeps.iter().zip(compiled) {
            let name = program
                .values
                .get(usize::try_from(keep.value).unwrap_or(usize::MAX))
                .map_or("?", String::as_str);
            match computed.compute(&Reading(&self.state)) {
                Ok(value) => self.state.keep(name, value),
                Err(why) => {
                    let reason = format!("'{}' cannot keep {name}: {why}", self.id(node));
                    self.throw(node, NO_VALUE, &reason);
                    return;
                }
            }
        }
        self.go(index, next, self.now);
    }

    /// `work` as the runtime does it: what an assignment computes computed,
    /// over the Instance and its current Message, to the literal it comes
    /// to. `None` where one could not be computed, and [`NO_VALUE`] thrown
    /// with why.
    pub(super) fn resolved(&mut self, node: u32, work: &Work) -> Option<Work> {
        let Work::Assign(assignments) = work else {
            return Some(work.clone());
        };
        let computations = self.computations;
        let mut compiled = computations[usize::try_from(node).unwrap_or(usize::MAX)].iter();
        let mut assignments = assignments.clone();
        for assignment in &mut assignments {
            if !matches!(assignment.value, AssignmentValue::Computed(_)) {
                continue;
            }
            let value = compiled.next()?.value(&Reading(&self.state));
            match value {
                Ok(value) => assignment.value = AssignmentValue::Literal(scalar(value)),
                Err(why) => {
                    let to = &assignment.target_key;
                    let reason = format!("'{}' cannot assign {to}: {why}", self.id(node));
                    self.throw(node, NO_VALUE, &reason);
                    return None;
                }
            }
        }
        Some(Work::Assign(assignments))
    }
}

/// A computed value as a Message Context holds it.
fn scalar(value: Value) -> ScalarValue {
    match value {
        Value::Text(text) => ScalarValue::Text(text.into()),
        Value::Integer(number) => ScalarValue::Integer(number),
        Value::Decimal(number) => ScalarValue::Decimal(number.get()),
        Value::Boolean(flag) => ScalarValue::Bool(flag),
    }
}
