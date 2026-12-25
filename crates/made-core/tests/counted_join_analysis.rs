//! `steps_completed:n` counts the steps of the state a transition
//! leaves, so an `n` above that number can never be met.

use made_core::entities::CeremonyDefinitionDraft;
use made_core::error::DomainError;
use made_core::value_objects::{
    CeremonyGuard, CeremonyName, CeremonyRole, CeremonyState, CeremonyStep, CeremonyTransition,
    CeremonyValidationLocus, CeremonyVersion, GuardCondition, GuardName, JoinStepCount,
    RetryPolicy, RoleAction, RoleId, StateExecution, StateId, StepHandlerConfig, StepHandlerKind,
    StepId, TransitionTrigger,
};

/// `WORK` runs `a` and `b`; `LATER` runs `c`. Only the exit of `WORK`
/// is counted.
fn draft(execution: StateExecution, required: u32) -> CeremonyDefinitionDraft {
    let state = |name: &str| StateId::new(name).unwrap();
    let join = GuardName::new("join").unwrap();
    let steps = [("a", "WORK"), ("b", "WORK"), ("c", "LATER")].map(|(name, state_name)| {
        CeremonyStep::new(
            StepId::new(name).unwrap(),
            state(state_name),
            StepHandlerKind::new("host_callback").unwrap(),
            StepHandlerConfig::empty(),
            RetryPolicy::default(),
            None,
        )
    });
    let edges = [
        ("WORK", "LATER", "worked", vec![join.clone()]),
        ("LATER", "DONE", "finish", vec![]),
    ]
    .map(|(from, to, trigger, guards)| {
        CeremonyTransition::new(
            state(from),
            state(to),
            TransitionTrigger::new(trigger).unwrap(),
            guards,
        )
        .unwrap()
    });
    let mut roles = steps
        .iter()
        .map(|step| {
            CeremonyRole::new(
                RoleId::new(step.id().as_str()).unwrap(),
                vec![RoleAction::step(step.id().clone())],
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    roles.push(
        CeremonyRole::new(
            RoleId::new("driver").unwrap(),
            edges
                .iter()
                .map(|edge| RoleAction::transition(edge.trigger().clone())),
        )
        .unwrap(),
    );
    CeremonyDefinitionDraft::new(
        CeremonyName::new("counted_join").unwrap(),
        CeremonyVersion::v1(),
        None,
        vec![],
        vec![],
        vec![
            CeremonyState::initial(state("WORK")).with_execution(execution),
            CeremonyState::intermediate(state("LATER")),
            CeremonyState::terminal(state("DONE")),
        ],
        edges.to_vec(),
        steps.to_vec(),
        vec![CeremonyGuard::new(
            join,
            GuardCondition::StepsCompleted(JoinStepCount::new(required).unwrap()),
        )],
        roles,
    )
}

#[test]
fn a_count_above_the_steps_of_the_source_state_cannot_be_published() {
    for execution in [StateExecution::Sequential, StateExecution::Concurrent] {
        let draft = draft(execution, 3);
        let report = draft.analyze();
        let errors = report.errors().collect::<Vec<_>>();

        assert_eq!(errors.len(), 1, "{execution:?}: {errors:?}");
        assert_eq!(
            errors[0].locus(),
            &CeremonyValidationLocus::guard(GuardName::new("join").unwrap())
        );
        let expected = DomainError::OutOfRange {
            field: "join_step_count",
            value: 3.0,
            min: 1.0,
            max: 2.0,
        };
        assert_eq!(errors[0].defect(), &expected);
        assert_eq!(draft.publish().unwrap_err(), expected);
    }
}

#[test]
fn a_count_the_source_state_can_reach_still_publishes() {
    for execution in [StateExecution::Sequential, StateExecution::Concurrent] {
        for required in [1, 2] {
            draft(execution, required)
                .publish()
                .expect("a reachable count publishes");
        }
    }
}
