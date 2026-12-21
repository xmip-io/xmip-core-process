//! Debatch, the process unit, as data (ADR-0066, amendments 2026-10-22 and
//! 2026-10-27, a unit of the capability `debatch`): a
//! batch split into one Message per item, at receive, streamed, and in a
//! Xmip Work Process, through one splitting implementation (the owner,
//! 2026-10-22). Batching, correlating and waiting are a
//! Work Process's own acts, not units.

use node::Stage;
use node::unit::Declaration;
use xcore::settings::{Applies, Kind, Presence, Setting, Settings};

/// Debatch: a batch split into one Message per item.
pub const DEBATCH: &Declaration = &Declaration {
    name: "Debatch",
    capability: "debatch",
    stages: &[Stage::Receive, Stage::Process],
    settings: &Settings {
        technology: "Debatch",
        settings: &[
            Setting {
                name: "delimiter",
                kind: Kind::Text,
                presence: Presence::Required,
                meaning: "Literal separator between records. No quoting or escaping is inferred.",
                applies: Applies::Both,
            },
            Setting {
                name: "max_records",
                kind: Kind::Integer {
                    minimum: 1,
                    maximum: i64::MAX,
                },
                presence: Presence::Required,
                meaning: "Maximum child count admitted for one batch.",
                applies: Applies::Both,
            },
            Setting {
                name: "max_record_bytes",
                kind: Kind::Integer {
                    minimum: 1,
                    maximum: i64::MAX,
                },
                presence: Presence::Required,
                meaning: "Maximum payload bytes in one record.",
                applies: Applies::Both,
            },
        ],
    },
};

/// Every process unit's declaration, in the order a person reads them.
pub const DECLARATIONS: [&Declaration; 1] = [DEBATCH];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_process_unit_is_declared_soundly() {
        for declaration in DECLARATIONS {
            assert!(
                declaration.problems().is_empty(),
                "{:?}",
                declaration.problems()
            );
        }
    }
}
