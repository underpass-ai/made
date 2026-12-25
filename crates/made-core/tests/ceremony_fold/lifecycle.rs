use made_core::entities::ceremony_commands::{
    ApplyExecutionReceiptResult, ApplyStepResult, CancelCeremony, EnforceCeremonyDeadlines,
    PauseCeremony, ResumeCeremony, StartStep,
};
use made_core::entities::ceremony_events::{
    CeremonyCancelled, CeremonyCompleted, CeremonyPaused, ExecutionReceiptLinked,
};
use made_core::entities::{CeremonyCommand, CeremonyDefinition, CeremonyEvent, CeremonyInstance};
use made_core::error::DomainError;
use made_core::value_objects::{
    AuditActorKind, CeremonyEndReason, CeremonyLifecyclePhase, CeremonyTimeout, DurationMs,
    ExecutionOperationId, ExecutionReceiptId, ExecutionReceiptLink, ExecutionReceiptLinkKind,
    LifecycleReason, MaxParallel, StateTimeout, StepClaimFence, StepOutput, StepResult, StepStatus,
};

use super::fixture::{
    at, definition, guard, lease, opened, readiness, role, state, step, trigger, OPENED_AT,
};

fn apply(instance: &mut CeremonyInstance, events: &[CeremonyEvent]) {
    for event in events {
        instance.apply(event);
    }
}

fn claim_plan(instance: &mut CeremonyInstance) -> StepClaimFence {
    let definition = definition();
    let events = instance
        .decide(
            &CeremonyCommand::StartStep(StartStep {
                role_id: Some(role("facilitator")),
                step_id: step("plan"),
                lease: lease("accepted-before-pause", at(1)),
                now: at(1),
                max_parallel_ceiling: MaxParallel::SERVER_MAX,
                budget_reservation_id: None,
            }),
            &definition,
        )
        .unwrap();
    apply(instance, &events);
    instance.step_claim_fence(&step("plan")).unwrap()
}

fn timed_definition_with_alternate() -> CeremonyDefinition {
    let mut value = serde_json::to_value(definition()).unwrap();
    value["steps"]["plan"]["timeout"] = serde_json::json!(60_000);
    value["roles"]["alternate"] = serde_json::json!({
        "id": "alternate",
        "allowed_actions": [{"kind": "step", "value": "plan"}]
    });
    serde_json::from_value(value).unwrap()
}

fn start_plan_as(
    instance: &mut CeremonyInstance,
    definition: &CeremonyDefinition,
    role_id: &str,
    key: &str,
    minute: i64,
) -> StepClaimFence {
    let events = instance
        .decide(
            &CeremonyCommand::StartStep(StartStep {
                role_id: Some(role(role_id)),
                step_id: step("plan"),
                lease: lease(key, at(minute)),
                now: at(minute),
                max_parallel_ceiling: MaxParallel::SERVER_MAX,
                budget_reservation_id: None,
            }),
            definition,
        )
        .unwrap();
    apply(instance, &events);
    instance.step_claim_fence(&step("plan")).unwrap()
}

#[test]
fn pause_blocks_new_work_but_an_accepted_claim_can_complete() {
    let definition = definition();
    let mut instance = opened(&definition);
    let fence = claim_plan(&mut instance);

    let paused = instance
        .decide(
            &CeremonyCommand::PauseCeremony(PauseCeremony {
                reason: LifecycleReason::new("operator hold").unwrap(),
                now: at(2),
            }),
            &definition,
        )
        .unwrap();
    apply(&mut instance, &paused);
    assert_eq!(instance.lifecycle().phase(), CeremonyLifecyclePhase::Paused);

    let refused = instance
        .decide(
            &CeremonyCommand::StartStep(StartStep {
                role_id: Some(role("facilitator")),
                step_id: step("plan"),
                lease: lease("new-during-pause", at(3)),
                now: at(3),
                max_parallel_ceiling: MaxParallel::SERVER_MAX,
                budget_reservation_id: None,
            }),
            &definition,
        )
        .unwrap_err();
    assert!(matches!(
        refused,
        DomainError::LifecycleRefused {
            operation: "start_step",
            phase: CeremonyLifecyclePhase::Paused
        }
    ));

    let completed = instance
        .decide(
            &CeremonyCommand::ApplyStepResult(ApplyStepResult {
                step_id: step("plan"),
                claim_fence: fence,
                result: StepResult::completed(readiness(true)).unwrap(),
                now: at(3),
            }),
            &definition,
        )
        .unwrap();
    assert!(matches!(
        completed.first(),
        Some(CeremonyEvent::StepCompleted(_))
    ));
    apply(&mut instance, &completed);
    assert_eq!(
        instance.step_record(&step("plan")).unwrap().status(),
        StepStatus::Completed
    );

    let resumed = instance
        .decide(
            &CeremonyCommand::ResumeCeremony(ResumeCeremony { now: at(4) }),
            &definition,
        )
        .unwrap();
    apply(&mut instance, &resumed);
    assert_eq!(
        instance.lifecycle().phase(),
        CeremonyLifecyclePhase::Running
    );
}

#[test]
fn pause_accepts_a_direct_receipt_but_refuses_a_new_adoption() {
    let definition = definition();
    for (kind, accepted) in [
        (ExecutionReceiptLinkKind::Direct, true),
        (ExecutionReceiptLinkKind::Adopted, false),
    ] {
        let mut instance = opened(&definition);
        let fence = claim_plan(&mut instance);
        let paused = instance
            .decide(
                &CeremonyCommand::PauseCeremony(PauseCeremony {
                    reason: LifecycleReason::new("operator hold").unwrap(),
                    now: at(2),
                }),
                &definition,
            )
            .unwrap();
        apply(&mut instance, &paused);
        let record = instance.step_record(&step("plan")).unwrap();
        let operation_id = ExecutionOperationId::for_step(
            instance.id(),
            &step("plan"),
            record.state_visit(),
            record.state_iteration(),
            record.iteration(),
        );
        let producer_fence = match kind {
            ExecutionReceiptLinkKind::Direct => fence.clone(),
            ExecutionReceiptLinkKind::Adopted => StepClaimFence::new("9".repeat(64)).unwrap(),
        };
        let link = ExecutionReceiptLink::new(
            ExecutionReceiptId::for_operation(&operation_id),
            operation_id,
            producer_fence,
            fence.clone(),
            kind,
        )
        .unwrap();
        let result = instance.decide(
            &CeremonyCommand::ApplyExecutionReceiptResult(ApplyExecutionReceiptResult {
                step_id: step("plan"),
                claim_fence: fence,
                receipt_link: link,
                result: StepResult::completed(readiness(true)).unwrap(),
                now: at(3),
            }),
            &definition,
        );

        assert_eq!(result.is_ok(), accepted);
        if !accepted {
            assert!(matches!(
                result,
                Err(DomainError::LifecycleRefused {
                    operation: "adopt_execution_receipt",
                    ..
                })
            ));
        }
    }
}

#[test]
fn exact_completion_after_cancel_is_an_idempotent_observation_only() {
    let definition = definition();
    let mut instance = opened(&definition);
    let fence = claim_plan(&mut instance);
    let cancelled = instance
        .decide(
            &CeremonyCommand::CancelCeremony(CancelCeremony {
                reason: LifecycleReason::new("stop requested").unwrap(),
                now: at(2),
            }),
            &definition,
        )
        .unwrap();
    apply(&mut instance, &cancelled);

    let command = CeremonyCommand::ApplyStepResult(ApplyStepResult {
        step_id: step("plan"),
        claim_fence: fence.clone(),
        result: StepResult::completed(StepOutput::empty()).unwrap(),
        now: at(3),
    });
    let observed = instance.decide(&command, &definition).unwrap();
    assert!(matches!(
        observed.as_slice(),
        [CeremonyEvent::LateStepResultObserved(_)]
    ));
    apply(&mut instance, &observed);
    assert_eq!(
        instance.step_record(&step("plan")).unwrap().status(),
        StepStatus::InProgress
    );
    assert_eq!(instance.late_step_results().len(), 1);
    assert!(instance.decide(&command, &definition).unwrap().is_empty());

    let foreign = CeremonyCommand::ApplyStepResult(ApplyStepResult {
        step_id: step("plan"),
        claim_fence: StepClaimFence::new("0".repeat(64)).unwrap(),
        result: StepResult::completed(StepOutput::empty()).unwrap(),
        now: at(4),
    });
    assert!(instance.decide(&foreign, &definition).is_err());
    assert_eq!(
        instance.lifecycle().end_reason(),
        Some(CeremonyEndReason::Cancelled)
    );
}

#[test]
fn paused_ceremony_still_observes_the_earliest_absolute_deadline() {
    let definition = definition()
        .with_ceremony_timeout(CeremonyTimeout::new(DurationMs::from_millis(120_000)).unwrap())
        .with_state_timeout(StateTimeout::new(DurationMs::from_millis(60_000)).unwrap());
    let mut instance = CeremonyInstance::start(
        made_core::value_objects::CeremonyId::new("deadline-order").unwrap(),
        &definition,
        made_core::value_objects::CeremonyContext::empty(),
        OPENED_AT,
    )
    .unwrap();
    let paused = instance
        .decide(
            &CeremonyCommand::PauseCeremony(PauseCeremony {
                reason: LifecycleReason::new("wait").unwrap(),
                now: at(0),
            }),
            &definition,
        )
        .unwrap();
    apply(&mut instance, &paused);

    let events = instance
        .decide(
            &CeremonyCommand::EnforceCeremonyDeadlines(EnforceCeremonyDeadlines { now: at(2) }),
            &definition,
        )
        .unwrap();
    assert!(matches!(
        events.as_slice(),
        [CeremonyEvent::StateDeadlineExceeded(_)]
    ));
    apply(&mut instance, &events);
    assert_eq!(
        instance.lifecycle().end_reason(),
        Some(CeremonyEndReason::StateDeadline)
    );
}

#[test]
fn historical_completion_fold_keeps_the_legacy_snapshot_shape() {
    let definition = definition();
    let opening = CeremonyInstance::decide_start(
        made_core::value_objects::CeremonyId::new("legacy-completed").unwrap(),
        &definition,
        made_core::value_objects::CeremonyContext::empty(),
        None,
        OPENED_AT,
    )
    .unwrap();
    let mut events = opening;
    events.push(CeremonyEvent::CeremonyCompleted(CeremonyCompleted {
        final_state: state("done"),
        completed_at: at(1),
    }));
    let folded = CeremonyInstance::rehydrate(&events).unwrap();
    let encoded = serde_json::to_value(&folded).unwrap();
    assert!(encoded.get("lifecycle").is_none());
    assert!(encoded.get("execution_receipt_adoptions").is_none());

    let historical: CeremonyInstance = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(folded, historical);
    assert_eq!(serde_json::to_value(historical).unwrap(), encoded);
    assert_eq!(folded.lifecycle().phase(), CeremonyLifecyclePhase::Ended);
    assert_eq!(
        folded.lifecycle().end_reason(),
        Some(CeremonyEndReason::Completed)
    );
}

#[test]
fn two_receipt_adoptions_survive_snapshot_roundtrip_and_tail_replay() {
    let definition = definition();
    let ceremony_id = made_core::value_objects::CeremonyId::new("receipt-adoption-tail").unwrap();
    let mut events = CeremonyInstance::decide_start(
        ceremony_id.clone(),
        &definition,
        made_core::value_objects::CeremonyContext::empty(),
        None,
        OPENED_AT,
    )
    .unwrap();
    let operation = ExecutionOperationId::for_step(
        &ceremony_id,
        &step("plan"),
        made_core::value_objects::StateVisit::FIRST,
        made_core::value_objects::StateIteration::FIRST,
        made_core::value_objects::StepIteration::FIRST,
    );
    let receipt = ExecutionReceiptId::for_operation(&operation);
    let producer = StepClaimFence::new("1".repeat(64)).unwrap();
    let first_applied = StepClaimFence::new("2".repeat(64)).unwrap();
    let second_applied = StepClaimFence::new("3".repeat(64)).unwrap();
    let receipt_event = |applied: StepClaimFence, kind| {
        CeremonyEvent::ExecutionReceiptLinked(ExecutionReceiptLinked {
            step_id: step("plan"),
            link: ExecutionReceiptLink::new(
                receipt.clone(),
                operation.clone(),
                producer.clone(),
                applied,
                kind,
            )
            .unwrap(),
            linked_at: at(1),
        })
    };
    events.push(receipt_event(
        producer.clone(),
        ExecutionReceiptLinkKind::Direct,
    ));
    events.push(receipt_event(
        first_applied.clone(),
        ExecutionReceiptLinkKind::Adopted,
    ));
    let tail = receipt_event(second_applied.clone(), ExecutionReceiptLinkKind::Adopted);

    let mut full_events = events.clone();
    full_events.push(tail.clone());
    let full = CeremonyInstance::rehydrate(&full_events).unwrap();
    let snapshot = CeremonyInstance::rehydrate(&events).unwrap();
    let encoded = serde_json::to_value(snapshot).unwrap();
    let mut snapshot_tail: CeremonyInstance = serde_json::from_value(encoded).unwrap();
    snapshot_tail.apply(&tail);

    assert_eq!(snapshot_tail, full);
    assert!(full
        .execution_receipt_adoption(&operation, &first_applied)
        .is_some());
    assert!(full
        .execution_receipt_adoption(&operation, &second_applied)
        .is_some());
}

#[test]
fn a_first_adoption_still_rejects_an_operation_from_another_step() {
    let definition = timed_definition_with_alternate();
    let mut instance = CeremonyInstance::start(
        made_core::value_objects::CeremonyId::new("adoption-without-producer").unwrap(),
        &definition,
        made_core::value_objects::CeremonyContext::empty(),
        OPENED_AT,
    )
    .unwrap();
    let producer = start_plan_as(&mut instance, &definition, "facilitator", "first", 1);
    let record = instance.step_record(&step("plan")).unwrap();
    let operation_id = ExecutionOperationId::for_step(
        instance.id(),
        &step("check"),
        record.state_visit(),
        record.state_iteration(),
        record.iteration(),
    );
    let deadline = instance
        .decide(
            &CeremonyCommand::EnforceCeremonyDeadlines(EnforceCeremonyDeadlines { now: at(2) }),
            &definition,
        )
        .unwrap();
    apply(&mut instance, &deadline);
    let current = start_plan_as(&mut instance, &definition, "alternate", "second", 4);
    let adoption = ExecutionReceiptLink::new(
        ExecutionReceiptId::for_operation(&operation_id),
        operation_id,
        producer,
        current.clone(),
        ExecutionReceiptLinkKind::Adopted,
    )
    .unwrap();

    assert!(matches!(
        instance.decide(
            &CeremonyCommand::ApplyExecutionReceiptResult(ApplyExecutionReceiptResult {
                step_id: step("plan"),
                claim_fence: current,
                receipt_link: adoption,
                result: StepResult::completed(readiness(true)).unwrap(),
                now: at(5),
            }),
            &definition,
        ),
        Err(DomainError::InvariantViolated {
            reason: "execution receipt operation does not match the step coordinates"
        })
    ));
}

#[test]
fn step_deadline_accepts_the_retired_fence_before_a_retry() {
    let definition = timed_definition_with_alternate();
    let mut instance = CeremonyInstance::start(
        made_core::value_objects::CeremonyId::new("late-before-retry").unwrap(),
        &definition,
        made_core::value_objects::CeremonyContext::empty(),
        OPENED_AT,
    )
    .unwrap();
    let fence = start_plan_as(&mut instance, &definition, "facilitator", "first", 1);
    let deadline = instance
        .decide(
            &CeremonyCommand::EnforceCeremonyDeadlines(EnforceCeremonyDeadlines { now: at(2) }),
            &definition,
        )
        .unwrap();
    assert!(matches!(
        deadline.as_slice(),
        [CeremonyEvent::StepDeadlineExceeded(_)]
    ));
    apply(&mut instance, &deadline);
    assert!(!instance.is_ended());

    let command = CeremonyCommand::ApplyStepResult(ApplyStepResult {
        step_id: step("plan"),
        claim_fence: fence,
        result: StepResult::completed(readiness(true)).unwrap(),
        now: at(3),
    });
    let late = instance.decide(&command, &definition).unwrap();
    let [CeremonyEvent::LateStepResultObserved(observed)] = late.as_slice() else {
        panic!("retired deadline fence must produce one late observation");
    };
    assert_eq!(observed.result.finished_by(), &role("facilitator"));
    apply(&mut instance, &late);
    assert!(instance.decide(&command, &definition).unwrap().is_empty());
    assert_eq!(
        instance.step_record(&step("plan")).unwrap().status(),
        StepStatus::Failed
    );
}

#[test]
fn retired_fence_keeps_its_actor_after_a_retry_changes_role() {
    let definition = timed_definition_with_alternate();
    let mut instance = CeremonyInstance::start(
        made_core::value_objects::CeremonyId::new("late-after-retry").unwrap(),
        &definition,
        made_core::value_objects::CeremonyContext::empty(),
        OPENED_AT,
    )
    .unwrap();
    let retired = start_plan_as(&mut instance, &definition, "facilitator", "first", 1);
    let deadline = instance
        .decide(
            &CeremonyCommand::EnforceCeremonyDeadlines(EnforceCeremonyDeadlines { now: at(2) }),
            &definition,
        )
        .unwrap();
    apply(&mut instance, &deadline);
    let current = start_plan_as(&mut instance, &definition, "alternate", "second", 3);
    assert_ne!(retired, current);

    let late = instance
        .decide(
            &CeremonyCommand::ApplyStepResult(ApplyStepResult {
                step_id: step("plan"),
                claim_fence: retired.clone(),
                result: StepResult::completed(readiness(true)).unwrap(),
                now: at(4),
            }),
            &definition,
        )
        .unwrap();
    let [CeremonyEvent::LateStepResultObserved(observed)] = late.as_slice() else {
        panic!("retired fence must remain observable after retry");
    };
    assert_eq!(observed.result.finished_by(), &role("facilitator"));
    apply(&mut instance, &late);
    assert_eq!(instance.step_claim_fence(&step("plan")).unwrap(), current);

    let foreign_step = CeremonyCommand::ApplyStepResult(ApplyStepResult {
        step_id: step("check"),
        claim_fence: retired,
        result: StepResult::completed(StepOutput::empty()).unwrap(),
        now: at(5),
    });
    assert!(instance.decide(&foreign_step, &definition).is_err());
    assert_eq!(instance.late_step_results().len(), 1);
}

fn late_receipt_with_retry() -> (
    CeremonyDefinition,
    CeremonyInstance,
    ExecutionOperationId,
    ExecutionReceiptLink,
    StepClaimFence,
    StepClaimFence,
) {
    let definition = timed_definition_with_alternate();
    let mut instance = CeremonyInstance::start(
        made_core::value_objects::CeremonyId::new("late-receipt-adoption").unwrap(),
        &definition,
        made_core::value_objects::CeremonyContext::empty(),
        OPENED_AT,
    )
    .unwrap();
    let retired = start_plan_as(&mut instance, &definition, "facilitator", "first", 1);
    let record = instance.step_record(&step("plan")).unwrap();
    let operation_id = ExecutionOperationId::for_step(
        instance.id(),
        &step("plan"),
        record.state_visit(),
        record.state_iteration(),
        record.iteration(),
    );
    let receipt_id = ExecutionReceiptId::for_operation(&operation_id);
    let deadline = instance
        .decide(
            &CeremonyCommand::EnforceCeremonyDeadlines(EnforceCeremonyDeadlines { now: at(2) }),
            &definition,
        )
        .unwrap();
    apply(&mut instance, &deadline);

    let original = ExecutionReceiptLink::new(
        receipt_id.clone(),
        operation_id.clone(),
        retired.clone(),
        retired.clone(),
        ExecutionReceiptLinkKind::Direct,
    )
    .unwrap();
    let late = instance
        .decide(
            &CeremonyCommand::ApplyExecutionReceiptResult(ApplyExecutionReceiptResult {
                step_id: step("plan"),
                claim_fence: retired.clone(),
                receipt_link: original.clone(),
                result: StepResult::completed(readiness(true)).unwrap(),
                now: at(3),
            }),
            &definition,
        )
        .unwrap();
    assert!(matches!(
        late.as_slice(),
        [
            CeremonyEvent::ExecutionReceiptLinked(_),
            CeremonyEvent::LateStepResultObserved(_)
        ]
    ));
    apply(&mut instance, &late);

    let current = start_plan_as(&mut instance, &definition, "alternate", "second", 4);
    (
        definition,
        instance,
        operation_id,
        original,
        retired,
        current,
    )
}

#[test]
fn a_recovered_receipt_can_be_adopted_before_any_direct_link_exists() {
    let definition = definition();
    let mut instance = opened(&definition);
    let producer = claim_plan(&mut instance);
    let current = start_plan_as(&mut instance, &definition, "facilitator", "recovery", 7);
    assert_ne!(producer, current);
    let record = instance.step_record(&step("plan")).unwrap();
    let operation = ExecutionOperationId::for_step(
        instance.id(),
        &step("plan"),
        record.state_visit(),
        record.state_iteration(),
        record.iteration(),
    );
    assert!(instance.execution_receipt_link(&operation).is_none());
    let adoption = ExecutionReceiptLink::new(
        ExecutionReceiptId::for_operation(&operation),
        operation.clone(),
        producer,
        current.clone(),
        ExecutionReceiptLinkKind::Adopted,
    )
    .unwrap();
    let command = CeremonyCommand::ApplyExecutionReceiptResult(ApplyExecutionReceiptResult {
        step_id: step("plan"),
        claim_fence: current,
        receipt_link: adoption.clone(),
        result: StepResult::completed(readiness(true)).unwrap(),
        now: at(8),
    });
    let events = instance.decide(&command, &definition).unwrap();
    assert!(matches!(
        events.as_slice(),
        [CeremonyEvent::ExecutionReceiptLinked(linked), CeremonyEvent::StepCompleted(_)]
            if linked.link == adoption
    ));
    apply(&mut instance, &events);
    assert_eq!(instance.execution_receipt_link(&operation), Some(&adoption));
    assert!(instance.execution_receipt_adoptions().is_empty());
    let reopened: CeremonyInstance =
        serde_json::from_slice(&serde_json::to_vec(&instance).unwrap()).unwrap();
    assert_eq!(reopened, instance);
    assert!(reopened.decide(&command, &definition).unwrap().is_empty());
}

#[test]
fn a_late_receipt_keeps_its_original_link_and_records_one_explicit_adoption() {
    let (definition, mut instance, operation_id, original, retired, current) =
        late_receipt_with_retry();
    let adoption = ExecutionReceiptLink::new(
        ExecutionReceiptId::for_operation(&operation_id),
        operation_id.clone(),
        retired,
        current.clone(),
        ExecutionReceiptLinkKind::Adopted,
    )
    .unwrap();
    let command = CeremonyCommand::ApplyExecutionReceiptResult(ApplyExecutionReceiptResult {
        step_id: step("plan"),
        claim_fence: current.clone(),
        receipt_link: adoption.clone(),
        result: StepResult::completed(readiness(true)).unwrap(),
        now: at(5),
    });
    let adopted = instance.decide(&command, &definition).unwrap();
    assert!(matches!(
        adopted.as_slice(),
        [
            CeremonyEvent::ExecutionReceiptLinked(_),
            CeremonyEvent::StepCompleted(_)
        ]
    ));
    apply(&mut instance, &adopted);

    assert_eq!(
        instance.execution_receipt_link(&operation_id),
        Some(&original)
    );
    assert_eq!(
        instance.execution_receipt_adoption(&operation_id, &current),
        Some(&adoption)
    );
    assert!(instance.decide(&command, &definition).unwrap().is_empty());
}

#[test]
fn an_adoption_rejects_a_contradictory_direct_link_or_producer_fence() {
    let (definition, instance, operation_id, _, _, current) = late_receipt_with_retry();
    let contradictory_direct = ExecutionReceiptLink::new(
        ExecutionReceiptId::for_operation(&operation_id),
        operation_id.clone(),
        current.clone(),
        current.clone(),
        ExecutionReceiptLinkKind::Direct,
    )
    .unwrap();
    assert!(matches!(
        instance.decide(
            &CeremonyCommand::ApplyExecutionReceiptResult(ApplyExecutionReceiptResult {
                step_id: step("plan"),
                claim_fence: current.clone(),
                receipt_link: contradictory_direct,
                result: StepResult::completed(readiness(true)).unwrap(),
                now: at(5),
            }),
            &definition,
        ),
        Err(DomainError::Conflict {
            what: "execution_receipt_link"
        })
    ));
    let foreign_producer = StepClaimFence::new("8".repeat(64)).unwrap();
    let wrong_receipt = ExecutionReceiptLink::new(
        ExecutionReceiptId::for_operation(&operation_id),
        operation_id.clone(),
        foreign_producer,
        current.clone(),
        ExecutionReceiptLinkKind::Adopted,
    )
    .unwrap();
    assert!(matches!(
        instance.decide(
            &CeremonyCommand::ApplyExecutionReceiptResult(ApplyExecutionReceiptResult {
                step_id: step("plan"),
                claim_fence: current.clone(),
                receipt_link: wrong_receipt,
                result: StepResult::completed(readiness(true)).unwrap(),
                now: at(5),
            }),
            &definition,
        ),
        Err(DomainError::Conflict {
            what: "execution_receipt_adoption"
        })
    ));
}

fn paused_and_resumed(instance: &mut CeremonyInstance, definition: &CeremonyDefinition) {
    claim_plan(instance);
    for command in [
        CeremonyCommand::PauseCeremony(PauseCeremony {
            reason: LifecycleReason::new("operator hold").unwrap(),
            now: at(1),
        }),
        CeremonyCommand::ResumeCeremony(ResumeCeremony { now: at(2) }),
    ] {
        let events = instance.decide(&command, definition).unwrap();
        assert_eq!(events.len(), 1);
        apply(instance, &events);
    }
}

fn completed_at_minute_four(instance: &mut CeremonyInstance, definition: &CeremonyDefinition) {
    let fence = instance.step_claim_fence(&step("plan")).unwrap();
    instance
        .apply_step_result(
            definition,
            &step("plan"),
            fence,
            StepResult::completed(readiness(true)).unwrap(),
            at(3),
        )
        .unwrap();
    instance
        .approve_guard(
            definition,
            &guard("human_approved"),
            role("facilitator"),
            AuditActorKind::Human,
            at(3),
        )
        .unwrap();
    instance
        .apply_transition(definition, &trigger("abandon"), at(4))
        .unwrap();
}

#[test]
fn a_resumed_ceremony_that_completes_has_ended() {
    let definition = definition()
        .with_ceremony_timeout(CeremonyTimeout::new(DurationMs::from_millis(600_000)).unwrap());
    let mut instance = opened(&definition);
    paused_and_resumed(&mut instance, &definition);
    completed_at_minute_four(&mut instance, &definition);

    let lifecycle = instance.lifecycle();
    assert_eq!(lifecycle.phase(), CeremonyLifecyclePhase::Ended);
    assert_eq!(lifecycle.end_reason(), Some(CeremonyEndReason::Completed));
    assert_eq!(lifecycle.changed_at(), Some(at(4)));
    assert!(!instance.admits_new_work());

    let hold = LifecycleReason::new("too late").unwrap();
    for command in [
        CeremonyCommand::PauseCeremony(PauseCeremony {
            reason: hold.clone(),
            now: at(5),
        }),
        CeremonyCommand::ResumeCeremony(ResumeCeremony { now: at(5) }),
        CeremonyCommand::CancelCeremony(CancelCeremony {
            reason: hold,
            now: at(5),
        }),
    ] {
        assert!(matches!(
            instance.decide(&command, &definition),
            Err(DomainError::LifecycleRefused {
                phase: CeremonyLifecyclePhase::Ended,
                ..
            })
        ));
    }
    assert!(instance
        .decide(
            &CeremonyCommand::EnforceCeremonyDeadlines(EnforceCeremonyDeadlines { now: at(60) }),
            &definition,
        )
        .unwrap()
        .is_empty());
}

/// Journals written before a resumed ceremony could end may hold a
/// pause sealed after the completion. They still read as completed; an
/// explicit end sealed there keeps the reason the journal recorded.
#[test]
fn a_journal_with_lifecycle_events_after_completion_still_reads_as_ended() {
    let definition = definition();
    let mut completed = opened(&definition);
    paused_and_resumed(&mut completed, &definition);
    completed_at_minute_four(&mut completed, &definition);

    let mut paused = completed.clone();
    paused.apply(&CeremonyEvent::CeremonyPaused(CeremonyPaused {
        reason: LifecycleReason::new("sealed too late").unwrap(),
        paused_at: at(5),
    }));
    let mut cancelled = completed.clone();
    cancelled.apply(&CeremonyEvent::CeremonyCancelled(CeremonyCancelled {
        reason: LifecycleReason::new("sealed too late").unwrap(),
        cancelled_at: at(5),
    }));

    for (instance, reason) in [
        (completed, CeremonyEndReason::Completed),
        (paused, CeremonyEndReason::Completed),
        (cancelled, CeremonyEndReason::Cancelled),
    ] {
        let encoded = serde_json::to_value(&instance).unwrap();
        let snapshot: CeremonyInstance = serde_json::from_value(encoded).unwrap();
        assert_eq!(snapshot, instance);
        assert!(snapshot.is_ended());
        assert!(!snapshot.is_paused());
        assert_eq!(snapshot.lifecycle().end_reason(), Some(reason));
    }
}
