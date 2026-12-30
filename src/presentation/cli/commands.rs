//! Complete Clap command definitions for `tks` mirroring existing Asodya Tasks capabilities.

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "tks",
    version = env!("CARGO_PKG_VERSION"),
    about = "Command-line client for Asodya Tasks (human and AI agent workflows).",
    propagate_version = true
)]
pub struct Cli {
    /// Emit structured JSON envelope to stdout.
    #[arg(long, global = true)]
    pub json: bool,

    /// Emit newline-delimited JSON objects to stdout.
    #[arg(long, global = true)]
    pub jsonl: bool,

    /// Comma-separated fields to project in JSON/JSONL output (for example id,key,title,status,due).
    #[arg(long, global = true)]
    pub fields: Option<String>,

    /// Preview validated payload and resolved IDs without sending write requests.
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// Skip confirmation prompts on destructive commands.
    #[arg(short = 'y', long, global = true)]
    pub yes: bool,

    /// Never read interactive input from stdin.
    #[arg(long, global = true)]
    pub no_input: bool,

    /// Override gateway HTTPS base URL (defaults to https://api.asodya.com).
    #[arg(long, global = true, hide = true, env = "TKS_GATEWAY_URL")]
    pub gateway_url: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Sign in through auth.asodya.com and store the device session in OS secure storage.
    Login(LoginArgs),
    /// Revoke the active session on api.asodya.com and remove it from OS secure storage.
    Logout,
    /// Show the currently signed-in Asodya account.
    Whoami,
    /// Verify gateway connectivity, session status, legal consent, and CLI version.
    Doctor,
    /// Check public Tasks backend health and version.
    Health,
    /// Check for or install the latest published stable release of tks.
    Update(UpdateArgs),
    /// Manage non-secret local preferences (default-workspace, default-output).
    #[command(subcommand)]
    Config(ConfigCmd),
    /// Shorthand for `tks task list`.
    Ls(TaskListArgs),
    /// Manage tasks and subtasks.
    #[command(subcommand, visible_alias = "t")]
    Task(TaskCmd),
    /// Manage task comments.
    #[command(subcommand)]
    Comment(CommentCmd),
    /// Manage task-to-task links (blocks, blocked_by, relates_to, duplicates).
    #[command(subcommand)]
    Link(LinkCmd),
    /// Manage external resource links attached to a task.
    #[command(subcommand)]
    ExtLink(ExtLinkCmd),
    /// Manage task assignees (humans and workspace agents).
    #[command(subcommand)]
    Assign(AssignCmd),
    /// Upload, list, download, and delete task file attachments.
    #[command(subcommand)]
    Attach(AttachCmd),
    /// Manage task recurrence schedules and complete recurring occurrences.
    #[command(subcommand)]
    Schedule(ScheduleCmd),
    /// Manage task reminders and due notifications.
    #[command(subcommand)]
    Reminder(ReminderCmd),
    /// Manage public task sharing preview and visibility.
    #[command(subcommand)]
    Share(ShareCmd),
    /// Manage workspaces, members, invites, and workspace activity.
    #[command(subcommand, visible_alias = "ws")]
    Workspace(WorkspaceCmd),
    /// Manage structured projects and project sections.
    #[command(subcommand, visible_alias = "proj")]
    Project(ProjectCmd),
    /// Manage task lists and list groups.
    #[command(subcommand)]
    List(ListCmd),
    /// Manage workspace tags and task tag attachments.
    #[command(subcommand)]
    Tag(TagCmd),
    /// Manage workspace workflow flags.
    #[command(subcommand)]
    Flag(FlagCmd),
    /// Manage life/focus roles, role bindings, and role planning buckets.
    #[command(subcommand)]
    Role(RoleCmd),
    /// Manage goals and goal links.
    #[command(subcommand)]
    Goal(GoalCmd),
    /// Review, edit, apply, or discard AI task drafts.
    #[command(subcommand)]
    Draft(DraftCmd),
    /// Manage workspace cycles (sprints) and cycle tasks.
    #[command(subcommand)]
    Cycle(CycleCmd),
    /// Manage workspace milestones and milestone tasks.
    #[command(subcommand)]
    Milestone(MilestoneCmd),
    /// Manage and execute saved views.
    #[command(subcommand)]
    View(ViewCmd),
    /// Manage workspace webhooks and inspect delivery logs.
    #[command(subcommand)]
    Webhook(WebhookCmd),
    /// Register, rotate, and revoke workspace agents.
    #[command(subcommand)]
    Agent(AgentCmd),
}

#[derive(Debug, Args)]
pub struct LoginArgs {
    /// Attempt to open the auth.asodya.com URL in the default browser automatically.
    #[arg(long)]
    pub open: bool,
}

#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// Only check whether a newer stable release is available without installing.
    #[arg(long)]
    pub check: bool,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCmd {
    /// List configured non-secret preferences.
    List,
    /// Read one preference key.
    Get { key: String },
    /// Set a preference key (default-workspace, default-output).
    Set { key: String, value: String },
    /// Remove a preference key.
    Unset { key: String },
}

#[derive(Debug, Args, Clone)]
pub struct TaskListArgs {
    /// Built-in smart view: all, my_day, important, planned, assigned_to_me, inbox, completed.
    #[arg(long, default_value = "all")]
    pub view: String,
    /// Workspace ID, prefix, slug, name, or `all`.
    #[arg(short = 'w', long)]
    pub workspace: Option<String>,
    /// Filter by project ID, prefix, or name.
    #[arg(short = 'p', long)]
    pub project: Option<String>,
    /// Show only standalone tasks (not linked to any project).
    #[arg(long)]
    pub standalone: bool,
    /// Filter by task list ID, prefix, or name.
    #[arg(short = 'l', long)]
    pub list: Option<String>,
    /// Comma-separated statuses: idea,todo,in_progress,completed,cancelled.
    #[arg(short = 's', long)]
    pub status: Option<String>,
    /// Filter by priority (1 to 4).
    #[arg(long)]
    pub priority: Option<i64>,
    /// Show only important tasks.
    #[arg(long)]
    pub important: bool,
    /// Filter by role ID, prefix, or name (includes inherited container/ancestor bindings).
    #[arg(long)]
    pub role: Option<String>,
    /// Filter by goal ID, prefix, or title (includes inherited container/ancestor links).
    #[arg(long)]
    pub goal: Option<String>,
    /// Filter by parent task reference.
    #[arg(long)]
    pub parent: Option<String>,
    /// Include child subtasks in listing (defaults to true to match All Tasks sync).
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    pub include_subtasks: bool,
    /// Filter by due date: today, overdue, week, month, none, YYYY-MM-DD, or YYYY-MM-DD..YYYY-MM-DD.
    #[arg(long)]
    pub due: Option<String>,
    /// Filter by keyword across title, task_key, and ID prefix.
    #[arg(short = 'q', long)]
    pub search: Option<String>,
    /// Maximum items to return (ignored when --all is set).
    #[arg(long, default_value_t = 100)]
    pub limit: usize,
    /// Drain all cursor pages up to 10,000 items.
    #[arg(long)]
    pub all: bool,
    /// Sort order: due, priority, updated, position.
    #[arg(long)]
    pub sort: Option<String>,
    /// Group text output by status or priority.
    #[arg(long)]
    pub group_by: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum TaskCmd {
    /// List tasks with structured static filters.
    #[command(visible_alias = "ls")]
    List(TaskListArgs),
    /// Search tasks via server-side `GET /tasks/search`.
    Search {
        /// Search text.
        query: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        exclude_task: Option<String>,
        #[arg(long, default_value_t = 25)]
        limit: usize,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// View full details for one task (accepts UUID, prefix, or task_key).
    View {
        task_ref: String,
        #[arg(long)]
        subtasks: bool,
        #[arg(long)]
        comments: bool,
        #[arg(long)]
        links: bool,
        #[arg(long)]
        attachments: bool,
        #[arg(long)]
        activity: bool,
        #[arg(long)]
        schedule: bool,
        #[arg(long)]
        reminders: bool,
    },
    /// Create a new task or subtask.
    Create(TaskCreateArgs),
    /// Edit fields on an existing task (with optional optimistic revision lock).
    Edit(TaskEditArgs),
    /// Change task status and/or move across workspace, project, list, or parent task.
    Move(TaskMoveArgs),
    /// Mark a task completed (or complete one recurring occurrence with --occurrence).
    Done {
        task_ref: String,
        /// Complete only the current recurring occurrence and roll schedule forward.
        #[arg(long)]
        occurrence: bool,
        /// Optional ISO-8601 completion timestamp when --occurrence is used.
        #[arg(long)]
        completed_at: Option<String>,
        #[arg(long)]
        revision: Option<i64>,
    },
    /// Reopen a completed or cancelled task back to `todo`.
    Reopen {
        task_ref: String,
        #[arg(long)]
        revision: Option<i64>,
    },
    /// Promote a `todo` task to a structured `work_item` (assigning a project task_key).
    Promote {
        task_ref: String,
        #[arg(short = 'p', long)]
        project: Option<String>,
        #[arg(short = 'l', long)]
        list: Option<String>,
    },
    /// Delete a task permanently.
    Delete { task_ref: String },
    /// Execute bulk create/edit/move/done/delete operations from a JSONL file or stdin (`-`).
    Batch {
        /// Path to JSONL file or `-` to read from stdin.
        file: String,
        /// Continue processing remaining lines when one operation fails.
        #[arg(long)]
        continue_on_error: bool,
    },
}

#[derive(Debug, Args)]
pub struct TaskCreateArgs {
    /// Task title.
    pub title: String,
    #[arg(short = 'w', long)]
    pub workspace: Option<String>,
    #[arg(short = 'p', long)]
    pub project: Option<String>,
    #[arg(short = 'l', long)]
    pub list: Option<String>,
    #[arg(long)]
    pub parent: Option<String>,
    #[arg(short = 's', long)]
    pub status: Option<String>,
    /// Priority 1 (highest) to 4 (lowest).
    #[arg(long)]
    pub priority: Option<i32>,
    #[arg(long)]
    pub important: bool,
    /// Task kind: todo or work_item.
    #[arg(long)]
    pub kind: Option<String>,
    #[arg(long)]
    pub start: Option<String>,
    #[arg(long)]
    pub due: Option<String>,
    #[arg(long)]
    pub my_day: Option<String>,
    #[arg(long)]
    pub horizon: Option<String>,
    #[arg(long)]
    pub horizon_key: Option<String>,
    #[arg(short = 'd', long)]
    pub description: Option<String>,
    #[arg(long)]
    pub description_file: Option<String>,
    #[arg(long)]
    pub description_stdin: bool,
    /// Checklist items (repeatable).
    #[arg(long = "checklist")]
    pub checklist: Vec<String>,
    /// Bind an existing role after creation.
    #[arg(long)]
    pub role: Option<String>,
    /// Link to an existing goal after creation (repeatable).
    #[arg(long = "goal")]
    pub goals: Vec<String>,
    /// Attach existing tag names or IDs after creation (repeatable).
    #[arg(long = "tag")]
    pub tags: Vec<String>,
}

#[derive(Debug, Args)]
pub struct TaskEditArgs {
    pub task_ref: String,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(short = 's', long)]
    pub status: Option<String>,
    #[arg(long)]
    pub priority: Option<i32>,
    #[arg(long)]
    pub important: Option<bool>,
    #[arg(long)]
    pub start: Option<String>,
    #[arg(long)]
    pub clear_start: bool,
    #[arg(long)]
    pub due: Option<String>,
    #[arg(long)]
    pub clear_due: bool,
    #[arg(long)]
    pub my_day: Option<String>,
    #[arg(long)]
    pub clear_my_day: bool,
    #[arg(long)]
    pub horizon: Option<String>,
    #[arg(long)]
    pub clear_horizon: bool,
    #[arg(long)]
    pub horizon_key: Option<String>,
    #[arg(short = 'd', long)]
    pub description: Option<String>,
    #[arg(long)]
    pub description_file: Option<String>,
    #[arg(long)]
    pub description_stdin: bool,
    #[arg(long)]
    pub clear_description: bool,
    /// Optimistic lock revision number (returns exit code 5 on 409 conflict).
    #[arg(long)]
    pub revision: Option<i64>,
}

#[derive(Debug, Args)]
pub struct TaskMoveArgs {
    pub task_ref: String,
    #[arg(short = 's', long)]
    pub status: Option<String>,
    #[arg(short = 'w', long)]
    pub workspace: Option<String>,
    #[arg(short = 'p', long)]
    pub project: Option<String>,
    #[arg(long)]
    pub clear_project: bool,
    #[arg(short = 'l', long)]
    pub list: Option<String>,
    #[arg(long)]
    pub clear_list: bool,
    #[arg(long)]
    pub parent: Option<String>,
    #[arg(long)]
    pub detach_parent: bool,
    #[arg(long)]
    pub position: Option<i64>,
    #[arg(long)]
    pub revision: Option<i64>,
}

#[derive(Debug, Subcommand)]
pub enum CommentCmd {
    List { task_ref: String },
    Add {
        task_ref: String,
        body: Option<String>,
        #[arg(long)]
        file: Option<String>,
        #[arg(long)]
        stdin: bool,
    },
    Edit {
        comment_id: String,
        body: String,
    },
    Delete { comment_id: String },
}

#[derive(Debug, Subcommand)]
pub enum LinkCmd {
    List { task_ref: String },
    Add {
        task_ref: String,
        /// Link type: blocks, blocked_by, relates_to, duplicates.
        link_type: String,
        target_task_ref: String,
    },
    Remove {
        task_ref: String,
        link_type: String,
        target_task_ref: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ExtLinkCmd {
    List { task_ref: String },
    Add {
        task_ref: String,
        #[arg(long)]
        source_app: String,
        #[arg(long)]
        resource_type: String,
        #[arg(long)]
        resource_id: String,
        #[arg(long)]
        label: Option<String>,
    },
    Remove { task_ref: String, link_id: String },
}

#[derive(Debug, Subcommand)]
pub enum AssignCmd {
    List { task_ref: String },
    Add {
        task_ref: String,
        /// Actor type: human or agent.
        #[arg(long, default_value = "human")]
        actor_type: String,
        #[arg(long)]
        actor_id: String,
    },
    Remove {
        task_ref: String,
        actor_type: String,
        actor_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AttachCmd {
    List { task_ref: String },
    Upload { task_ref: String, file: String },
    Download {
        attachment_id: String,
        #[arg(short = 'o', long)]
        output: Option<String>,
    },
    Delete { attachment_id: String },
}

#[derive(Debug, Subcommand)]
pub enum ScheduleCmd {
    Get { task_ref: String },
    /// Set schedule specification from a JSON string or `--file <path>`.
    Set {
        task_ref: String,
        #[arg(long)]
        spec_json: Option<String>,
        #[arg(long)]
        file: Option<String>,
    },
    CompleteOccurrence {
        task_ref: String,
        #[arg(long)]
        completed_at: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ReminderCmd {
    List { task_ref: String },
    Due {
        #[arg(long)]
        as_of: Option<String>,
    },
    Add {
        task_ref: String,
        #[arg(long)]
        at: String,
        #[arg(long, default_value = "notification")]
        kind: String,
    },
    Update {
        reminder_id: String,
        #[arg(long)]
        at: Option<String>,
        #[arg(long)]
        status: Option<String>,
    },
    Delete { reminder_id: String },
}

#[derive(Debug, Subcommand)]
pub enum ShareCmd {
    Preview {
        task_ref: String,
        #[arg(long)]
        include_description: Option<bool>,
        #[arg(long)]
        include_subtasks: Option<bool>,
    },
    Visibility {
        task_ref: String,
        /// private or public.
        visibility: String,
        #[arg(long)]
        include_description: Option<bool>,
        #[arg(long)]
        include_subtasks: Option<bool>,
    },
    /// Fetch a publicly shared task without authentication.
    Public { public_share_id: String },
}

#[derive(Debug, Subcommand)]
pub enum WorkspaceCmd {
    #[command(visible_alias = "ls")]
    List,
    View { workspace_ref: String },
    Create {
        name: String,
        #[arg(long, default_value = "personal")]
        kind: String,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        owner_app_id: Option<String>,
    },
    Edit {
        workspace_ref: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        allow_public_task_sharing: Option<bool>,
    },
    Delete { workspace_ref: String },
    Members { workspace_ref: String },
    AddMember {
        workspace_ref: String,
        user_uuid_id: String,
        #[arg(long, default_value = "editor")]
        role: String,
    },
    UpdateMember {
        workspace_ref: String,
        user_uuid_id: String,
        #[arg(long)]
        role: String,
    },
    RemoveMember {
        workspace_ref: String,
        user_uuid_id: String,
    },
    Invites { workspace_ref: String },
    CreateInvite {
        workspace_ref: String,
        #[arg(long, default_value = "editor")]
        role: String,
        #[arg(long)]
        expires_at: Option<String>,
        #[arg(long)]
        max_uses: Option<i64>,
    },
    RevokeInvite {
        workspace_ref: String,
        invite_id: String,
    },
    AcceptInvite { token: String },
    Activity { workspace_ref: String },
}

#[derive(Debug, Subcommand)]
pub enum ProjectCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    View {
        project_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Create {
        name: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        key_prefix: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    Edit {
        project_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    Delete {
        project_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Sections {
        project_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    CreateSection {
        project_ref: String,
        name: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        position: Option<i64>,
    },
    EditSection {
        project_ref: String,
        section_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        position: Option<i64>,
    },
    DeleteSection {
        project_ref: String,
        section_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ListCmd {
    #[command(visible_alias = "list")]
    Ls {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
    },
    Create {
        name: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
        #[arg(long)]
        group_id: Option<String>,
    },
    Edit {
        list_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
        #[arg(long)]
        standalone: bool,
        #[arg(long)]
        position: Option<i64>,
    },
    Delete {
        list_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Groups {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    CreateGroup {
        name: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
    },
    EditGroup {
        group_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        position: Option<i64>,
    },
    DeleteGroup {
        group_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum TagCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Create {
        name: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Delete {
        tag_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Attach {
        task_ref: String,
        tag_name_or_id: String,
    },
    Detach {
        task_ref: String,
        tag_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum FlagCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Create {
        name: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        bound_status: Option<String>,
        #[arg(long)]
        position: Option<i64>,
    },
    Edit {
        flag_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        bound_status: Option<String>,
        #[arg(long)]
        position: Option<i64>,
    },
    Delete {
        flag_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum RoleCmd {
    #[command(visible_alias = "ls")]
    List,
    Create {
        name: String,
        #[arg(short = 'd', long)]
        description: Option<String>,
    },
    Edit {
        role_ref: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(short = 'd', long)]
        description: Option<String>,
    },
    Delete { role_ref: String },
    Bindings,
    Bind {
        role_ref: String,
        /// Target type: workspace, project, list, or task.
        #[arg(long)]
        target_type: String,
        #[arg(long)]
        target_id: String,
    },
    Unbind {
        #[arg(long)]
        target_type: String,
        #[arg(long)]
        target_id: String,
    },
    Plan {
        #[arg(long)]
        horizon: Option<String>,
        #[arg(long)]
        horizon_key: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum GoalCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        horizon: Option<String>,
        #[arg(long)]
        horizon_key: Option<String>,
    },
    View { goal_ref: String },
    Create {
        title: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'd', long)]
        description: Option<String>,
        #[arg(long)]
        horizon: Option<String>,
        #[arg(long)]
        horizon_key: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        role: Option<String>,
    },
    Edit {
        goal_ref: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(short = 'd', long)]
        description: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        progress: Option<i64>,
    },
    Delete { goal_ref: String },
    Links { goal_ref: String },
    Link {
        goal_ref: String,
        /// Target type: project, list, or task.
        #[arg(long)]
        target_type: String,
        #[arg(long)]
        target_id: String,
    },
    Unlink {
        goal_ref: String,
        #[arg(long)]
        target_type: String,
        #[arg(long)]
        target_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DraftCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(long)]
        status: Option<String>,
    },
    View { draft_id: String },
    /// Fetch closed-catalog snapshot (`GET /drafts/catalog`).
    Catalog,
    Apply {
        draft_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'l', long)]
        list: Option<String>,
        /// Comma-separated item indices (0-based) or omit to apply all selected items.
        #[arg(long)]
        items: Option<String>,
    },
    Discard { draft_id: String },
}

#[derive(Debug, Subcommand)]
pub enum CycleCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
        #[arg(long)]
        state: Option<String>,
    },
    View {
        cycle_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Create {
        name: String,
        #[arg(long)]
        start_date: String,
        #[arg(long)]
        end_date: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
        #[arg(short = 'd', long)]
        description: Option<String>,
        #[arg(long)]
        state: Option<String>,
    },
    Edit {
        cycle_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        start_date: Option<String>,
        #[arg(long)]
        end_date: Option<String>,
        #[arg(long)]
        state: Option<String>,
    },
    Delete {
        cycle_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Tasks {
        cycle_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Assign {
        cycle_id: String,
        task_refs: Vec<String>,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Unassign {
        cycle_id: String,
        task_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MilestoneCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
        #[arg(long)]
        state: Option<String>,
    },
    View {
        milestone_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Create {
        name: String,
        #[arg(long)]
        target_date: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
        #[arg(short = 'd', long)]
        description: Option<String>,
        #[arg(long)]
        state: Option<String>,
    },
    Edit {
        milestone_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        target_date: Option<String>,
        #[arg(long)]
        state: Option<String>,
    },
    Delete {
        milestone_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Tasks {
        milestone_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Assign {
        milestone_id: String,
        task_refs: Vec<String>,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Unassign {
        milestone_id: String,
        task_ref: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ViewCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
    },
    View {
        view_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Create {
        name: String,
        #[arg(long, default_value = "list")]
        view_type: String,
        #[arg(long)]
        spec_json: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(short = 'p', long)]
        project: Option<String>,
    },
    Delete {
        view_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Run {
        view_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        cursor: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum WebhookCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Create {
        name: String,
        #[arg(long)]
        url: String,
        /// Comma-separated event names.
        #[arg(long)]
        events: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        signing_secret: Option<String>,
    },
    Edit {
        webhook_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        active: Option<bool>,
    },
    Delete {
        webhook_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Deliveries {
        webhook_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum AgentCmd {
    #[command(visible_alias = "ls")]
    List {
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Register {
        name: String,
        #[arg(long, default_value = "editor")]
        role: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
        #[arg(long)]
        agent_id: Option<String>,
    },
    Rotate {
        agent_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
    Revoke {
        agent_id: String,
        #[arg(short = 'w', long)]
        workspace: Option<String>,
    },
}
