use dioxus::prelude::*;
use crate::port::{Application, ApplicationPage};
use crate::shared::{STAGES};

pub fn stage_counts(page: &ApplicationPage) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> =
        STAGES.iter().map(|stage| (stage.to_string(), 0)).collect();
    for app in &page.items {
        match counts.iter_mut().find(|(stage, _)| stage == &app.state) {
            Some((_, count)) => *count += 1,
            None => counts.push((app.state.clone(), 1)),
        }
    }
    counts
}

pub fn pipeline_jobs(page: &ApplicationPage) -> Vec<String> {
    let mut jobs: Vec<String> = Vec::new();
    for app in &page.items {
        if !jobs.contains(&app.title) {
            jobs.push(app.title.clone());
        }
    }
    jobs
}

pub fn filter_applications<'a>(
    page: &'a ApplicationPage,
    stage: Option<&str>,
    job: Option<&str>,
    query: &str,
) -> Vec<&'a Application> {
    let needle = query.trim().to_lowercase();
    page.items
        .iter()
        .filter(|app| stage.is_none_or(|stage| app.state == stage))
        .filter(|app| job.is_none_or(|job| job.is_empty() || app.title == job))
        .filter(|app| {
            needle.is_empty()
                || app.candidate.to_lowercase().contains(&needle)
                || app.title.to_lowercase().contains(&needle)
        })
        .collect()
}
