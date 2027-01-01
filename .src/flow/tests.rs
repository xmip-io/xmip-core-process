//! The engine's turns, over programs built by hand: every step, scope and
//! refusal, and the forms they cross in.

#[cfg(test)]
use super::*;
use crate::form::{self, read_acts, read_turn, write_acts, write_turn};
use crate::instance::{Owner, Standing};
use crate::program::{Branch, Call, Catch, Due, Ending, Keep, Node, Scope, Timeout};
use std::assert_matches;

mod ending;

const SECOND: u64 = 1_000_000_000;

#[test]
fn rewriting_a_checkpoint_reuses_the_buffer_and_discards_old_batch_members() {
    let mut instance = Instance::new();
    instance.batch = (1..=4096).collect();
    let buffer = form::instance(&instance);
    let allocation = buffer.as_ptr();
    instance.batch.truncate(1);
    let next = form::rewrite_instance(&instance, buffer);
    assert_eq!(allocation, next.as_ptr());
    assert_eq!(next, form::written(&instance));
    assert_eq!(form::read::<Instance>(&next).expect("checkpoint"), instance);
}

fn node(id: &str, step: Step) -> Node {
    Node {
        id: id.to_string(),
        scope: None,
        set: None,
        step,
    }
}

fn scoped(mut node: Node, scope: u32) -> Node {
    node.scope = Some(scope);
    node
}

fn call(unit: &str) -> Work {
    Work::Unit(Call {
        module: "orders".into(),
        unit: unit.into(),
        settings: Vec::new(),
    })
}

fn end() -> Step {
    Step::End {
        ending: Ending::Flow,
    }
}

fn program(nodes: Vec<Node>, scopes: Vec<Scope>) -> Compiled {
    kept(nodes, scopes, &[])
}

/// A program keeping `values` of its own.
fn kept(nodes: Vec<Node>, scopes: Vec<Scope>, values: &[&str]) -> Compiled {
    Compiled::new(Program {
        name: "Orders".into(),
        nodes,
        scopes,
        starts: vec![0],
        sets: vec!["Order".into()],
        values: values.iter().map(|value| (*value).to_string()).collect(),
    })
    .expect("the program should hold together")
}

fn arrival(message: u128, values: &[(&str, &str)]) -> Event {
    Event::Arrived(Arrival {
        message,
        values: values
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        keys: Vec::new(),
    })
}

/// A Message whose key in set 0 is `key`.
fn keyed(message: u128, key: &str) -> Event {
    Event::Arrived(Arrival {
        message,
        values: Vec::new(),
        keys: vec![(0, key.to_string())],
    })
}

fn done(node: u32, made: &[u128]) -> Event {
    Event::Done {
        node,
        made: made
            .iter()
            .map(|message| Arrival {
                message: *message,
                values: Vec::new(),
                keys: Vec::new(),
            })
            .collect(),
    }
}

#[test]
fn a_start_initializes_its_set_and_a_wait_takes_only_a_message_of_that_key() {
    let mut start = node("start", Step::Start { next: 1 });
    start.set = Some(0);
    let mut wait = node("Invoice", Step::Wait { next: 2 });
    wait.set = Some(0);
    let flow = program(vec![start, wait, node("end", end())], Vec::new());
    let mut instance = Instance::new();
    assert_matches!(
        flow.advance(&mut instance, &arrival(1, &[]), 0),
        Err(Refused::Unfit(_))
    );
    flow.advance(&mut instance, &keyed(1, "A1"), 0)
        .expect("the arrival should start the instance");
    assert_eq!(instance.key(0), Some("A1"));
    assert_eq!(
        flow.advance(&mut instance, &keyed(2, "B7"), 0),
        Err(Refused::NotWaiting)
    );
    let acts = flow
        .advance(&mut instance, &keyed(3, "A1"), 0)
        .expect("the keyed arrival should reach its instance");
    assert_eq!(acts, vec![Act::Ended(Outcome::Completed)]);
}

#[test]
fn a_call_then_a_publish_completes_in_two_turns() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Check",
                Step::Call {
                    work: call("Check"),
                    next: 2,
                },
            ),
            node("Send", Step::Publish { next: 3 }),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    let acts = flow
        .advance(&mut instance, &arrival(7, &[]), 0)
        .expect("the arrival should start the instance");
    assert_matches!(
        acts.as_slice(),
        [Act::Work {
            node: 1,
            message: 7,
            ..
        }],
        "{acts:?}"
    );
    let acts = flow
        .advance(&mut instance, &done(1, &[8]), 0)
        .expect("the done work should move the instance on");
    assert_eq!(
        acts,
        vec![Act::Publish { message: 8 }, Act::Ended(Outcome::Completed)]
    );
    assert_eq!(instance.turns, 2);
    assert_eq!(
        flow.advance(&mut instance, &Event::Due, 0),
        Err(Refused::Ended)
    );
}

#[test]
fn a_wait_takes_the_next_message_and_one_nothing_waits_for_is_refused() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node("Invoice", Step::Wait { next: 2 }),
            node("Send", Step::Publish { next: 3 }),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    let started = flow
        .advance(&mut instance, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    assert_eq!(started, [] as [Act; 0]);
    assert!(instance.waits_for_a_message());
    let acts = flow
        .advance(&mut instance, &arrival(2, &[]), 0)
        .expect("the awaited arrival should be taken");
    assert_eq!(acts[0], Act::Publish { message: 2 });
    let mut busy = Instance::new();
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Later",
                Step::Timer {
                    due: Due::After { nanos: SECOND },
                    next: 2,
                },
            ),
            node("end", end()),
        ],
        Vec::new(),
    );
    flow.advance(&mut busy, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    let before = busy.clone();
    assert_eq!(
        flow.advance(&mut busy, &arrival(2, &[]), 0),
        Err(Refused::NotWaiting)
    );
    assert_eq!(busy, before, "a refused turn leaves the Instance as it was");
}

#[test]
fn a_decision_takes_the_first_branch_that_holds_else_its_default_else_throws() {
    let decide = |otherwise| {
        program(
            vec![
                node("start", Step::Start { next: 1 }),
                node(
                    "Big?",
                    Step::Decide {
                        branches: vec![Branch {
                            condition: "message.Amount > 1000".into(),
                            next: 2,
                        }],
                        otherwise,
                    },
                ),
                node("Approve", Step::Publish { next: 3 }),
                node("end", end()),
            ],
            Vec::new(),
        )
    };
    let mut big = Instance::new();
    let acts = decide(None)
        .advance(&mut big, &arrival(1, &[("message.Amount", "5000")]), 0)
        .expect("the decision should run");
    assert_eq!(acts[0], Act::Publish { message: 1 });
    let mut small = Instance::new();
    let acts = decide(Some(3))
        .advance(&mut small, &arrival(1, &[("message.Amount", "5")]), 0)
        .expect("the decision should run");
    assert_eq!(acts, vec![Act::Ended(Outcome::Completed)]);
    let mut none = Instance::new();
    let acts = decide(None)
        .advance(&mut none, &arrival(1, &[]), 0)
        .expect("the decision should run");
    let [Act::Ended(Outcome::Failed { code, .. })] = acts.as_slice() else {
        panic!("{acts:?}");
    };
    assert_eq!(code, NO_BRANCH);
}

#[test]
fn a_fork_runs_both_flows_and_the_join_goes_on_once_both_arrived() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node("fork", Step::Fork { next: vec![2, 3] }),
            node(
                "A",
                Step::Call {
                    work: call("A"),
                    next: 4,
                },
            ),
            node(
                "B",
                Step::Call {
                    work: call("B"),
                    next: 4,
                },
            ),
            node("join", Step::Join { from: 2, next: 5 }),
            node("Send", Step::Publish { next: 6 }),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    let acts = flow
        .advance(&mut instance, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    assert_eq!(acts.len(), 2, "both flows ask for their work: {acts:?}");
    let acts = flow
        .advance(&mut instance, &done(2, &[2]), 0)
        .expect("the first answer should advance the instance");
    assert!(acts.is_empty(), "the join waits: {acts:?}");
    let acts = flow
        .advance(&mut instance, &done(3, &[3]), 0)
        .expect("the second answer should advance the instance");
    assert_eq!(acts[0], Act::Publish { message: 3 });
    assert_eq!(acts[1], Act::Ended(Outcome::Completed));
}

#[test]
fn a_timer_is_due_in_the_ledger_and_wakes_its_flow_once_due() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Later",
                Step::Timer {
                    due: Due::After { nanos: SECOND },
                    next: 2,
                },
            ),
            node("Send", Step::Publish { next: 3 }),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    flow.advance(&mut instance, &arrival(1, &[]), 100)
        .expect("the arrival should start the instance");
    assert_eq!(instance.next_due(), Some(100 + i128::from(SECOND)));
    let early = flow
        .advance(&mut instance, &Event::Due, 50)
        .expect("a turn before the timer is due should be answered");
    assert_eq!(early, [] as [Act; 0]);
    let acts = flow
        .advance(&mut instance, &Event::Due, 100 + i128::from(SECOND))
        .expect("the timer's turn should advance the instance");
    assert_eq!(acts[0], Act::Publish { message: 1 });
}

#[test]
fn a_boundary_timer_interrupts_its_wait_and_leads_on() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            scoped(node("Invoice", Step::Wait { next: 2 }), 0),
            node("Send", Step::Publish { next: 3 }),
            node("end", end()),
            node(
                "Late",
                Step::End {
                    ending: Ending::Error {
                        code: "late".into(),
                    },
                },
            ),
        ],
        vec![Scope {
            id: "Invoice".into(),
            parent: None,
            catches: Vec::new(),
            timeout: Some(Timeout {
                due: Due::After { nanos: SECOND },
                next: 4,
            }),
        }],
    );
    let mut instance = Instance::new();
    flow.advance(&mut instance, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    assert_eq!(instance.timers[0].owner, Owner::Scope(0));
    let acts = flow
        .advance(&mut instance, &Event::Due, i128::from(SECOND))
        .expect("the timer's turn should advance the instance");
    let [Act::Ended(Outcome::Failed { code, .. })] = acts.as_slice() else {
        panic!("{acts:?}");
    };
    assert_eq!(code, "late");
    let mut answered = Instance::new();
    flow.advance(&mut answered, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    flow.advance(&mut answered, &arrival(2, &[]), 0)
        .expect("the answer in time should advance the instance");
    assert!(
        answered.timers.is_empty(),
        "leaving the scope stops its timer"
    );
}

#[test]
fn an_error_boundary_catches_a_failed_call_by_its_code_as_try_and_catch() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            scoped(
                node(
                    "Charge",
                    Step::Call {
                        work: call("Charge"),
                        next: 2,
                    },
                ),
                0,
            ),
            node("end", end()),
            node("Refund", Step::Publish { next: 2 }),
        ],
        vec![Scope {
            id: "Charge".into(),
            parent: None,
            catches: vec![Catch {
                code: Some("declined".into()),
                next: 3,
            }],
            timeout: None,
        }],
    );
    let threw = |code: &str| Event::Threw {
        node: 1,
        code: code.into(),
        reason: "the card".into(),
    };
    let mut caught = Instance::new();
    flow.advance(&mut caught, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    let acts = flow
        .advance(&mut caught, &threw("declined"), 0)
        .expect("the declined error should be caught");
    assert_eq!(
        acts,
        vec![Act::Publish { message: 1 }, Act::Ended(Outcome::Completed)]
    );
    let mut uncaught = Instance::new();
    flow.advance(&mut uncaught, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    let acts = flow
        .advance(&mut uncaught, &threw("offline"), 0)
        .expect("the thrown error should be answered");
    assert_matches!(
        acts.as_slice(),
        [Act::Ended(Outcome::Failed { .. })],
        "{acts:?}"
    );
}

#[test]
fn checkpoint_members_stream_on_count_or_timeout_and_restore_after_partial_consumption() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Collect",
                Step::Batch {
                    most: 129,
                    within: Some(Due::After { nanos: SECOND }),
                    next: 2,
                },
            ),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut full = Instance::new();
    flow.advance(&mut full, &arrival(1, &[]), 0).expect("start");
    let mut bytes = form::instance(&full);
    for id in 2..=129 {
        let (mut saved, mut current) = form::Checkpoint::open(bytes).expect("checkpoint");
        assert_eq!(current.batch, Vec::<u128>::new());
        let next = arrival(id, &[]);
        let acts = flow
            .advance_checkpoint(&mut current, &mut saved, &next, 0)
            .expect("append");
        assert_eq!(current.batch, vec![id]);
        assert_eq!(acts, flow.advance(&mut full, &next, 0).expect("reference"));
        bytes = saved.finish(&current);
        assert_eq!(bytes, form::instance(&full));
    }
    for (event, last) in [(Event::Due, 129), (arrival(130, &[]), 130)] {
        let (mut saved, mut current) = form::Checkpoint::open(bytes.clone()).expect("read");
        let acts = flow
            .advance_checkpoint(&mut current, &mut saved, &event, i128::from(SECOND))
            .expect("combine");
        let [Act::Combine { messages, .. }] = acts.as_slice() else {
            panic!("expected Combine")
        };
        assert!(saved.members().chain(messages.iter().copied()).eq(2..=last));
        let restored = saved.rollback().expect("restore");
        assert_eq!(saved.members().next(), Some(2));
        let again = saved.rollback().expect("retry");
        assert_eq!(again, restored);
        assert_eq!(saved.finish(&again), bytes);
    }
}

#[test]
fn a_waiting_batch_reuses_its_member_list_and_rejects_another_key_intact() {
    let mut start = node("start", Step::Start { next: 1 });
    start.set = Some(0);
    let mut batch = node(
        "Collect",
        Step::Batch {
            most: 4096,
            within: Some(Due::After { nanos: SECOND }),
            next: 2,
        },
    );
    batch.set = Some(0);
    let flow = program(vec![start, batch, node("end", end())], Vec::new());
    let mut instance = Instance::new();
    flow.advance(&mut instance, &keyed(1, "A"), 0)
        .expect("start");
    instance.batch.reserve(4096);
    let allocation = instance.batch.as_ptr();
    for id in 2..=4096 {
        let acts = flow
            .advance(&mut instance, &keyed(id, "A"), 0)
            .expect("append");
        assert_eq!(acts, Vec::<Act>::new());
        assert_eq!(instance.batch.as_ptr(), allocation);
    }
    let before = instance.clone();
    assert_eq!(
        flow.advance(&mut instance, &keyed(4097, "B"), 0),
        Err(Refused::NotWaiting)
    );
    assert_eq!(instance, before);
    assert_eq!(instance.batch.as_ptr(), allocation);
    let acts = flow
        .advance(&mut instance, &keyed(4097, "A"), 0)
        .expect("combine");
    let [Act::Combine { messages, .. }] = acts.as_slice() else {
        panic!("expected Combine")
    };
    assert_eq!(messages.as_ptr(), allocation);
    assert_eq!(instance.batch.capacity(), 0);
    assert_eq!(
        acts,
        [Act::Combine {
            node: 1,
            messages: (2..=4097).collect()
        }]
    );
}

#[test]
fn a_batch_combines_by_count_or_once_its_time_is_due() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Collect",
                Step::Batch {
                    most: 2,
                    within: Some(Due::After { nanos: SECOND }),
                    next: 2,
                },
            ),
            node("Send", Step::Publish { next: 3 }),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut counted = Instance::new();
    flow.advance(&mut counted, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    flow.advance(&mut counted, &arrival(2, &[]), 0)
        .expect("the first answer should advance the instance");
    let acts = flow
        .advance(&mut counted, &arrival(3, &[]), 0)
        .expect("the second answer should advance the instance");
    assert_eq!(
        acts,
        vec![Act::Combine {
            node: 1,
            messages: vec![2, 3]
        }]
    );
    let acts = flow
        .advance(&mut counted, &done(1, &[9]), 0)
        .expect("the combined work should advance the instance");
    assert_eq!(acts[0], Act::Publish { message: 9 });
    let mut timed = Instance::new();
    flow.advance(&mut timed, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    flow.advance(&mut timed, &arrival(2, &[]), 0)
        .expect("the first answer should advance the instance");
    let allocation = timed.batch.as_ptr();
    let early = flow
        .advance(&mut timed, &Event::Due, 1)
        .expect("before timeout");
    assert_eq!(early, Vec::<Act>::new());
    assert_eq!(timed.batch.as_ptr(), allocation);
    let acts = flow
        .advance(&mut timed, &Event::Due, i128::from(SECOND))
        .expect("the timer's turn should advance the instance");
    let [Act::Combine { messages, .. }] = acts.as_slice() else {
        panic!("expected timer Combine")
    };
    assert_eq!(messages.as_ptr(), allocation);
    assert_eq!(
        acts,
        vec![Act::Combine {
            node: 1,
            messages: vec![2]
        }]
    );
}

#[test]
fn a_debatch_publishes_every_part_and_goes_on() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Split",
                Step::Call {
                    work: Work::Debatch(Call {
                        module: "xmip".into(),
                        unit: "Split".into(),
                        settings: Vec::new(),
                    }),
                    next: 2,
                },
            ),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    flow.advance(&mut instance, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    assert!(flow.publishes_debatch(1));
    assert!(!flow.publishes_debatch(0));
    let mut streamed = instance.clone();
    let remaining = flow
        .advance(&mut streamed, &done(1, &[]), 0)
        .expect("streamed completion");
    let acts = flow
        .advance(&mut instance, &done(1, &[4, 5]), 0)
        .expect("the split work should advance the instance");
    assert_eq!(streamed, instance);
    assert_eq!(remaining, acts[2..]);
    assert_eq!(
        acts,
        vec![
            Act::Publish { message: 4 },
            Act::Publish { message: 5 },
            Act::Ended(Outcome::Completed)
        ]
    );
}

#[test]
fn a_program_that_does_not_hold_together_is_refused_naming_its_node() {
    let refused = Compiled::new(Program {
        name: "Broken".into(),
        nodes: vec![node("start", Step::Start { next: 9 })],
        scopes: Vec::new(),
        starts: vec![0],
        sets: Vec::new(),
        values: Vec::new(),
    })
    .expect_err("the program should be refused");
    assert!(
        refused[0].contains("'start' leads to node 9"),
        "{refused:?}"
    );
}

#[test]
fn every_form_reads_back_as_it_was_written() {
    let flow = program(
        vec![
            node("start", Step::Start { next: 1 }),
            scoped(
                node(
                    "Charge",
                    Step::Call {
                        work: call("Charge"),
                        next: 2,
                    },
                ),
                0,
            ),
            node("end", end()),
        ],
        vec![Scope {
            id: "Charge".into(),
            parent: None,
            catches: vec![Catch {
                code: None,
                next: 2,
            }],
            timeout: Some(Timeout {
                due: Due::At { unix_nanos: 5 },
                next: 2,
            }),
        }],
    );
    let bytes = form::program(flow.program());
    assert_eq!(
        &form::read::<Program>(&bytes).expect("the written form should read back"),
        flow.program()
    );
    let mut instance = Instance::new();
    let event = arrival(1, &[("message.OrderNo", "A1")]);
    let acts = flow
        .advance(&mut instance, &event, 3)
        .expect("the arrival should start the instance");
    assert_eq!(instance.tokens[0].standing, Standing::Work);
    assert_eq!(
        form::read::<Instance>(&form::instance(&instance))
            .expect("the written form should read back"),
        instance
    );
    let (read, again, now) =
        read_turn(&write_turn(&instance, &event, 3)).expect("the written form should read back");
    assert_eq!((read, again, now), (instance.clone(), event, 3));
    let answer = Ok((instance, acts));
    assert_eq!(
        read_acts(&write_acts(&answer)).expect("the written form should read back"),
        answer
    );
    let refused = Err(Refused::Unfit("why".into()));
    assert_eq!(
        read_acts(&write_acts(&refused)).expect("the written form should read back"),
        refused
    );
    let mut later = form::program(flow.program());
    later[0] = form::FORM_VERSION + 1;
    assert!(
        form::read::<Program>(&later).is_err(),
        "another version is refused"
    );
}

/// Keep `value` = `from`, the value numbered in [`kept`]'s list.
fn keeping(values: &[(u32, &str)], next: u32) -> Step {
    Step::Keep {
        values: values
            .iter()
            .map(|(value, from)| Keep {
                value: *value,
                from: (*from).to_string(),
            })
            .collect(),
        next,
    }
}

/// An order delivered in parts: the start keeps what was ordered, each
/// delivery the wait takes adds to what was delivered, and the decision
/// loops back to the wait until every line is delivered (open problems 191
/// and 194).
fn in_parts() -> Compiled {
    kept(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Note the order",
                keeping(&[(0, "message.Quantity"), (1, "0")], 2),
            ),
            node("Wait for a delivery", Step::Wait { next: 3 }),
            node(
                "Count it",
                keeping(&[(1, "workprocess.Delivered + message.Quantity")], 4),
            ),
            node(
                "All delivered?",
                Step::Decide {
                    branches: vec![Branch {
                        condition: "workprocess.Delivered >= workprocess.Ordered as f64".into(),
                        next: 5,
                    }],
                    otherwise: Some(2),
                },
            ),
            node("Confirm", Step::Publish { next: 6 }),
            node("end", end()),
        ],
        Vec::new(),
        &["Ordered", "Delivered"],
    )
}

#[test]
fn values_the_instance_keeps_outlast_every_message_a_wait_takes() {
    let flow = in_parts();
    assert_eq!(
        flow.declared().reads,
        ["message.Quantity"],
        "its own values are never read of a Message"
    );
    let mut instance = Instance::new();
    flow.advance(&mut instance, &arrival(1, &[("message.Quantity", "3")]), 0)
        .expect("the arrival should start the instance");
    assert_eq!(instance.value("Ordered"), Some("3"));
    assert_eq!(instance.value("Delivered"), Some("0"));
    let acts = flow
        .advance(&mut instance, &arrival(2, &[("message.Quantity", "1")]), 0)
        .expect("a part arrival should advance the instance");
    assert!(acts.is_empty(), "it loops back to its wait: {acts:?}");
    assert!(instance.waits_for_a_message());
    assert_eq!(instance.value("Delivered"), Some("1"));
    assert_eq!(
        instance.read_value("message.Quantity"),
        Some("1"),
        "the Message's own"
    );
    assert_eq!(
        instance.value("Ordered"),
        Some("3"),
        "kept across the Message"
    );
    let acts = flow
        .advance(&mut instance, &arrival(3, &[("message.Quantity", "2")]), 0)
        .expect("the rest arrival should advance the instance");
    assert_eq!(
        acts,
        vec![Act::Publish { message: 3 }, Act::Ended(Outcome::Completed)]
    );
    assert_eq!(instance.value("Delivered"), Some("3"));
}

#[test]
fn nine_delivered_of_ten_ordered_is_not_every_line() {
    let flow = in_parts();
    let mut instance = Instance::new();
    flow.advance(&mut instance, &arrival(1, &[("message.Quantity", "10")]), 0)
        .expect("the arrival should start the instance");
    let acts = flow
        .advance(&mut instance, &arrival(2, &[("message.Quantity", "9")]), 0)
        .expect("a part arrival should advance the instance");
    assert!(acts.is_empty(), "it waits for the tenth: {acts:?}");
    let acts = flow
        .advance(&mut instance, &arrival(3, &[("message.Quantity", "1")]), 0)
        .expect("the rest arrival should advance the instance");
    assert_eq!(
        acts,
        vec![Act::Publish { message: 3 }, Act::Ended(Outcome::Completed)]
    );
}

#[test]
fn a_value_that_cannot_be_computed_throws_no_value_naming_the_step_and_why() {
    let flow = in_parts();
    let mut instance = Instance::new();
    let acts = flow
        .advance(&mut instance, &arrival(1, &[]), 0)
        .expect("the thrown error should be answered");
    let [Act::Ended(Outcome::Failed { code, reason })] = acts.as_slice() else {
        panic!("{acts:?}");
    };
    assert_eq!(code, NO_VALUE);
    assert!(
        reason.contains("'Note the order' cannot keep Ordered")
            && reason.contains("the current Message carries no message.Quantity"),
        "{reason}"
    );
}

#[test]
fn a_program_keeping_what_it_does_not_declare_or_declaring_twice_is_refused() {
    let refused = Compiled::new(Program {
        name: "Broken".into(),
        nodes: vec![
            node("start", keeping(&[(2, "1"), (0, "message.Amount >")], 1)),
            node("end", end()),
        ],
        scopes: Vec::new(),
        starts: vec![0],
        sets: Vec::new(),
        values: vec!["Ordered".into(), "Ordered".into()],
    })
    .expect_err("the program should be refused");
    for said in [
        "'start' keeps a value the design does not declare",
        "'start' keeps a value that",
        "the value 'Ordered' is declared twice",
    ] {
        assert!(refused.iter().any(|one| one.contains(said)), "{refused:?}");
    }
}

#[test]
fn an_instance_with_values_and_history_and_a_keep_read_back_as_written() {
    let flow = in_parts();
    let bytes = form::program(flow.program());
    assert_eq!(
        &form::read::<Program>(&bytes).expect("the written form should read back"),
        flow.program()
    );
    let mut instance = Instance::new();
    flow.advance(&mut instance, &arrival(1, &[("message.Quantity", "3")]), 0)
        .expect("the arrival should start the instance");
    instance.handled(crate::instance::Handled {
        at_unix_nanos: 7,
        what: crate::instance::Handling::Started,
        message: 1,
        journey: 11,
    });
    assert_eq!(
        form::read::<Instance>(&form::instance(&instance))
            .expect("the written form should read back"),
        instance
    );
}

#[test]
fn a_count_past_what_it_holds_refuses_the_turn_and_leaves_the_instance_as_it_was() {
    let refused = |flow: &Compiled, instance: &mut Instance, event: &Event| {
        let before = instance.clone();
        let answer = flow.advance(instance, event, 0);
        assert_eq!(
            *instance, before,
            "a refused turn leaves the Instance as it was"
        );
        let Err(Refused::Unfit(why)) = answer else {
            panic!("{answer:?}");
        };
        why
    };
    let waiting = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node("Invoice", Step::Wait { next: 2 }),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    waiting
        .advance(&mut instance, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    instance.turns = u64::MAX;
    let why = refused(&waiting, &mut instance, &arrival(2, &[]));
    assert!(why.contains("every turn"), "{why}");
    let timed = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node(
                "Later",
                Step::Timer {
                    due: Due::After { nanos: SECOND },
                    next: 2,
                },
            ),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    instance.next_timer = u64::MAX;
    let why = refused(&timed, &mut instance, &arrival(1, &[]));
    assert!(why.contains("every timer"), "{why}");
    let joining = program(
        vec![
            node("start", Step::Start { next: 1 }),
            node("fork", Step::Fork { next: vec![2, 3] }),
            node(
                "A",
                Step::Call {
                    work: call("A"),
                    next: 4,
                },
            ),
            node(
                "B",
                Step::Call {
                    work: call("B"),
                    next: 4,
                },
            ),
            node("join", Step::Join { from: 2, next: 5 }),
            node("end", end()),
        ],
        Vec::new(),
    );
    let mut instance = Instance::new();
    joining
        .advance(&mut instance, &arrival(1, &[]), 0)
        .expect("the arrival should start the instance");
    instance.joins.push((4, u32::MAX));
    let why = refused(&joining, &mut instance, &done(2, &[2]));
    assert!(why.contains("'join'"), "{why}");
}
