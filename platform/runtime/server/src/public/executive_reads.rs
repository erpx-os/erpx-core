//! Owner-local facade for the native Ezze demo reads and metric-source
//! drilldown. Composition supplies the holding pool and, for the narrative,
//! an [`EzzeNarrativeTransport`] implementation.

pub use crate::adapters::executive_reads::{
    EZZE_NARRATIVE_MODEL, EZZE_NARRATIVE_SYSTEM, EZZE_NARRATIVE_URL, Error, EzzeDocument,
    EzzeDocumentLine, EzzeMetrics, EzzeNarrative, EzzeNarrativeResponse, EzzeNarrativeTransport,
    MetricSourceGroup, MetricSourcePage, MetricSourcePageRow, MetricSourceResolver,
    MetricSourceRow, MetricSourceSelection, MetricSourcesDispatchRequest, RawMetricRow,
    WorkContext, can_view_ezze_demo, dispatch_metric_sources, generate_ezze_narrative,
    metric_source_query, metric_source_selection, read_ezze_example_documents, read_ezze_metrics,
    read_metric_sources,
};
pub use crate::adapters::executive_reads_http::{
    ExecutiveReadsHttpBackend, ExecutiveReadsHttpFuture, ExecutiveReadsHttpReply,
    ExecutiveReadsHttpRequest, ExecutiveReadsHttpTarget, executive_reads_http_router,
};
