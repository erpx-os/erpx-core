use std::collections::BTreeSet;

use super::{bounded_text, is_measured_value, scalars, Metric, QualityError, MAX_SAFE};

pub fn cancel_target(action: &str) -> Option<&'static str> {
    match action {
        "request" => Some("cancel_pending"),
        "approve" => Some("cancelled"),
        "reject" => Some("held"),
        _ => None,
    }
}

fn measured_number(value: &str) -> Option<f64> {
    if value.is_empty() || value.chars().count() > 32 {
        return None;
    }
    let number = value.parse::<f64>().ok()?;
    number.is_finite().then_some(number)
}

pub fn measurement_passed(metric: &Metric, value: &str) -> bool {
    let Some(measured) = measured_number(value) else {
        return false;
    };
    metric
        .minimum
        .as_deref()
        .is_none_or(|bound| measured_number(bound).is_some_and(|minimum| measured >= minimum))
        && metric
            .maximum
            .as_deref()
            .is_none_or(|bound| measured_number(bound).is_some_and(|maximum| measured <= maximum))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasurementInput {
    pub metric_id: String,
    pub value: String,
}

pub fn derived_result(metrics: &[Metric], measurements: &[MeasurementInput]) -> Option<&'static str> {
    if metrics.is_empty() {
        return None;
    }
    let mut seen = BTreeSet::new();
    for measurement in measurements {
        if !seen.insert(measurement.metric_id.as_str()) {
            return None;
        }
    }
    if seen.len() != metrics.len() {
        return None;
    }
    let mut passed = true;
    for metric in metrics {
        let Some(measurement) = measurements
            .iter()
            .find(|measurement| measurement.metric_id == metric.id)
        else {
            return None;
        };
        if !measurement_passed(metric, &measurement.value) {
            passed = false;
        }
    }
    Some(if passed { "pass" } else { "fail" })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Version,
    Evidence,
    Result,
    Measurements,
    Reason,
    Action,
    CancelReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectionInput {
    pub expected_version: i64,
    pub evidence: String,
    pub result: Option<String>,
    pub measurements: Vec<MeasurementInput>,
}

impl InspectionInput {
    fn check(&self) -> Result<(), (Field, QualityError)> {
        let invalid = |field: Field, message: &str| (field, QualityError::Invalid(message.to_owned()));
        if !(1..=MAX_SAFE).contains(&self.expected_version) {
            return Err(invalid(
                Field::Version,
                "Refresh the quality hold before inspecting.",
            ));
        }
        if bounded_text(&self.evidence, 3, 2000).is_none() {
            return Err(invalid(
                Field::Evidence,
                "Describe the inspection evidence between 3 and 2000 characters.",
            ));
        }
        match &self.result {
            None => {}
            Some(value) if value == "pass" || value == "fail" => {}
            Some(_) => {
                return Err(invalid(
                    Field::Result,
                    "Choose pass or fail for a hold without a structured specification.",
                ));
            }
        }
        if self.measurements.len() > 100 {
            return Err(invalid(
                Field::Measurements,
                "Record at most one hundred measurements.",
            ));
        }
        let mut seen = BTreeSet::new();
        for measurement in &self.measurements {
            if measurement.metric_id.is_empty()
                || scalars(&measurement.metric_id) > 200
                || !is_measured_value(&measurement.value)
                || !seen.insert(measurement.metric_id.clone())
            {
                return Err(invalid(
                    Field::Measurements,
                    "Record one valid value for every measurement in the held specification.",
                ));
            }
        }
        Ok(())
    }

    pub fn invalid_field(&self) -> Option<Field> {
        self.check().err().map(|(field, _)| field)
    }

    pub fn normalized(&self) -> Result<Self, QualityError> {
        self.check().map_err(|(_, error)| error)?;
        Ok(Self {
            expected_version: self.expected_version,
            evidence: bounded_text(&self.evidence, 3, 2000).unwrap_or_default(),
            result: self.result.clone(),
            measurements: self.measurements.clone(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInput {
    pub expected_version: i64,
    pub reason: String,
}

impl ReleaseInput {
    fn check(&self) -> Result<(), (Field, QualityError)> {
        if !(1..=MAX_SAFE).contains(&self.expected_version) {
            return Err((
                Field::Version,
                QualityError::Invalid("Refresh the quality hold before releasing.".into()),
            ));
        }
        if bounded_text(&self.reason, 3, 2000).is_none() {
            return Err((
                Field::Reason,
                QualityError::Invalid(
                    "Enter a release reason between 3 and 2000 characters.".into(),
                ),
            ));
        }
        Ok(())
    }

    pub fn invalid_field(&self) -> Option<Field> {
        self.check().err().map(|(field, _)| field)
    }

    pub fn normalized(&self) -> Result<Self, QualityError> {
        self.check().map_err(|(_, error)| error)?;
        Ok(Self {
            expected_version: self.expected_version,
            reason: bounded_text(&self.reason, 3, 2000).unwrap_or_default(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

impl CancelInput {
    fn check(&self) -> Result<(), (Field, QualityError)> {
        if !(1..=MAX_SAFE).contains(&self.expected_version) {
            return Err((
                Field::Version,
                QualityError::Invalid(
                    "Refresh the quality hold before cancelling.".into(),
                ),
            ));
        }
        if cancel_target(&self.action).is_none() {
            return Err((
                Field::Action,
                QualityError::Invalid("Choose a cancellation action.".into()),
            ));
        }
        if bounded_text(&self.reason, 3, 2000).is_none() {
            return Err((
                Field::CancelReason,
                QualityError::Invalid(
                    "Enter a cancellation reason between 3 and 2000 characters.".into(),
                ),
            ));
        }
        Ok(())
    }

    pub fn invalid_field(&self) -> Option<Field> {
        self.check().err().map(|(field, _)| field)
    }

    pub fn normalized(&self) -> Result<Self, QualityError> {
        self.check().map_err(|(_, error)| error)?;
        Ok(Self {
            expected_version: self.expected_version,
            action: self.action.clone(),
            reason: bounded_text(&self.reason, 3, 2000).unwrap_or_default(),
        })
    }
}
