use crate::error::DomainError;
use crate::value_objects::{CeremonyValidationFinding, CeremonyValidationLocus, GuardCondition};

use super::CeremonyDefinitionParts;

/// `steps_completed:n` counts the steps of the state its transition
/// leaves, whether they run in order or at once. A count above their
/// number is never met, and the ceremony could only wait there.
pub(super) fn collect(
    parts: &CeremonyDefinitionParts<'_>,
    findings: &mut Vec<CeremonyValidationFinding>,
) {
    for transition in parts.transitions {
        let available = parts
            .steps
            .values()
            .filter(|step| step.state_id() == transition.from())
            .count();
        for guard_name in transition.required_guards() {
            let Some(guard) = parts.guards.get(guard_name) else {
                continue;
            };
            if let GuardCondition::StepsCompleted(count) = guard.condition() {
                if count.get() as usize > available {
                    findings.push(CeremonyValidationFinding::error(
                        CeremonyValidationLocus::guard(guard_name.clone()),
                        DomainError::OutOfRange {
                            field: "join_step_count",
                            value: f64::from(count.get()),
                            min: 1.0,
                            max: available as f64,
                        },
                    ));
                }
            }
        }
    }
}
