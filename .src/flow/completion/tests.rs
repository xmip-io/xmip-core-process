use super::*;
use crate::flow::{Arrival, Compiled, Event, Flow};
use crate::program::{Due, Node};

fn terminal() -> (Compiled, Instance) {
    let node = |id: &str, step| Node {
        id: id.into(),
        scope: None,
        set: None,
        step,
    };
    let flow = Compiled::new(Program {
        name: "Terminal timer".into(),
        starts: vec![0],
        sets: Vec::new(),
        values: Vec::new(),
        scopes: Vec::new(),
        nodes: vec![
            node("Start", Step::Start { next: 1 }),
            node(
                "Wait",
                Step::Timer {
                    due: Due::After { nanos: 100 },
                    next: 2,
                },
            ),
            node(
                "End",
                Step::End {
                    ending: Ending::Flow,
                },
            ),
        ],
    })
    .expect("valid terminal timer");
    let mut instance = Instance::new();
    flow.advance(
        &mut instance,
        &Event::Arrived(Arrival {
            message: 1,
            values: Vec::new(),
            keys: Vec::new(),
        }),
        10,
    )
    .expect("start timer");
    (flow, instance)
}

#[test]
fn a_terminal_timer_predicts_the_actual_finishing_turn_without_mutation() {
    let (flow, mut instance) = terminal();
    let before = instance.clone();
    assert_eq!(flow.expected_completion(&instance, 50), Some(110));
    assert_eq!(instance, before);
    flow.advance(&mut instance, &Event::Due, 110)
        .expect("finish");
    assert_eq!(instance.ended, Some(crate::instance::Outcome::Completed));
    assert_eq!(flow.expected_completion(&instance, 110), None);
}

#[test]
fn unfinished_external_work_overdue_timers_and_boundary_timers_are_unknown() {
    let (mut flow, mut instance) = terminal();
    assert_eq!(flow.expected_completion(&instance, 110), None);
    flow.program.nodes[2].step = Step::Wait { next: 2 };
    assert_eq!(flow.expected_completion(&instance, 50), None);
    flow.program.nodes[2].step = Step::End {
        ending: Ending::Flow,
    };
    instance.timers[0].owner = Owner::Scope(0);
    assert_eq!(flow.expected_completion(&instance, 50), None);
    instance.timers[0].owner = Owner::Node(1);
    instance.tokens[0].standing = Standing::Work;
    assert_eq!(flow.expected_completion(&instance, 50), None);
}
