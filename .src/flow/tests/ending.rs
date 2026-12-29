//! Turns that must end: a loop its own scope catches, and flows meeting at
//! one timer.

use super::*;

/// A loop of two steps in scope 0, whose catch-all leads to `catch`.
fn looping(catch: u32, outer: Option<u32>) -> Compiled {
    let mut scopes = vec![Scope {
        id: "Retry".into(),
        parent: None,
        catches: vec![Catch {
            code: None,
            next: catch,
        }],
        timeout: None,
    }];
    if let Some(next) = outer {
        let around = Scope {
            id: "Around".into(),
            parent: None,
            catches: vec![Catch { code: None, next }],
            timeout: None,
        };
        scopes[0].parent = Some(0);
        scopes.insert(0, around);
    }
    let inner = u32::from(outer.is_some());
    let turn = |next| Step::Decide {
        branches: Vec::new(),
        otherwise: Some(next),
    };
    program(
        vec![
            node("start", Step::Start { next: 1 }),
            scoped(node("One", turn(2)), inner),
            scoped(node("Other", turn(1)), inner),
            node("Tell", Step::Publish { next: 4 }),
            node("end", end()),
        ],
        scopes,
    )
}

fn started(flow: &Compiled) -> Vec<Act> {
    flow.advance(&mut Instance::new(), &arrival(1, &[]), 0)
        .expect("the arrival should start the instance")
}

#[test]
fn a_loop_whose_catch_leads_back_into_its_scope_is_thrown_past_it() {
    let acts = started(&looping(1, None));
    let [Act::Ended(Outcome::Failed { code, .. })] = acts.as_slice() else {
        panic!("the Instance should fail: {acts:?}");
    };
    assert_eq!(code, LOOPS);
    let told = [Act::Publish { message: 1 }, Act::Ended(Outcome::Completed)];
    assert_eq!(started(&looping(1, Some(3))), told, "the scope around it");
    assert_eq!(started(&looping(3, None)), told, "a catch leading out");
}

/// Two flows of a fork through `step`, node 2, to the Join after it.
fn forked(step: Step) -> Compiled {
    program(
        vec![
            node("start", Step::Start { next: 1 }),
            node("fork", Step::Fork { next: vec![2, 2] }),
            node("Meet", step),
            node("join", Step::Join { from: 2, next: 4 }),
            node("end", end()),
        ],
        Vec::new(),
    )
}

#[test]
fn every_flow_waiting_at_one_timer_or_batch_is_woken_by_it() {
    let due = Due::After { nanos: SECOND };
    let second = i128::from(SECOND);
    let ended = [Act::Ended(Outcome::Completed)];
    let batch = || Step::Batch {
        most: 9,
        within: Some(due),
        next: 3,
    };
    for step in [Step::Timer { due, next: 3 }, batch()] {
        let flow = forked(step);
        let mut instance = Instance::new();
        flow.advance(&mut instance, &arrival(1, &[]), 0)
            .expect("the arrival should start the instance");
        let acts = flow
            .advance(&mut instance, &Event::Due, second)
            .expect("the timer should wake them");
        assert_eq!(acts, ended);
    }

    let flow = forked(batch());
    let mut instance = Instance::new();
    for message in [1, 2] {
        flow.advance(&mut instance, &arrival(message, &[]), 0)
            .expect("the Message should be taken");
    }
    let acts = flow
        .advance(&mut instance, &Event::Due, second)
        .expect("the time should combine what came");
    assert_matches!(acts.as_slice(), [Act::Combine { node: 2, .. }]);
    flow.advance(&mut instance, &done(2, &[3]), second)
        .expect("the combined Message should be taken");
    assert_eq!(
        instance.next_due(),
        Some(2 * second),
        "the other still waits"
    );
    let acts = flow
        .advance(&mut instance, &Event::Due, 2 * second)
        .expect("the time should wake the other");
    assert_eq!(acts, ended);
}
