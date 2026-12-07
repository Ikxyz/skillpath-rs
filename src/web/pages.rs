use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::response::{Html, Redirect};
use serde::Deserialize;

use super::{AppError, AppState};
use crate::agent::Source;
use crate::agent::goal::map_goal_fallback;
use crate::agent::steps::fallback_activities;
use crate::domain::{
    GapReason, Goal, GoalKind, Learner, Level, Proficiency, SkillGraph, SkillId, StepStatus,
};
use crate::store::{UserId, UserSummary};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn name_of(graph: &SkillGraph, skill: SkillId) -> String {
    graph
        .get(skill)
        .map_or_else(|| format!("unknown skill {skill}"), |s| s.name.clone())
}

fn names_of(graph: &SkillGraph, skills: &[SkillId]) -> Vec<String> {
    skills.iter().map(|skill| name_of(graph, *skill)).collect()
}

fn level_or_none(level: Option<Level>) -> String {
    level.map_or_else(|| "none".to_owned(), |level| level.to_string())
}

fn format_minutes(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

fn dashboard_url(id: UserId) -> String {
    format!("/u/{id}")
}

#[derive(Template)]
#[template(path = "index.html")]
struct IndexPage {
    users: Vec<UserSummary>,
}

struct SkillOption {
    id: u32,
    name: String,
}

struct ProfileRow {
    id: u32,
    name: String,
    level: Level,
    months: u16,
}

struct GoalView {
    kind: &'static str,
    title: String,
    required: Vec<String>,
    source: &'static str,
}

struct GapRow {
    id: u32,
    name: String,
    current: String,
    target: Level,
    reason: String,
}

struct StepRow {
    id: u32,
    name: String,
    from: String,
    to: Level,
    status: &'static str,
    done: bool,
    timer_running: bool,
    is_next: bool,
    estimate: String,
    spent: String,
    activities: Vec<String>,
}

struct ProgressView {
    done: usize,
    total: usize,
    percent: usize,
    spent: String,
    remaining: String,
    pace: Option<String>,
    next: Option<String>,
}

struct ChangeView {
    added: Vec<String>,
    removed: Vec<String>,
    retargeted: Vec<String>,
    kept: usize,
}

#[derive(Template)]
#[template(path = "dashboard.html")]
struct DashboardPage {
    user_id: UserId,
    name: String,
    levels: [Level; 4],
    options: Vec<SkillOption>,
    skills: Vec<ProfileRow>,
    goal: Option<GoalView>,
    gap: Vec<GapRow>,
    removed: Vec<String>,
    steps: Vec<StepRow>,
    progress: ProgressView,
    change: Option<ChangeView>,
}

impl DashboardPage {
    fn build(user_id: UserId, learner: &Learner, graph: &SkillGraph) -> Self {
        let profile = learner.profile();
        let path = learner.path();
        let next = path.next_step().map(|step| step.skill);

        let mut options: Vec<SkillOption> = graph
            .iter()
            .map(|skill| SkillOption {
                id: skill.id.get(),
                name: skill.name.clone(),
            })
            .collect();
        options.sort_by_key(|option| option.name.to_lowercase());

        let skills = profile
            .skills()
            .map(|(skill, proficiency)| ProfileRow {
                id: skill.get(),
                name: name_of(graph, skill),
                level: proficiency.level,
                months: proficiency.months_experience,
            })
            .collect();

        let goal = profile.goal.as_ref().map(|goal| GoalView {
            kind: match goal.kind {
                GoalKind::Role => "Role",
                GoalKind::Project => "Project",
                GoalKind::Stack => "New stack",
            },
            title: goal.title.clone(),
            required: goal
                .requirements
                .iter()
                .map(|(skill, level)| format!("{} ({level})", name_of(graph, *skill)))
                .collect(),
            source: Source::Fallback.label(),
        });

        let gap = learner
            .gap(graph)
            .into_iter()
            .map(|item| GapRow {
                id: item.skill.get(),
                name: name_of(graph, item.skill),
                current: level_or_none(item.current),
                target: item.target,
                reason: match item.reason {
                    GapReason::Required => "required by goal".to_owned(),
                    GapReason::Added => "added by you".to_owned(),
                    GapReason::Prerequisite { of } => {
                        format!("prerequisite of {}", name_of(graph, of))
                    }
                },
            })
            .collect();

        let steps = path
            .steps()
            .iter()
            .map(|step| {
                let name = name_of(graph, step.skill);
                StepRow {
                    id: step.skill.get(),
                    from: level_or_none(step.from),
                    to: step.to,
                    status: match step.status {
                        StepStatus::Pending => "pending",
                        StepStatus::InProgress => "in progress",
                        StepStatus::Done => "done",
                    },
                    done: step.is_done(),
                    timer_running: !step.is_done()
                        && learner.timer_started_at(step.skill).is_some(),
                    is_next: !step.is_done() && next == Some(step.skill),
                    estimate: format_minutes(step.estimate_minutes),
                    spent: format_minutes(step.spent_minutes),
                    activities: fallback_activities(&name, step.to),
                    name,
                }
            })
            .collect();

        let progress = path.progress();
        let progress = ProgressView {
            done: progress.done,
            total: progress.total,
            percent: (progress.done * 100)
                .checked_div(progress.total)
                .unwrap_or(0),
            spent: format_minutes(progress.spent_minutes),
            remaining: format_minutes(progress.projected_remaining_minutes),
            pace: path.pace().map(|pace| format!("{pace:.1}× the estimate")),
            next: next.map(|skill| name_of(graph, skill)),
        };

        let change = learner.last_change().map(|diff| ChangeView {
            added: names_of(graph, &diff.added),
            removed: names_of(graph, &diff.removed),
            retargeted: names_of(graph, &diff.retargeted),
            kept: diff.kept.len(),
        });

        let removed: Vec<SkillId> = learner.adjustments().removed.iter().copied().collect();

        Self {
            user_id,
            name: profile.name.clone(),
            levels: Level::ALL,
            options,
            skills,
            goal,
            gap,
            removed: names_of(graph, &removed),
            steps,
            progress,
            change,
        }
    }
}

pub(super) async fn index(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let users = state.store.users().await?;
    Ok(Html(IndexPage { users }.render()?))
}

#[derive(Deserialize)]
pub(super) struct NewUserForm {
    name: String,
}

pub(super) async fn create_user(
    State(state): State<AppState>,
    Form(form): Form<NewUserForm>,
) -> Result<Redirect, AppError> {
    let name = form.name.trim();
    if name.is_empty() {
        return Err(AppError::BadInput("name must not be empty".to_owned()));
    }
    let id = state.store.create_user(&Learner::new(name)).await?;
    Ok(Redirect::to(&dashboard_url(id)))
}

pub(super) async fn dashboard(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
) -> Result<Html<String>, AppError> {
    let graph = state.graph().await?;
    let learner = state.learner(id).await?;
    Ok(Html(DashboardPage::build(id, &learner, &graph).render()?))
}

async fn update<F>(state: &AppState, id: UserId, change: F) -> Result<Redirect, AppError>
where
    F: FnOnce(&mut Learner, &SkillGraph) -> Result<(), AppError>,
{
    let graph = state.graph().await?;
    let mut learner = state.learner(id).await?;
    change(&mut learner, &graph)?;
    state.store.save(id, &learner).await?;
    Ok(Redirect::to(&dashboard_url(id)))
}

fn known(graph: &SkillGraph, skill: SkillId) -> Result<SkillId, AppError> {
    if graph.contains(skill) {
        Ok(skill)
    } else {
        Err(AppError::BadInput(format!("unknown skill {skill}")))
    }
}

#[derive(Deserialize)]
pub(super) struct SkillForm {
    skill: SkillId,
    level: Level,
    months: u16,
}

pub(super) async fn set_skill(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
    Form(form): Form<SkillForm>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, graph| {
        let proficiency = Proficiency {
            level: form.level,
            months_experience: form.months,
        };
        learner.set_skill(known(graph, form.skill)?, proficiency, graph);
        Ok(())
    })
    .await
}

pub(super) async fn remove_skill(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, graph| {
        learner.remove_skill(skill, graph);
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct GoalForm {
    kind: GoalKind,
    title: String,
}

pub(super) async fn set_goal(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
    Form(form): Form<GoalForm>,
) -> Result<Redirect, AppError> {
    let title = form.title.trim().to_owned();
    if title.is_empty() {
        return Err(AppError::BadInput("goal must not be empty".to_owned()));
    }
    update(&state, id, |learner, graph| {
        let goal = Goal {
            kind: form.kind,
            requirements: map_goal_fallback(&title, graph),
            title,
        };
        learner.set_goal(goal, graph);
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct GapAddForm {
    #[serde(default)]
    skill: String,
    #[serde(default)]
    new_name: String,
    level: Level,
}

pub(super) async fn add_to_gap(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
    Form(form): Form<GapAddForm>,
) -> Result<Redirect, AppError> {
    let mut graph = state.graph().await?;
    let mut learner = state.learner(id).await?;

    let skill = if form.new_name.trim().is_empty() {
        let raw = form
            .skill
            .parse()
            .map_err(|_| AppError::BadInput("pick a skill or name a new one".to_owned()))?;
        known(&graph, SkillId::new(raw))?
    } else {
        let created = graph.add_custom(&form.new_name, None)?;
        if let Some(skill) = graph.get(created) {
            state.store.add_custom_skill(skill).await?;
        }
        created
    };

    learner.add_to_gap(skill, form.level, &graph);
    state.store.save(id, &learner).await?;
    Ok(Redirect::to(&dashboard_url(id)))
}

pub(super) async fn remove_from_gap(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, graph| {
        learner.remove_from_gap(skill, graph);
        Ok(())
    })
    .await
}

pub(super) async fn reset_gap(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, graph| {
        learner.reset_adjustments(graph);
        Ok(())
    })
    .await
}

pub(super) async fn start_step(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, _| {
        Ok(learner.start_step(skill, now())?)
    })
    .await
}

pub(super) async fn stop_timer(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, _| {
        learner.stop_timer(skill, now())?;
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct LogTimeForm {
    minutes: u32,
}

pub(super) async fn log_time(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
    Form(form): Form<LogTimeForm>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, _| {
        Ok(learner.log_time(skill, form.minutes)?)
    })
    .await
}

pub(super) async fn complete_step(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
) -> Result<Redirect, AppError> {
    update(&state, id, |learner, graph| {
        learner.complete_step(skill, now(), graph)?;
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_format_as_hours_and_minutes() {
        assert_eq!(format_minutes(45), "45m");
        assert_eq!(format_minutes(120), "2h");
        assert_eq!(format_minutes(135), "2h 15m");
    }
}
