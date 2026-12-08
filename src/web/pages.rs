use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::response::{Html, Redirect};
use serde::Deserialize;

use super::{AppError, AppState};
use crate::agent::assess::{self, QUESTION_COUNT};
use crate::agent::explain::{self, ChangeFacts};
use crate::agent::goal::{self, MappedGoal};
use crate::agent::notes::{CheckResult, Explanation, QuizNote};
use crate::agent::steps::{self, fallback_activities};
use crate::agent::{Attribution, Source};
use crate::domain::{
    GapReason, Goal, GoalKind, Learner, Level, PathError, Proficiency, SkillGraph, SkillId,
    StepStatus,
};
use crate::llm::{LlmStatus, LlmSwitch};
use crate::store::{UserId, UserSummary};
use crate::workspace::Workspace;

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

fn level_dots(level: Option<Level>) -> [bool; 4] {
    let rank = level.map_or(0, Level::rank);
    [1, 2, 3, 4].map(|dot| dot <= rank)
}

fn gap_meter(current: Option<Level>, target: Level) -> [&'static str; 4] {
    let have = current.map_or(0, Level::rank);
    let need = target.rank();
    [1, 2, 3, 4].map(|segment| match segment {
        s if s <= have => "on",
        s if s <= need => "need",
        _ => "",
    })
}

fn percent_of(part: u32, whole: u32) -> u32 {
    (part.saturating_mul(100))
        .checked_div(whole)
        .unwrap_or(0)
        .min(100)
}

fn pace_tone(pace: f64) -> &'static str {
    if (pace - 1.0).abs() < 0.05 {
        ""
    } else if pace < 1.0 {
        "success"
    } else {
        "warning"
    }
}

fn describe_pace(pace: f64) -> String {
    // Within 5% of the estimate reads as on track rather than "1.0x slower".
    if (pace - 1.0).abs() < 0.05 {
        "on estimate".to_owned()
    } else if pace < 1.0 {
        format!("{:.1}× faster", 1.0 / pace)
    } else {
        format!("{pace:.1}× slower")
    }
}

fn dashboard_url(id: UserId) -> String {
    format!("/u/{id}")
}

struct LlmView {
    label: String,
    status: &'static str,
    ready: bool,
    outage: bool,
    configured: bool,
    back: String,
}

impl LlmView {
    fn new(llm: &LlmSwitch, back: String) -> Self {
        let status = llm.status();
        Self {
            label: llm.label().to_owned(),
            status: match status {
                LlmStatus::Ready => "ready",
                LlmStatus::NotConfigured => "no API key: every feature uses its fallback",
                LlmStatus::SimulatedOutage => "simulated outage: every call fails",
            },
            ready: status == LlmStatus::Ready,
            outage: status == LlmStatus::SimulatedOutage,
            configured: status != LlmStatus::NotConfigured,
            back,
        }
    }
}

struct SourceView {
    label: &'static str,
    is_llm: bool,
    note: Option<String>,
}

impl From<&Attribution> for SourceView {
    fn from(attribution: &Attribution) -> Self {
        Self {
            label: attribution.source.label(),
            is_llm: attribution.source == Source::Llm,
            note: attribution.note.clone(),
        }
    }
}

#[derive(Template)]
#[template(path = "index.html")]
struct IndexPage {
    llm: LlmView,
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
    dots: [bool; 4],
    months: u16,
    months_rest: u32,
}

struct GoalView {
    kind: &'static str,
    title: String,
    required: Vec<String>,
    source: Option<SourceView>,
}

struct GapRow {
    id: u32,
    name: String,
    current: String,
    target: Level,
    meter: [&'static str; 4],
    reason: String,
}

struct QuizView {
    questions: Vec<String>,
    source: SourceView,
}

struct StepRow {
    id: u32,
    name: String,
    from: String,
    to: Level,
    meter: [&'static str; 4],
    status: &'static str,
    done: bool,
    timer_running: bool,
    timer_started: Option<u64>,
    is_next: bool,
    expanded: bool,
    estimate: String,
    spent: String,
    time_percent: u32,
    time_rest: u32,
    personalised: bool,
    rationale: Option<String>,
    activities: Vec<String>,
    quiz: Option<QuizView>,
}

struct ProgressView {
    done: usize,
    total: usize,
    percent: usize,
    rest: usize,
    left: usize,
    complete: bool,
    time_percent: u32,
    time_rest: u32,
    pace_tone: &'static str,
    spent: String,
    remaining: String,
    pace: Option<String>,
    next: Option<String>,
}

struct CheckView {
    skill: String,
    passed: bool,
    feedback: String,
    source: SourceView,
}

struct ExplanationView {
    text: String,
    source: SourceView,
}

struct ChangeView {
    added: Vec<String>,
    removed: Vec<String>,
    retargeted: Vec<String>,
    kept: usize,
    explanation: Option<ExplanationView>,
}

#[derive(Template)]
#[template(path = "dashboard.html")]
struct DashboardPage {
    llm: LlmView,
    user_id: UserId,
    name: String,
    levels: [Level; 4],
    options: Vec<SkillOption>,
    skills: Vec<ProfileRow>,
    goal: Option<GoalView>,
    gap: Vec<GapRow>,
    removed: Vec<String>,
    steps: Vec<StepRow>,
    has_open_steps: bool,
    plans_source: Option<SourceView>,
    progress: ProgressView,
    last_check: Option<CheckView>,
    change: Option<ChangeView>,
}

fn change_facts(learner: &Learner, graph: &SkillGraph) -> Option<ChangeFacts> {
    let diff = learner.last_change()?;
    let path = learner.path();
    Some(ChangeFacts {
        goal: learner
            .profile()
            .goal
            .as_ref()
            .map(|goal| goal.title.clone()),
        added: names_of(graph, &diff.added),
        removed: names_of(graph, &diff.removed),
        retargeted: names_of(graph, &diff.retargeted),
        kept: diff.kept.len(),
        remaining: format_minutes(path.progress().projected_remaining_minutes),
        pace: path.pace(),
        next: path.next_step().map(|step| name_of(graph, step.skill)),
    })
}

impl DashboardPage {
    fn build(user_id: UserId, workspace: &Workspace, graph: &SkillGraph, llm: &LlmSwitch) -> Self {
        let Workspace { learner, notes } = workspace;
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

        let most_months = profile
            .skills()
            .map(|(_, proficiency)| u32::from(proficiency.months_experience))
            .max()
            .unwrap_or(0);
        let skills = profile
            .skills()
            .map(|(skill, proficiency)| {
                let months_percent =
                    percent_of(u32::from(proficiency.months_experience), most_months);
                ProfileRow {
                    id: skill.get(),
                    name: name_of(graph, skill),
                    level: proficiency.level,
                    dots: level_dots(Some(proficiency.level)),
                    months: proficiency.months_experience,
                    months_rest: 100 - months_percent,
                }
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
            source: notes.goal.as_ref().map(SourceView::from),
        });

        let gap = learner
            .gap(graph)
            .into_iter()
            .map(|item| GapRow {
                id: item.skill.get(),
                name: name_of(graph, item.skill),
                current: level_or_none(item.current),
                target: item.target,
                meter: gap_meter(item.current, item.target),
                reason: match item.reason {
                    GapReason::Required => "required by goal".to_owned(),
                    GapReason::Added => "added by you".to_owned(),
                    GapReason::Prerequisite { of } => {
                        format!("prerequisite of {}", name_of(graph, of))
                    }
                },
            })
            .collect();

        let steps: Vec<StepRow> =
            path.steps()
                .iter()
                .map(|step| {
                    let name = name_of(graph, step.skill);
                    let open = !step.is_done();
                    let plan = notes.plans.get(&step.skill).filter(|_| open);
                    let timer_started = learner.timer_started_at(step.skill).filter(|_| open);
                    let is_next = open && next == Some(step.skill);
                    let has_quiz = open && notes.quizzes.contains_key(&step.skill);
                    let time_percent = percent_of(step.spent_minutes, step.estimate_minutes);
                    StepRow {
                        id: step.skill.get(),
                        from: level_or_none(step.from),
                        to: step.to,
                        meter: gap_meter(step.from, step.to),
                        status: match step.status {
                            StepStatus::Pending => "pending",
                            StepStatus::InProgress => "in progress",
                            StepStatus::Done => "done",
                        },
                        done: step.is_done(),
                        timer_running: timer_started.is_some(),
                        timer_started,
                        is_next,
                        expanded: is_next || timer_started.is_some() || has_quiz,
                        estimate: format_minutes(step.estimate_minutes),
                        spent: format_minutes(step.spent_minutes),
                        time_percent,
                        time_rest: 100 - time_percent,
                        personalised: plan.is_some(),
                        rationale: plan.map(|plan| plan.rationale.clone()),
                        activities: plan.map_or_else(
                            || fallback_activities(&name, step.to),
                            |plan| plan.activities.clone(),
                        ),
                        quiz: notes.quizzes.get(&step.skill).filter(|_| open).map(|note| {
                            QuizView {
                                questions: note.quiz.questions.clone(),
                                source: SourceView::from(&note.attribution),
                            }
                        }),
                        name,
                    }
                })
                .collect();

        let progress = path.progress();
        let percent = (progress.done * 100)
            .checked_div(progress.total)
            .unwrap_or(0);
        let time_percent = percent_of(
            progress.spent_minutes,
            progress
                .spent_minutes
                .saturating_add(progress.projected_remaining_minutes),
        );
        let progress = ProgressView {
            done: progress.done,
            total: progress.total,
            percent,
            rest: 100 - percent,
            left: progress.total - progress.done,
            complete: progress.total > 0 && progress.done == progress.total,
            time_percent,
            time_rest: 100 - time_percent,
            pace_tone: path.pace().map_or("", pace_tone),
            spent: format_minutes(progress.spent_minutes),
            remaining: format_minutes(progress.projected_remaining_minutes),
            pace: path.pace().map(describe_pace),
            next: next.map(|skill| name_of(graph, skill)),
        };

        let change = learner.last_change().map(|diff| ChangeView {
            added: names_of(graph, &diff.added),
            removed: names_of(graph, &diff.removed),
            retargeted: names_of(graph, &diff.retargeted),
            kept: diff.kept.len(),
            explanation: notes
                .explanation
                .as_ref()
                .filter(|explanation| &explanation.about == diff)
                .map(|explanation| ExplanationView {
                    text: explanation.text.clone(),
                    source: SourceView::from(&explanation.attribution),
                }),
        });

        let last_check = notes.last_check.as_ref().map(|check| CheckView {
            skill: name_of(graph, check.skill),
            passed: check.verdict.passed,
            feedback: check.verdict.feedback.clone(),
            source: SourceView::from(&check.attribution),
        });

        let removed: Vec<SkillId> = learner.adjustments().removed.iter().copied().collect();

        Self {
            llm: LlmView::new(llm, dashboard_url(user_id)),
            user_id,
            name: profile.name.clone(),
            levels: Level::ALL,
            options,
            skills,
            goal,
            gap,
            removed: names_of(graph, &removed),
            has_open_steps: steps.iter().any(|step| !step.done),
            steps,
            plans_source: notes.plans_attribution.as_ref().map(SourceView::from),
            progress,
            last_check,
            change,
        }
    }
}

pub(super) async fn index(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let page = IndexPage {
        llm: LlmView::new(&state.llm, "/".to_owned()),
        users: state.store.users().await?,
    };
    Ok(Html(page.render()?))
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
    let id = state.store.create_user(&Workspace::new(name)).await?;
    Ok(Redirect::to(&dashboard_url(id)))
}

#[derive(Deserialize)]
pub(super) struct OutageForm {
    #[serde(default)]
    back: String,
}

pub(super) async fn toggle_outage(
    State(state): State<AppState>,
    Form(form): Form<OutageForm>,
) -> Redirect {
    state.llm.toggle_outage();
    Redirect::to(if is_local_path(&form.back) {
        &form.back
    } else {
        "/"
    })
}

// Allowlist, not a prefix check: browsers read "/\\host" and control characters as off-site.
fn is_local_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-'))
}

pub(super) async fn dashboard(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
) -> Result<Html<String>, AppError> {
    let graph = state.graph().await?;
    let workspace = state.workspace(id).await?;
    let page = DashboardPage::build(id, &workspace, &graph, &state.llm);
    Ok(Html(page.render()?))
}

async fn update<F>(state: &AppState, id: UserId, change: F) -> Result<Redirect, AppError>
where
    F: FnOnce(&mut Learner, &SkillGraph) -> Result<(), AppError>,
{
    let graph = state.graph().await?;
    let mut workspace = state.workspace(id).await?;
    change(&mut workspace.learner, &graph)?;
    state.save(id, &mut workspace).await?;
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
    let mut graph = state.graph().await?;
    let mut workspace = state.workspace(id).await?;

    let profile = workspace.learner.profile();
    let outcome = goal::map_goal(state.llm.client(), form.kind, &title, profile, &graph).await;
    let MappedGoal {
        mut requirements,
        new_skills,
    } = outcome.value;
    for (name, level) in new_skills {
        let skill = state.create_skill(&mut graph, &name).await?;
        requirements.insert(skill, level);
    }

    let goal = Goal {
        kind: form.kind,
        title,
        requirements,
    };
    workspace.learner.set_goal(goal, &graph);
    workspace.notes.goal = Some(outcome.attribution);
    state.save(id, &mut workspace).await?;
    Ok(Redirect::to(&dashboard_url(id)))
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
    let mut workspace = state.workspace(id).await?;

    let skill = if form.new_name.trim().is_empty() {
        let raw = form
            .skill
            .parse()
            .map_err(|_| AppError::BadInput("pick a skill or name a new one".to_owned()))?;
        known(&graph, SkillId::new(raw))?
    } else {
        state.create_skill(&mut graph, &form.new_name).await?
    };

    workspace.learner.add_to_gap(skill, form.level, &graph);
    state.save(id, &mut workspace).await?;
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

pub(super) async fn explain_change(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
) -> Result<Redirect, AppError> {
    let graph = state.graph().await?;
    let mut workspace = state.workspace(id).await?;
    let (Some(facts), Some(about)) = (
        change_facts(&workspace.learner, &graph),
        workspace.learner.last_change().cloned(),
    ) else {
        return Err(AppError::BadInput(
            "the path has not changed yet".to_owned(),
        ));
    };

    let outcome = explain::explain_change(state.llm.client(), &facts).await;
    workspace.notes.explanation = Some(Explanation {
        about,
        text: outcome.value,
        attribution: outcome.attribution,
    });
    state.save(id, &mut workspace).await?;
    Ok(Redirect::to(&dashboard_url(id)))
}

pub(super) async fn personalise(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
) -> Result<Redirect, AppError> {
    let graph = state.graph().await?;
    let mut workspace = state.workspace(id).await?;

    let outcome = steps::personalise(
        state.llm.client(),
        &workspace.learner,
        &graph,
        &workspace.notes.plans,
    )
    .await;
    // A failed call keeps earlier personalised plans instead of wiping them.
    workspace.notes.plans.extend(outcome.value);
    workspace.notes.plans_attribution = Some(outcome.attribution);
    state.save(id, &mut workspace).await?;
    Ok(Redirect::to(&dashboard_url(id)))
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

// Same limit as the form field; a hand-made request cannot log more in one go.
const MAX_LOG_MINUTES: u32 = 6000;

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
        Ok(learner.log_time(skill, form.minutes.min(MAX_LOG_MINUTES))?)
    })
    .await
}

pub(super) async fn start_check(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
) -> Result<Redirect, AppError> {
    let graph = state.graph().await?;
    let mut workspace = state.workspace(id).await?;
    let step = *workspace
        .learner
        .path()
        .open_step(skill)
        .ok_or(PathError::UnknownStep(skill))?;

    let name = name_of(&graph, skill);
    let outcome = assess::make_quiz(state.llm.client(), &name, step.from, step.to).await;
    let note = QuizNote {
        quiz: outcome.value,
        attribution: outcome.attribution,
    };
    workspace.notes.quizzes.insert(skill, note);
    state.save(id, &mut workspace).await?;
    Ok(Redirect::to(&dashboard_url(id)))
}

// Fixed fields because urlencoded forms cannot deserialize a repeated key into a Vec.
#[derive(Deserialize)]
pub(super) struct CheckForm {
    #[serde(default)]
    answer_1: String,
    #[serde(default)]
    answer_2: String,
    #[serde(default)]
    answer_3: String,
}

pub(super) async fn submit_check(
    State(state): State<AppState>,
    Path((id, skill)): Path<(UserId, SkillId)>,
    Form(form): Form<CheckForm>,
) -> Result<Redirect, AppError> {
    let graph = state.graph().await?;
    let mut workspace = state.workspace(id).await?;
    let step = *workspace
        .learner
        .path()
        .open_step(skill)
        .ok_or(PathError::UnknownStep(skill))?;
    let Some(note) = workspace.notes.quizzes.get(&skill) else {
        return Err(AppError::BadInput(
            "start the knowledge check first".to_owned(),
        ));
    };

    let mut answers: [String; QUESTION_COUNT] = [form.answer_1, form.answer_2, form.answer_3];
    let answers = &mut answers[..note.quiz.questions.len().min(QUESTION_COUNT)];
    let name = name_of(&graph, skill);
    let outcome = assess::assess(state.llm.client(), &name, step.to, &note.quiz, answers).await;

    if outcome.value.passed {
        workspace.learner.complete_step(skill, now(), &graph)?;
    }
    workspace.notes.last_check = Some(CheckResult {
        skill,
        verdict: outcome.value,
        attribution: outcome.attribution,
    });
    state.save(id, &mut workspace).await?;
    Ok(Redirect::to(&dashboard_url(id)))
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
    fn redirect_targets_must_be_plain_local_paths() {
        assert!(is_local_path("/"));
        assert!(is_local_path("/u/12"));
        for hostile in [
            "",
            "//evil.example",
            "/\\evil.example",
            "https://evil.example",
            "/u/1\n",
            "/u/1?x=//e",
        ] {
            assert!(!is_local_path(hostile), "{hostile:?} must be rejected");
        }
    }

    #[test]
    fn pace_reads_as_faster_slower_or_on_estimate() {
        assert_eq!(describe_pace(0.5), "2.0× faster");
        assert_eq!(describe_pace(1.5), "1.5× slower");
        assert_eq!(describe_pace(1.02), "on estimate");
    }

    #[test]
    fn pace_tone_is_good_when_faster_and_a_warning_when_slower() {
        assert_eq!(pace_tone(0.5), "success");
        assert_eq!(pace_tone(1.5), "warning");
        assert_eq!(pace_tone(1.0), "");
    }

    #[test]
    fn level_dots_fill_up_to_the_level() {
        assert_eq!(level_dots(None), [false; 4]);
        assert_eq!(
            level_dots(Some(Level::Intermediate)),
            [true, true, false, false]
        );
    }

    #[test]
    fn gap_meter_marks_what_is_known_and_what_is_missing() {
        assert_eq!(
            gap_meter(Some(Level::Beginner), Level::Advanced),
            ["on", "need", "need", ""]
        );
        assert_eq!(gap_meter(None, Level::Beginner), ["need", "", "", ""]);
    }

    #[test]
    fn percent_is_capped_and_safe_for_zero() {
        assert_eq!(percent_of(45, 1200), 3);
        assert_eq!(percent_of(5000, 1200), 100);
        assert_eq!(percent_of(10, 0), 0);
    }

    #[test]
    fn minutes_format_as_hours_and_minutes() {
        assert_eq!(format_minutes(45), "45m");
        assert_eq!(format_minutes(120), "2h");
        assert_eq!(format_minutes(135), "2h 15m");
    }
}
