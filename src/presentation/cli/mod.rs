pub mod commands;
pub mod handlers_core;
pub mod handlers_org;
pub mod render;

use std::io::{self, Write};

use clap::Parser;

use crate::{
    core::{
        error::{CliError, ExitCode},
        output::{OutputFormat, write_machine_output},
        settings,
    },
    dal::{
        local::{config_store, session::OsSessionStore},
        remote::gateway::GatewayClient,
    },
    domain::{models::auth::Session, services::auth::SessionStore},
};

use commands::{Cli, Commands};

pub struct RuntimeContext<'a> {
    pub gateway: &'a GatewayClient,
    pub store: &'a dyn SessionStore,
    pub format: OutputFormat,
    pub fields: Option<Vec<String>>,
    pub dry_run: bool,
    pub yes: bool,
    pub no_input: bool,
    pub default_workspace: Option<String>,
}

impl<'a> RuntimeContext<'a> {
    pub fn load_session(&self) -> Result<Option<Session>, CliError> {
        self.store.read().map_err(CliError::from)
    }

    pub fn require_session(&self) -> Result<Session, CliError> {
        match self.load_session()? {
            Some(s) if s.is_valid() => Ok(s),
            _ => Err(CliError::auth(
                "not_signed_in",
                "Not signed in. Run `tks login` to sign in via auth.asodya.com.",
            )),
        }
    }

    pub fn require_yes_or_confirm(&self, action_desc: &str) -> Result<(), CliError> {
        if self.yes {
            return Ok(());
        }
        if self.no_input || !crate::core::output::stdin_is_tty() || self.format.is_machine() {
            return Err(CliError::usage(
                "confirmation_required",
                format!("Destructive action ({action_desc}) requires --yes in non-interactive mode."),
            ));
        }
        eprint!("Confirm {action_desc}? Type 'yes' to continue: ");
        let _ = io::stderr().flush();
        let mut line = String::new();
        io::stdin()
            .read_line(&mut line)
            .map_err(|e| CliError::usage("stdin_read_failed", e.to_string()))?;
        if line.trim().eq_ignore_ascii_case("yes") {
            Ok(())
        } else {
            Err(CliError::usage("action_aborted", "Operation cancelled."))
        }
    }
}

pub fn run_from_env() -> i32 {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(err) => {
            let code = if err.use_stderr() {
                ExitCode::Usage.as_i32()
            } else {
                ExitCode::Ok.as_i32()
            };
            let _ = err.print();
            return code;
        }
    };

    let cfg = config_store::load_config();
    let env_fmt = std::env::var("TKS_OUTPUT")
        .ok()
        .or_else(|| std::env::var("TASKS_CLI_OUTPUT").ok())
        .or(cfg.default_output.clone());
    let format = OutputFormat::resolve(cli.json, cli.jsonl, env_fmt.as_deref());
    let gateway_url = cli
        .gateway_url
        .clone()
        .unwrap_or_else(|| settings::GATEWAY_URL.to_owned());

    let gateway = match GatewayClient::new(&gateway_url) {
        Ok(g) => g,
        Err(err) => return emit_error(&CliError::from(err), format),
    };
    let store = OsSessionStore;
    let ctx = RuntimeContext {
        gateway: &gateway,
        store: &store,
        format,
        fields: parse_fields(cli.fields.as_deref()),
        dry_run: cli.dry_run,
        yes: cli.yes,
        no_input: cli.no_input || !crate::core::output::stdin_is_tty(),
        default_workspace: cfg.default_workspace.clone(),
    };

    let mut out = io::stdout().lock();
    match dispatch(&ctx, cli.command, &mut out) {
        Ok(()) => ExitCode::Ok.as_i32(),
        Err(err) => emit_error(&err, format),
    }
}

pub fn run_with_context<W: Write>(
    ctx: &RuntimeContext<'_>,
    args: &[&str],
    out: &mut W,
) -> Result<(), CliError> {
    let cli = Cli::try_parse_from(args)
        .map_err(|e| CliError::usage("invalid_arguments", e.to_string()))?;
    let local_ctx = RuntimeContext {
        gateway: ctx.gateway,
        store: ctx.store,
        format: if cli.json || cli.jsonl {
            OutputFormat::resolve(cli.json, cli.jsonl, None)
        } else {
            ctx.format
        },
        fields: parse_fields(cli.fields.as_deref()).or_else(|| ctx.fields.clone()),
        dry_run: cli.dry_run || ctx.dry_run,
        yes: cli.yes || ctx.yes,
        no_input: cli.no_input || ctx.no_input,
        default_workspace: ctx.default_workspace.clone(),
    };
    dispatch(&local_ctx, cli.command, out)
}

pub fn dispatch<W: Write>(
    ctx: &RuntimeContext<'_>,
    command: Commands,
    out: &mut W,
) -> Result<(), CliError> {
    match command {
        Commands::Login(args) => handlers_core::handle_login(ctx, args, out),
        Commands::Logout => handlers_core::handle_logout(ctx, out),
        Commands::Whoami => handlers_core::handle_whoami(ctx, out),
        Commands::Doctor => handlers_core::handle_doctor(ctx, out),
        Commands::Health => handlers_core::handle_health(ctx, out),
        Commands::Update(args) => handlers_core::handle_update(ctx, args, out),
        Commands::Config(cmd) => handlers_core::handle_config(ctx, cmd, out),
        Commands::Ls(args) => handlers_core::handle_task_list(ctx, args, out),
        Commands::Task(cmd) => handlers_core::handle_task(ctx, cmd, out),
        Commands::Comment(cmd) => handlers_core::handle_comment(ctx, cmd, out),
        Commands::Link(cmd) => handlers_core::handle_link(ctx, cmd, out),
        Commands::ExtLink(cmd) => handlers_core::handle_ext_link(ctx, cmd, out),
        Commands::Assign(cmd) => handlers_core::handle_assign(ctx, cmd, out),
        Commands::Attach(cmd) => handlers_core::handle_attach(ctx, cmd, out),
        Commands::Schedule(cmd) => handlers_core::handle_schedule(ctx, cmd, out),
        Commands::Reminder(cmd) => handlers_core::handle_reminder(ctx, cmd, out),
        Commands::Share(cmd) => handlers_core::handle_share(ctx, cmd, out),
        Commands::Workspace(cmd) => handlers_org::handle_workspace(ctx, cmd, out),
        Commands::Project(cmd) => handlers_org::handle_project(ctx, cmd, out),
        Commands::List(cmd) => handlers_org::handle_list(ctx, cmd, out),
        Commands::Tag(cmd) => handlers_org::handle_tag(ctx, cmd, out),
        Commands::Flag(cmd) => handlers_org::handle_flag(ctx, cmd, out),
        Commands::Role(cmd) => handlers_org::handle_role(ctx, cmd, out),
        Commands::Goal(cmd) => handlers_org::handle_goal(ctx, cmd, out),
        Commands::Draft(cmd) => handlers_org::handle_draft(ctx, cmd, out),
        Commands::Cycle(cmd) => handlers_org::handle_cycle(ctx, cmd, out),
        Commands::Milestone(cmd) => handlers_org::handle_milestone(ctx, cmd, out),
        Commands::View(cmd) => handlers_org::handle_view(ctx, cmd, out),
        Commands::Webhook(cmd) => handlers_org::handle_webhook(ctx, cmd, out),
        Commands::Agent(cmd) => handlers_org::handle_agent(ctx, cmd, out),
    }
}

pub fn emit_result<W: Write>(
    ctx: &RuntimeContext<'_>,
    out: &mut W,
    data: serde_json::Value,
    text_renderer: impl FnOnce(&serde_json::Value) -> String,
) -> Result<(), CliError> {
    if ctx.format.is_machine() {
        write_machine_output(out, ctx.format, data, ctx.fields.as_deref())
            .map_err(|e| CliError::network("stdout_write_failed", e.to_string()))?;
    } else {
        let rendered = text_renderer(&data);
        write!(out, "{rendered}")
            .map_err(|e| CliError::network("stdout_write_failed", e.to_string()))?;
        if !rendered.is_empty() && !rendered.ends_with('\n') {
            writeln!(out)
                .map_err(|e| CliError::network("stdout_write_failed", e.to_string()))?;
        }
    }
    Ok(())
}

fn emit_error(err: &CliError, format: OutputFormat) -> i32 {
    if format.is_machine() {
        let mut stdout = io::stdout().lock();
        let _ = writeln!(
            stdout,
            "{}",
            serde_json::to_string_pretty(&err.to_json()).unwrap_or_default()
        );
    } else {
        eprintln!("Error [{}]: {}", err.code, err.message);
        if let Some(details) = &err.details {
            eprintln!("Details: {}", serde_json::to_string(details).unwrap_or_default());
        }
    }
    err.exit_code.as_i32()
}

fn parse_fields(raw: Option<&str>) -> Option<Vec<String>> {
    raw.map(|s| {
        s.split(',')
            .map(|part| part.trim().to_owned())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
    })
    .filter(|v| !v.is_empty())
}
