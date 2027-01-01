//! One turn of a compiled program: the event taken, then every flow that
//! can go on run until each waits or ends (`super::Flow::advance`).

use expression::{Computed, Expression};

mod branch;
mod joining;
mod kept;
mod scopes;

use super::{Act, Arrival, Event, Refused};
use crate::instance::{Instance, Outcome, Owner, Standing, Token};
use crate::program::{Ending, Program, Step, Work};

/// The most steps one turn takes: a flow that loops without waiting on
/// anything is thrown as an error, never run forever.
const MOST_STEPS: u32 = 10_000;

/// The code a decision throws where no condition holds and no default
/// flow is drawn.
pub const NO_BRANCH: &str = "no-branch";

/// The code a turn throws where its flows loop without waiting.
pub const LOOPS: &str = "loops";

/// The code a turn throws where a value the Instance keeps, or assigns to
/// its Message, cannot be computed: a name with no value, text that is not the kind asked, a
/// division by zero or an overflow, with the reason.
pub const NO_VALUE: &str = "no-value";

pub(super) struct Turn<'a> {
    program: &'a Program,
    conditions: &'a [Vec<Expression>],
    computations: &'a [Vec<Computed>],
    state: Instance,
    previous: usize,
    acts: Vec<Act>,
    /// When the turn is taken: what a timer it starts is due after.
    now: i128,
    /// Why the turn cannot be written back, found as it ran: a count the
    /// Instance keeps would pass what it holds. The first reason found.
    refused: Option<Refused>,
}

pub(super) fn collecting(
    program: &Program,
    instance: &Instance,
    event: &Event,
    previous: usize,
) -> bool {
    let [token] = instance.tokens.as_slice() else {
        return false;
    };
    let eligible = match event {
        Event::Arrived(_) => true,
        Event::Due => {
            let timers = instance.timers.as_slice();
            (previous != 0 || !instance.batch.is_empty())
                && matches!(timers, [timer] if timer.owner == Owner::Node(token.at))
        }
        _ => false,
    };
    eligible
        && token.standing == Standing::Message
        && program
            .node(token.at)
            .is_some_and(|node| matches!(node.step, Step::Batch { .. }))
}

impl<'a> Turn<'a> {
    pub(super) fn into_state(self) -> Instance {
        self.state
    }

    pub(super) const fn new(
        program: &'a Program,
        (conditions, computations): (&'a [Vec<Expression>], &'a [Vec<Computed>]),
        state: Instance,
        now: i128,
        previous: usize,
    ) -> Self {
        Self {
            program,
            conditions,
            computations,
            state,
            previous,
            acts: Vec::new(),
            now,
            refused: None,
        }
    }

    /// `event` taken into the Instance.
    pub(super) fn take(&mut self, event: &Event, now: i128) -> Result<(), Refused> {
        match event {
            Event::Arrived(arrival) => self.arrived(arrival, now),
            Event::Done { node, made } => self.done(*node, made, now),
            Event::Threw { node, code, reason } => {
                self.working(*node)?;
                self.throw(*node, code, reason);
                Ok(())
            }
            Event::Due => {
                self.due(now);
                Ok(())
            }
        }
    }

    fn arrived(&mut self, arrival: &Arrival, now: i128) -> Result<(), Refused> {
        if self.state.is_new() && self.state.tokens.is_empty() {
            let start = self
                .program
                .starts
                .iter()
                .copied()
                .find(|start| self.fits(*start, arrival));
            let Some(start) = start else {
                return Err(Refused::Unfit(
                    "it starts no Instance: it has no key in the set a start takes".to_string(),
                ));
            };
            self.taken(start, arrival);
            self.current(arrival);
            self.add(start, now);
            return Ok(());
        }
        let waiting =
            self.state.tokens.iter().position(|token| {
                token.standing == Standing::Message && self.fits(token.at, arrival)
            });
        let Some(index) = waiting else {
            return Err(Refused::NotWaiting);
        };
        let node = self.state.tokens[index].at;
        self.taken(node, arrival);
        match self.step(node) {
            Step::Wait { next } => {
                self.current(arrival);
                self.go(index, *next, now);
            }
            Step::Batch { most, .. } => {
                self.state.batch.push(arrival.message);
                if self.previous + self.state.batch.len()
                    >= usize::try_from(*most).unwrap_or(usize::MAX)
                {
                    self.combine(index, node);
                }
            }
            _ => {
                return Err(Refused::Unfit(format!(
                    "'{}' waits for no Message",
                    self.id(node)
                )));
            }
        }
        Ok(())
    }

    fn done(&mut self, node: u32, made: &[Arrival], now: i128) -> Result<(), Refused> {
        let index = self.working(node)?;
        match self.step(node) {
            Step::Call {
                work: Work::Debatch(_),
                next,
            } => {
                for part in made {
                    self.acts.push(Act::Publish {
                        message: part.message,
                    });
                }
                self.go(index, *next, now);
            }
            Step::Call { next, .. } | Step::Batch { next, .. } => {
                if let Some(first) = made.first() {
                    self.current(first);
                }
                self.state.batch.clear();
                self.go(index, *next, now);
            }
            _ => {
                return Err(Refused::Unfit(format!(
                    "'{}' asked for no work",
                    self.id(node)
                )));
            }
        }
        Ok(())
    }

    /// The flow at `node` waiting for its work.
    fn working(&self, node: u32) -> Result<usize, Refused> {
        self.state
            .tokens
            .iter()
            .position(|token| token.at == node && token.standing == Standing::Work)
            .ok_or_else(|| Refused::Unfit(format!("'{}' waits for no work", self.id(node))))
    }

    /// The Timer or Batch at `node` woken by its time: every flow waiting
    /// there goes on, since they share its one timer. A Batch holding
    /// Messages is combined for the first of them, and the time starts anew
    /// for the rest.
    fn woken(&mut self, node: u32, now: i128) {
        let (standing, next, within) = match self.step(node) {
            Step::Timer { next, .. } => (Standing::Timer, *next, None),
            Step::Batch { next, within, .. } => (Standing::Message, *next, *within),
            _ => return,
        };
        let waits = |token: &Token| token.at == node && token.standing == standing;
        if standing == Standing::Message && (self.previous != 0 || !self.state.batch.is_empty()) {
            if let Some(index) = self.state.tokens.iter().position(waits) {
                self.combine(index, node);
            }
            if let Some(due) = within
                && self.state.tokens.iter().any(waits)
            {
                self.timer(Owner::Node(node), due, now);
            }
            return;
        }
        for index in 0..self.state.tokens.len() {
            if waits(&self.state.tokens[index]) {
                self.go(index, next, now);
            }
        }
    }

    /// Every flow that is ready run until it waits or ends. Flows that loop
    /// are thrown as an error, and what catches it has the same count of
    /// steps to end in; a scope catches it once a turn, so a catch leading
    /// back into the loop is thrown past, to the scope around it, and the
    /// turn ends.
    pub(super) fn run(&mut self, now: i128) {
        let mut steps = 0;
        let mut looped = Vec::new();
        while let Some(index) = self.ready() {
            steps += 1;
            if steps > MOST_STEPS {
                let node = self.state.tokens[index].at;
                let reason = format!("its flows ran {MOST_STEPS} steps without waiting");
                looped.extend(self.throw_past(&looped, node, LOOPS, &reason));
                steps = 0;
                continue;
            }
            self.stand(index, now);
        }
    }

    fn ready(&self) -> Option<usize> {
        self.state
            .tokens
            .iter()
            .position(|token| token.standing == Standing::Ready)
    }

    /// The step the flow at `index` stands on, taken.
    fn stand(&mut self, index: usize, now: i128) {
        let node = self.state.tokens[index].at;
        match self.step(node) {
            Step::Start { next } | Step::Publish { next } => {
                if matches!(self.step(node), Step::Publish { .. }) {
                    let message = self.state.message.unwrap_or_default();
                    self.acts.push(Act::Publish { message });
                }
                self.go(index, *next, now);
            }
            Step::Keep { values, next } => self.keep((index, node), values, *next),
            Step::Call { work, .. } => {
                let Some(work) = self.resolved(node, work) else {
                    return;
                };
                self.state.tokens[index].standing = Standing::Work;
                let message = self.state.message.unwrap_or_default();
                self.acts.push(Act::Work {
                    node,
                    work,
                    message,
                });
            }
            Step::Wait { .. } => self.state.tokens[index].standing = Standing::Message,
            Step::Batch { within, .. } => {
                self.state.tokens[index].standing = Standing::Message;
                if let Some(due) = *within {
                    self.timer(Owner::Node(node), due, now);
                }
            }
            Step::Timer { due, .. } => {
                self.state.tokens[index].standing = Standing::Timer;
                self.timer(Owner::Node(node), *due, now);
            }
            Step::Decide {
                branches,
                otherwise,
            } => self.decide(index, node, branches, *otherwise, now),
            Step::Fork { next } => {
                let mut leads = next.iter().copied();
                if let Some(first) = leads.next() {
                    self.go(index, first, now);
                }
                for lead in leads {
                    self.add(lead, now);
                }
            }
            Step::Join { from, next } => {
                self.state.tokens.remove(index);
                let arrived = self.joined(node);
                if arrived >= *from {
                    self.state.joins.retain(|(join, _)| *join != node);
                    self.add(*next, now);
                }
            }
            Step::End { ending } => self.end(index, node, ending),
        }
    }

    /// The set the step at `node` takes its Message by.
    fn set_of(&self, node: u32) -> Option<u32> {
        self.program.node(node).and_then(|node| node.set)
    }

    /// Whether the step at `node` takes `arrival`: it follows no set, or
    /// the Message has a key in its set, the Instance's key where it has
    /// one.
    fn fits(&self, node: u32, arrival: &Arrival) -> bool {
        let Some(set) = self.set_of(node) else {
            return true;
        };
        let Some((_, key)) = arrival.keys.iter().find(|(known, _)| *known == set) else {
            return false;
        };
        self.state.key(set).is_none_or(|kept| kept == key)
    }

    /// The Instance's key in the set the step at `node` follows, taken from
    /// `arrival` where it had none: the set initialized.
    fn taken(&mut self, node: u32, arrival: &Arrival) {
        let Some(set) = self.set_of(node) else {
            return;
        };
        if self.state.key(set).is_some() {
            return;
        }
        if let Some((_, key)) = arrival.keys.iter().find(|(known, _)| *known == set) {
            self.state.keys.push((set, key.clone()));
        }
    }

    /// `arrival` the Message the Instance works on now, its values read
    /// replacing the last Message's; the Instance's own values stay.
    fn current(&mut self, arrival: &Arrival) {
        self.state.message = Some(arrival.message);
        self.state.read.clone_from(&arrival.values);
    }

    /// The step at `node`, borrowed from the program, never the turn: a
    /// flow's end where there is none.
    fn step(&self, node: u32) -> &'a Step {
        static FLOW_END: Step = Step::End {
            ending: Ending::Flow,
        };
        let program = self.program;
        program.node(node).map_or(&FLOW_END, |node| &node.step)
    }

    fn id(&self, node: u32) -> &str {
        self.program.node(node).map_or("?", |node| node.id.as_str())
    }

    /// The Instance as the turn left it, and what the runtime carries out:
    /// a scope's timer stopped where no flow stands in it any more, and
    /// the Instance ended where no flow is left.
    ///
    /// # Errors
    /// A count the Instance keeps passed what it holds as the turn ran; the
    /// turn is not written back.
    pub(super) fn finish(mut self) -> Result<(Instance, Vec<Act>), Refused> {
        if let Some(refused) = self.refused {
            return Err(refused);
        }
        let program = self.program;
        let tokens = &self.state.tokens;
        self.state.timers.retain(|timer| match timer.owner {
            Owner::Scope(scope) => tokens
                .iter()
                .any(|token| program.scopes_of(token.at).contains(&scope)),
            Owner::Node(_) => true,
        });
        if self.state.ended.is_none() && self.state.tokens.is_empty() {
            self.state.ended = Some(Outcome::Completed);
        }
        if let Some(ended) = &self.state.ended {
            self.acts.push(Act::Ended(ended.clone()));
        }
        Ok((self.state, self.acts))
    }
}
