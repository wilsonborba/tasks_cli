# Tasks CLI (`tks`)

Command-line client for Asodya Tasks on Linux and macOS. Sign in once through `auth.asodya.com`, then manage workspaces, projects, lists, tasks, subtasks, roles, goals, comments, links, attachments, schedules, reminders, AI drafts, cycles, milestones, saved views, webhooks, and workspace agents directly from the terminal or from AI agents.

## Install

Install the latest published stable release:

```sh
curl -fsSL https://tasks.asodya.com/cli.sh | bash
```

Or build from source with Rust 1.91.1 or newer:

```sh
cargo build --locked --release
cargo install --locked --path .
tks --version
```

Update an existing installation in place:

```sh
tks update --check
tks update
```

## Sign In

```sh
tks login
tks whoami
tks doctor
tks logout
```

`tks login` prints a `https://auth.asodya.com/login` URL and a 4-character verification code. Complete sign-in in your browser, return to the terminal, and press Enter (zero polling). Credentials (`sid` and `csrf`) are saved strictly in OS secure storage (Linux Secret Service or kernel keyring, or macOS Keychain), never in plaintext files.

## Common Commands

```sh
# Set a default workspace (non-secret local config)
tks config set default-workspace Personal

# List tasks with structured static filters (human table or agent JSON)
tks ls --status todo,in_progress --priority 1 --json
tks ls --role Researcher --goal "Graduate 2027" --fields id,key,title,status,due --jsonl
tks ls --group-by status

# View, create, edit, move, complete, reopen, promote, delete
tks task view ME-42 --subtasks --comments --attachments
tks task create "Prepare Q1 review" --project "Master Eletronics" --due 2026-12-31 --priority 2 --dry-run
tks task edit ME-42 --priority 1 --revision 3
tks task move ME-42 --status in_progress --list Thesis
tks task done ME-42
tks task done ME-42 --occurrence
tks task reopen ME-42
tks task promote <task-ref> --project "Master Eletronics"
tks task delete ME-42 --yes

# Bulk JSONL operations for AI agents
tks task batch ops.jsonl --dry-run --json

# Hierarchy, alignment, collaboration, and AI drafts
tks workspace list
tks project list
tks list ls
tks role list
tks role bind Researcher --target-type project --target-id "Master Eletronics"
tks goal list
tks comment add ME-42 "Verified test results"
tks attach upload ME-42 ./report.pdf
tks draft list
tks draft apply <draft-id> --dry-run
```

## Agent Automation Guarantees

- **Non-interactive safety**: When stdin is not a TTY (or `--no-input` is set), `tks` never hangs on prompts. Destructive deletes require `--yes`.
- **Machine output**: Pass `--json`, `--jsonl`, or set `TKS_OUTPUT=json` to print strict JSON on `stdout` and diagnostics on `stderr`.
- **Compact context**: Use `--fields id,key,title,status,due` to project only required fields.
- **Safe previews**: Pass `--dry-run` on any write command to inspect resolved IDs and request payloads without mutating data.
- **Deterministic exit codes**: `0` OK, `2` usage/validation error, `3` authentication required/expired, `4` resource not found/ambiguous, `5` optimistic revision conflict (`409`), `6` gateway/network error.
