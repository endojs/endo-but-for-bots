//! Validate profile-scoped AggregateError heap records before opening a transferred image.
#![cfg(feature = "browser-cli")]

use pigiron::store::{transfer::LogicalCheckpoint, Space, StoreErrorKind};
use serde_json::json;

#[test]
fn transfer_rejects_noncanonical_or_predecessor_aggregate_error_headers_without_references() {
    for (format, headers) in [
        ("26", &[&[0x19][..]][..]),
        ("27", &[&[0x19, 0][..], &[8, 5][..]][..]),
    ] {
        let head = json!({
            "revision": "r",
            "formatVersion": format,
            "frontier": "0",
            "consumer": [],
        });
        let image = json!({
            "lineage": "errors",
            "head": head,
            "history": [{"head": head, "parent": null}],
            "points": [],
            "batches": [],
        });
        assert!(LogicalCheckpoint::from_json(&image, "errors").is_ok());
        // Namespace Heap and object-record prefix 1, with no property or root points.
        let heap_key = [1, 0, 0, 0, 0, 0, 0, 0, 1];
        if format == "27" {
            let mut canonical = image.clone();
            canonical["points"] = json!([[[Space::Heap as u8, heap_key], [0x19]]]);
            let checkpoint = LogicalCheckpoint::from_json(&canonical, "errors").unwrap();
            assert_eq!(checkpoint.to_json(), canonical);
        }
        for header in headers {
            let mut damaged = image.clone();
            damaged["points"] = json!([[[Space::Heap as u8, heap_key], header]]);
            let Err(error) = LogicalCheckpoint::from_json(&damaged, "errors") else {
                panic!("format {format} accepted {header:02x?}");
            };
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
        }
    }
}
