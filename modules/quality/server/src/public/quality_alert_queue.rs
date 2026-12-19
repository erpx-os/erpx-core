//! Stable owner exports for the Quality escalation queue read.
pub use crate::adapters::quality_alert_queue::{
    PgQualityAlertQueue, PgQualityAlertWork, SourcedQualityAlert, read_quality_alert_queue,
    read_quality_alert_work_rows, source_quality_alerts, visible_quality_alerts,
};
pub use crate::application::quality_alert_queue::{
    quality_alert_queue, QualityAlertQueueFuture, QualityAlertQueuePort,
    QualityAlertQueueQuery, QUALITY_ALERT_QUEUE_READ,
};
pub use crate::domain::quality_alert_queue::{
    assert_bounded, AlertPhase, QualityAlertRow, MAX_ALERTS,
};
