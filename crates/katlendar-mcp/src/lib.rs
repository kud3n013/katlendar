use chrono::{Local, NaiveDate, NaiveDateTime};
use katlendar_core::{
    agent::{Client as AgentClient, Error as AgentError},
    api::{Command, EventRequest, NoteOf, Outcome, Query, Refusal, TaskRequest},
    checklist::Spot,
    focus::FocusAction,
    ipc::{self, Request as IpcRequest, Response as IpcResponse},
    store::{OpenError, Store},
};
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler,
};
use serde::{Deserialize, Serialize};

// Every tool's arguments deny unknown fields, those of a tool that takes none
// too: an argument passed over would leave the agent believing it was heard.
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
// clients expect `properties` in every schema, and an empty struct has none
#[schemars(extend("properties" = {}))]
pub struct NoArgs {}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgendaArgs {
    /// ISO date, for example 2026-12-12.
    pub from: String,
    /// Number of days to include.
    pub days: u32,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TasksArgs {
    /// Optional task-list id.
    pub list: Option<u64>,
    /// If true, omit completed and archived tasks.
    pub open: bool,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IdArgs {
    /// The task or event id.
    pub id: u64,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartFocusTimerArgs {
    /// The task id, or null for the task whose block is on the calendar now.
    pub task: Option<u64>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskFocusTimerArgs {
    /// The task id.
    pub task: u64,
    /// True to have the timer start by itself in this task's blocks, false to keep it off there.
    pub on: bool,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleArgs {
    /// The task id.
    pub task: u64,
    /// Local date and time in YYYY-MM-DD HH:MM format.
    pub start: String,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DueArgs {
    /// The task id.
    pub task: u64,
    /// ISO date, or null to clear the due date.
    pub due: Option<String>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubtaskArgs {
    /// The task id.
    pub task: u64,
    /// Which subtask, counted from 0: the task's subtasks are the checklist lines (`- [ ] ...`) of its notes, in order, outside code blocks.
    pub index: usize,
    /// True to tick it, false to untick it.
    pub done: bool,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveSubtaskArgs {
    /// The task id.
    pub task: u64,
    /// The subtask to move, counted from 0 as in tick_subtask. All that is under it goes along.
    pub from: usize,
    /// The subtask it goes before, on its level, counted as they are now; the number of subtasks puts it last, under nothing. Give this or one of before, after and under.
    pub to: Option<usize>,
    /// Put it beside this subtask, before it.
    pub before: Option<usize>,
    /// Put it beside this subtask, after it and all that is under it.
    pub after: Option<usize>,
    /// Put it under this subtask, as the last one there.
    pub under: Option<usize>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddSubtaskArgs {
    /// The task id.
    pub task: u64,
    /// Its words, on one line; Markdown is kept.
    pub text: String,
    /// Put it beside this subtask, before it. At most one of before, after and under; with none it goes to the end of the checklist.
    pub before: Option<usize>,
    /// Put it beside this subtask, after it and all that is under it.
    pub after: Option<usize>,
    /// Put it under this subtask, as the last one there.
    pub under: Option<usize>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubtasksArgs {
    /// The task id.
    pub task: u64,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSubtaskArgs {
    /// The task id.
    pub task: u64,
    /// Which subtask, counted from 0 as in tick_subtask.
    pub index: usize,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameTaskArgs {
    /// The task id.
    pub id: u64,
    /// Its new name; blank or the same name changes nothing.
    pub title: String,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameSubtaskArgs {
    /// The task id.
    pub task: u64,
    /// Which subtask, counted from 0 as in tick_subtask.
    pub index: usize,
    /// Its new words, on one line; Markdown is kept. Blank words change nothing.
    pub text: String,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveTaskArgs {
    /// The task to move.
    pub id: u64,
    /// The task it goes beside.
    pub next_to: u64,
    /// True to put it after next_to, false before.
    pub after: bool,
    /// Optional task-list id to move it to as well; 0 is the Inbox.
    pub list: Option<u64>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NameArgs {
    /// Name to add.
    pub name: String,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanArgs {
    /// Optional task-list id; omit to plan all open tasks.
    pub list: Option<u64>,
    /// Optional local time. Defaults to now.
    pub now: Option<String>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FreeTimeArgs {
    /// Local date and time to search from.
    pub from: String,
    /// Required contiguous minutes.
    pub minutes: i64,
    /// Optional task id so frame rules apply.
    pub task: Option<u64>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTaskArgs {
    /// Task title.
    pub title: String,
    /// Optional notes, in Markdown. Each checklist line (`- [ ] ...`) is a subtask; one indented under another is under it.
    pub notes: Option<String>,
    /// ISO due date.
    pub due: Option<String>,
    /// ISO date before which the task must not be scheduled. This is a planning constraint, not a due date.
    pub earliest: Option<String>,
    /// Estimated duration in minutes; required when start is supplied and used by the planner when omitted.
    pub duration: Option<i64>,
    /// Priority from 0 (none), 1-3 (high), 4-5 (medium), through 6-9 (low).
    pub priority: Option<u8>,
    /// Optional task-list id; 0 is the Inbox.
    pub list: Option<u64>,
    /// Tags to attach; each tag must be non-empty and contain no whitespace.
    pub tags: Option<Vec<String>>,
    /// Optional first block start, in local YYYY-MM-DD HH:MM format. The current core API creates tasks with a first block, so omitted start uses now.
    pub start: Option<String>,
}
#[derive(Debug, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateEventArgs {
    /// Event title.
    pub title: String,
    /// Optional notes.
    pub notes: Option<String>,
    /// Local start in YYYY-MM-DD HH:MM format.
    pub start: String,
    /// Optional local end; defaults to start plus 30 minutes.
    pub end: Option<String>,
    /// Whether this is an all-day event.
    pub all_day: Option<bool>,
    /// Optional calendar id; omit to use the configured default calendar.
    pub calendar: Option<u64>,
}
#[derive(Debug, Serialize)]
struct CreatedIds {
    event_id: Option<u64>,
    task_id: Option<u64>,
}
#[derive(Debug, Serialize)]
struct MutationResult<T> {
    ok: bool,
    route: &'static str,
    result: Option<T>,
    refusal: Option<Refusal>,
    created: Option<CreatedIds>,
}

#[derive(Clone)]
pub struct KatlendarMcp {
    tool_router: ToolRouter<Self>,
}
impl KatlendarMcp {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
    fn store_error(error: OpenError) -> McpError {
        let message = match error {
            // the store is only opened when no window answered on the socket
            OpenError::AlreadyOpen => format!(
                "Katlendar is open, but its window did not answer at {}; start the MCP server \
                 with the same XDG_RUNTIME_DIR as the window",
                ipc::endpoint_path().display()
            ),
            OpenError::NoData => {
                "Katlendar has no data yet; open it once before using the MCP server".into()
            }
            OpenError::Unreadable(file) => format!(
                "Katlendar's file {} can't be read; it was left as it is",
                file.display()
            ),
            OpenError::LockUnavailable => "Katlendar's data lock could not be acquired".into(),
        };
        McpError::internal_error(message, None)
    }
    fn open() -> Result<Store, McpError> {
        Store::open().map_err(Self::store_error)
    }
    fn result<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
        let text = serde_json::to_string(value)
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
    }
    fn parse_date(value: &str) -> Result<NaiveDate, McpError> {
        NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map_err(|e| McpError::invalid_params(format!("invalid date: {e}"), None))
    }
    fn parse_datetime(value: &str) -> Result<NaiveDateTime, McpError> {
        NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
            .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M"))
            .map_err(|e| McpError::invalid_params(format!("invalid date/time: {e}"), None))
    }
    /// The place beside or under a subtask that at most one of these names.
    fn spot(
        before: Option<usize>,
        after: Option<usize>,
        under: Option<usize>,
    ) -> Result<Option<Spot>, McpError> {
        let mut spots = [
            before.map(Spot::Before),
            after.map(Spot::After),
            under.map(Spot::Under),
        ]
        .into_iter()
        .flatten();
        match (spots.next(), spots.next()) {
            (spot, None) => Ok(spot),
            _ => Err(McpError::invalid_params(
                "give only one of before, after and under",
                None,
            )),
        }
    }
    fn mutation(
        command: Command,
        now: NaiveDateTime,
        preview: bool,
    ) -> Result<CallToolResult, McpError> {
        if !preview {
            return Self::agent_mutation(command, now, None);
        }

        let request = IpcRequest::Preview {
            command: command.clone(),
            now,
        };
        match ipc::request(&request) {
            Ok(IpcResponse::Preview { result }) => Self::result(&MutationResult {
                ok: result.is_ok(),
                route: "gui",
                result: result.clone().ok(),
                refusal: result.err(),
                created: None,
            }),
            Ok(IpcResponse::Error { message }) => Err(McpError::internal_error(message, None)),
            Ok(_) => Err(McpError::internal_error("unexpected IPC response", None)),
            Err(ipc::Error::EndpointUnavailable(_)) => {
                let store = Self::open()?;
                let result = store.data.clone().run(command, now);
                Self::result(&MutationResult::<Outcome> {
                    ok: result.is_ok(),
                    route: "store",
                    result: result.clone().ok(),
                    refusal: result.err(),
                    created: None,
                })
            }
            Err(error) => Err(Self::agent_error(AgentError::Ipc(error))),
        }
    }
    fn query(query: Query) -> Result<CallToolResult, McpError> {
        match AgentClient::new().ask(query) {
            Ok(answer) => Self::result(&answer),
            Err(error) => Err(Self::agent_error(error)),
        }
    }

    fn focus(focus: FocusAction) -> Result<CallToolResult, McpError> {
        Self::mutation(Command::Focus { focus }, Local::now().naive_local(), false)
    }

    fn agent_error(error: AgentError) -> McpError {
        match error {
            AgentError::Open(error) => Self::store_error(error),
            error => McpError::internal_error(format!("agent access failed: {error:?}"), None),
        }
    }

    fn agent_mutation(
        command: Command,
        now: NaiveDateTime,
        created: Option<CreatedIds>,
    ) -> Result<CallToolResult, McpError> {
        match AgentClient::new().run(command, now) {
            Ok(outcome) => {
                let created = created.or(match &outcome {
                    Outcome::EventsAdded { event, .. } => Some(CreatedIds {
                        event_id: Some(*event),
                        task_id: None,
                    }),
                    _ => None,
                });
                Self::result(&MutationResult {
                    ok: true,
                    route: "agent",
                    result: Some(outcome),
                    refusal: None,
                    created,
                })
            }
            Err(AgentError::Refused(refusal)) => Self::result(&MutationResult::<Outcome> {
                ok: false,
                route: "agent",
                result: None,
                refusal: Some(refusal),
                created: None,
            }),
            Err(error) => Err(Self::agent_error(error)),
        }
    }
}
impl Default for KatlendarMcp {
    fn default() -> Self {
        Self::new()
    }
}

#[tool_router]
impl KatlendarMcp {
    #[tool(
        name = "agenda",
        description = "Read events. Uses the open GUI first, then a locked store fallback. from is an ISO date and days is the inclusive range length."
    )]
    pub async fn agenda(
        &self,
        Parameters(args): Parameters<AgendaArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::query(Query::Agenda {
            from: Self::parse_date(&args.from)?,
            days: args.days,
        })
    }
    #[tool(
        name = "tasks",
        description = "Read tasks, optionally for one list. open=true hides completed and archived tasks."
    )]
    pub async fn tasks(
        &self,
        Parameters(args): Parameters<TasksArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::query(Query::Tasks {
            list: args.list,
            open: args.open,
        })
    }
    #[tool(
        name = "collections",
        description = "Read calendar and task-list ids, names, colours and read_only before issuing mutations. read_only true: events can't be created, changed or deleted in that calendar, and tasks can't be created in or moved to that list; such a call is refused. A window older than this server leaves read_only out."
    )]
    pub async fn collections(
        &self,
        Parameters(NoArgs {}): Parameters<NoArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::query(Query::Collections)
    }
    #[tool(
        name = "find_free_time",
        description = "Find the first contiguous free planner slot at or after from. Task id is optional; when supplied, frame, earliest, and task-calendar rules apply. Read-only."
    )]
    pub async fn find_free_time(
        &self,
        Parameters(args): Parameters<FreeTimeArgs>,
    ) -> Result<CallToolResult, McpError> {
        if args.minutes <= 0 {
            return Err(McpError::invalid_params("minutes must be positive", None));
        }
        Self::query(Query::FreeTime {
            from: Self::parse_datetime(&args.from)?,
            minutes: args.minutes,
            task: args.task,
        })
    }
    #[tool(
        name = "plan_preview",
        description = "Preview automatic planning without saving. It simulates the core planner and returns a structured Planned outcome or refusal: made (new sessions), moved (sessions of flexible tasks with another time), late (of both, those after their due date) and left (tasks without a good time). Always preview before plan_apply when proposing changes."
    )]
    pub async fn plan_preview(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, McpError> {
        let now = args
            .now
            .as_deref()
            .map(Self::parse_datetime)
            .transpose()?
            .unwrap_or_else(|| Local::now().naive_local());
        Self::mutation(Command::Plan { list: args.list }, now, true)
    }
    #[tool(
        name = "plan_apply",
        description = "Apply automatic planning for open tasks, optionally one list. This mutates data and returns the structured outcome; it uses GUI undo/sync IPC first and store fallback second."
    )]
    pub async fn plan_apply(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, McpError> {
        let now = args
            .now
            .as_deref()
            .map(Self::parse_datetime)
            .transpose()?
            .unwrap_or_else(|| Local::now().naive_local());
        Self::mutation(Command::Plan { list: args.list }, now, false)
    }
    #[tool(
        name = "toggle_task",
        description = "Toggle completion. Mutating; GUI IPC first, store fallback second. Refusals are returned as structured refusal fields."
    )]
    pub async fn toggle_task(
        &self,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::ToggleTask { id: args.id },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "delete_task",
        description = "Delete a task and all its scheduled blocks. Mutating and irreversible; inspect tasks first."
    )]
    pub async fn delete_task(
        &self,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::DeleteTask { id: args.id },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "delete_event",
        description = "Delete one event or unschedule one task session. Mutating; locked/read-only events return a structured refusal. After a task's last session, the outcome's due says what became of its due date (day): with removed true it went too, as only scheduling had set it; with removed false it is still there and may be left over from scheduling, so ask the user whether to clear it with set_due."
    )]
    pub async fn delete_event(
        &self,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::DeleteEvent { id: args.id },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "schedule_task",
        description = "Add a scheduled block for an existing task at a local date/time. Each call adds one, beside any block the task already has; to move a task instead, unschedule its old block with delete_event. Mutating; use find_free_time first when avoiding conflicts."
    )]
    pub async fn schedule_task(
        &self,
        Parameters(args): Parameters<ScheduleArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::ScheduleTask {
                task: args.task,
                start: Self::parse_datetime(&args.start)?,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "reschedule_session",
        description = "Move a task session to the next planner-compatible free slot. Mutating; returns NoFreeTime as a structured refusal."
    )]
    pub async fn reschedule_session(
        &self,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::RescheduleSession { id: args.id },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "follow_up",
        description = "Book another session of the same length after a task session. Mutating; returns NoFreeTime as a structured refusal."
    )]
    pub async fn follow_up(
        &self,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::FollowUp { id: args.id },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "split_session",
        description = "End a currently running task session and plan its remainder. Mutating; only a session containing now can be split."
    )]
    pub async fn split_session(
        &self,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::SplitSession { id: args.id },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "set_due",
        description = "Set or clear a task due date. Mutating; due must be ISO date or null."
    )]
    pub async fn set_due(
        &self,
        Parameters(args): Parameters<DueArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::SetDue {
                task: args.task,
                due: args.due.as_deref().map(Self::parse_date).transpose()?,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "tick_subtask",
        description = "Tick or untick one subtask of a task. Subtasks are the Markdown checklist lines (`- [ ] ...`, `- [x] ...`) of the task's notes, and one indented under another is under it, to any depth. Ticking one leaves those under it and over it as they are. Mutating; returns how many of the task's subtasks are done, or a not_found refusal for an index past the last."
    )]
    pub async fn tick_subtask(
        &self,
        Parameters(args): Parameters<SubtaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::TickSubtask {
                of: NoteOf::Task(args.task),
                index: args.index,
                done: args.done,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "move_subtask",
        description = "Move one subtask of a task, with all that is under it, to another place and level of its checklist: before, after or under another subtask. Mutating; into itself changes nothing, and an index past the last returns not_found."
    )]
    pub async fn move_subtask(
        &self,
        Parameters(args): Parameters<MoveSubtaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        let of = NoteOf::Task(args.task);
        let spot = Self::spot(args.before, args.after, args.under)?;
        let command = match (args.to, spot) {
            (Some(to), None) => Command::MoveSubtask {
                of,
                from: args.from,
                to,
            },
            (None, Some(spot)) => Command::PlaceSubtask {
                of,
                index: args.from,
                spot,
            },
            _ => {
                return Err(McpError::invalid_params(
                    "give one of to, before, after and under",
                    None,
                ))
            }
        };
        Self::mutation(command, Local::now().naive_local(), false)
    }
    #[tool(
        name = "subtasks",
        description = "Read a task's subtasks as a tree: each with its index (which the other subtask tools take), parent, depth, done, text, and how many of the subtasks under it, at any depth, are done. null when there is no such task. Read-only; read again after a change, as the indexes shift."
    )]
    pub async fn subtasks(
        &self,
        Parameters(args): Parameters<SubtasksArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::query(Query::Subtasks { task: args.task })
    }
    #[tool(
        name = "add_subtask",
        description = "Add an open subtask to a task, beside or under another one, to any depth, or at the end. Mutating; returns the new subtask's index, or not_found for an index past the last. Blank text adds nothing."
    )]
    pub async fn add_subtask(
        &self,
        Parameters(args): Parameters<AddSubtaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::AddSubtask {
                of: NoteOf::Task(args.task),
                spot: Self::spot(args.before, args.after, args.under)?,
                text: args.text,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "delete_subtask",
        description = "Delete one subtask of a task and all that is under it, the lines of the notes indented under it too. Mutating; read subtasks first. Returns not_found for an index past the last."
    )]
    pub async fn delete_subtask(
        &self,
        Parameters(args): Parameters<DeleteSubtaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::RemoveSubtask {
                of: NoteOf::Task(args.task),
                index: args.index,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "rename_task",
        description = "Give a task a new name; its calendar blocks take it too. Mutating."
    )]
    pub async fn rename_task(
        &self,
        Parameters(args): Parameters<RenameTaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::RenameTask {
                id: args.id,
                title: args.title,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "rename_subtask",
        description = "Change the words of one subtask of a task, keeping its box (ticked or not) and indent. Mutating; returns not_found for an index past the last."
    )]
    pub async fn rename_subtask(
        &self,
        Parameters(args): Parameters<RenameSubtaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::RenameSubtask {
                of: NoteOf::Task(args.task),
                index: args.index,
                text: args.text,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "move_task",
        description = "Put a task before or after another in the user's own task order (the panel's \"My order\"), optionally moving it to another task list too. Mutating; read-only lists are refused."
    )]
    pub async fn move_task(
        &self,
        Parameters(args): Parameters<MoveTaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::MoveTask {
                id: args.id,
                next_to: args.next_to,
                after: args.after,
                list: args.list,
            },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "create_task",
        description = "Create a task through the GUI-first agent client, falling back to the direct store only when no GUI endpoint exists. This mutates data and returns structured outcome/refusal fields plus created event_id/task_id. earliest prevents planning before a date; priority uses 0 for none, 1-3 high, 4-5 medium, and 6-9 low; tags attach searchable labels. The current core API creates a first scheduled block; omit start to use now."
    )]
    pub async fn create_task(
        &self,
        Parameters(args): Parameters<CreateTaskArgs>,
    ) -> Result<CallToolResult, McpError> {
        if args.title.trim().is_empty() {
            return Err(McpError::invalid_params("title must not be empty", None));
        }
        if args.duration.is_some_and(|minutes| minutes <= 0) {
            return Err(McpError::invalid_params("duration must be positive", None));
        }
        if args.priority.is_some_and(|priority| priority > 9) {
            return Err(McpError::invalid_params(
                "priority must be between 0 and 9",
                None,
            ));
        }
        if args.tags.as_ref().is_some_and(|tags| {
            tags.iter()
                .any(|tag| tag.trim().is_empty() || tag.chars().any(char::is_whitespace))
        }) {
            return Err(McpError::invalid_params(
                "tags must be non-empty and contain no whitespace",
                None,
            ));
        }
        let now = Local::now().naive_local();
        let start = args
            .start
            .as_deref()
            .map(Self::parse_datetime)
            .transpose()?;
        let due = args.due.as_deref().map(Self::parse_date).transpose()?;
        let earliest = args.earliest.as_deref().map(Self::parse_date).transpose()?;
        let request = TaskRequest {
            title: args.title,
            notes: args.notes.unwrap_or_default(),
            due,
            earliest,
            priority: args.priority.unwrap_or_default(),
            tags: args.tags.unwrap_or_default(),
            list: args.list,
            duration_min: args.duration,
            start,
            end: None,
        };
        match AgentClient::new().run(Command::CreateTask { request }, now) {
            Ok(outcome) => {
                let created = match &outcome {
                    Outcome::TaskAdded { task, event } => Some(CreatedIds {
                        event_id: *event,
                        task_id: Some(*task),
                    }),
                    _ => None,
                };
                Self::result(&MutationResult {
                    ok: true,
                    route: "agent",
                    result: Some(outcome),
                    refusal: None,
                    created,
                })
            }
            Err(AgentError::Refused(refusal)) => Self::result(&MutationResult::<Outcome> {
                ok: false,
                route: "agent",
                result: None,
                refusal: Some(refusal),
                created: None,
            }),
            Err(error) => Err(Self::agent_error(error)),
        }
    }
    #[tool(
        name = "create_event",
        description = "Create an event through the GUI-first agent client, falling back to the direct store only when no GUI endpoint exists. This mutates data and returns a structured EventsAdded outcome/refusal plus the created event_id."
    )]
    pub async fn create_event(
        &self,
        Parameters(args): Parameters<CreateEventArgs>,
    ) -> Result<CallToolResult, McpError> {
        let now = Local::now().naive_local();
        let start = Self::parse_datetime(&args.start)?;
        let end = args
            .end
            .as_deref()
            .map(Self::parse_datetime)
            .transpose()?
            .unwrap_or(start + chrono::Duration::minutes(30));
        Self::agent_mutation(
            Command::CreateEvent {
                request: EventRequest {
                    title: args.title,
                    start,
                    end,
                    calendar: args.calendar,
                    all_day: args.all_day.unwrap_or(false),
                    notes: args.notes.unwrap_or_default(),
                },
            },
            now,
            None,
        )
    }
    #[tool(
        name = "focus_timer",
        description = "Read the focus timer: state (off, work or break), paused, task id and title, block (the event id it lasts as long as), round, until (UTC, when this part ends), left_s and length_s (seconds left of this part, and its length), ends (UTC, when the block ends), worked_s (seconds worked on the task in all) and planned_min. enabled is false when the timer is turned off in the settings. rev goes up with every change. Read-only."
    )]
    pub async fn focus_timer(
        &self,
        Parameters(NoArgs {}): Parameters<NoArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::query(Query::FocusTimer {
            now: Local::now().naive_local(),
        })
    }
    #[tool(
        name = "start_focus_timer",
        description = "Start the focus timer for a task, or for the task planned now when task is null; a paused timer of that task continues, and another task's timer ends. It starts by itself when a task's block begins, so this is for other times. Mutating; returns the timer, or a nothing_planned_now, not_found, task_done or focus_off refusal."
    )]
    pub async fn start_focus_timer(
        &self,
        Parameters(args): Parameters<StartFocusTimerArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::focus(FocusAction::Start { task: args.task })
    }
    #[tool(
        name = "pause_focus_timer",
        description = "Pause the focus timer. Mutating; pausing a paused one changes nothing. Returns the timer, or a no_timer refusal when none is on. A paused timer still ends when its block does."
    )]
    pub async fn pause_focus_timer(
        &self,
        Parameters(NoArgs {}): Parameters<NoArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::focus(FocusAction::Pause)
    }
    #[tool(
        name = "continue_focus_timer",
        description = "Continue the paused focus timer with the time it had left. Mutating; a running one is left as it is. Returns the timer, or a no_timer refusal when none is on."
    )]
    pub async fn continue_focus_timer(
        &self,
        Parameters(NoArgs {}): Parameters<NoArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::focus(FocusAction::Continue)
    }
    #[tool(
        name = "skip_break",
        description = "End the focus timer's break and start the next round of work. Mutating; returns the timer, or a no_break refusal while work is on."
    )]
    pub async fn skip_break(
        &self,
        Parameters(NoArgs {}): Parameters<NoArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::focus(FocusAction::SkipBreak)
    }
    #[tool(
        name = "stop_focus_timer",
        description = "Stop the focus timer. It does not start by itself again in the blocks that are on now. Mutating; the task stays open (tick it off with toggle_task, which ends its timer too). Returns the timer."
    )]
    pub async fn stop_focus_timer(
        &self,
        Parameters(NoArgs {}): Parameters<NoArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::focus(FocusAction::Stop)
    }
    #[tool(
        name = "set_task_focus_timer",
        description = "Turn the focus timer on or off for one task: whether it starts by itself in the task's blocks. Turning it off ends a timer that runs for the task. Mutating; returns the timer, or not_found."
    )]
    pub async fn set_task_focus_timer(
        &self,
        Parameters(args): Parameters<TaskFocusTimerArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::focus(FocusAction::SetTask {
            task: args.task,
            on: args.on,
        })
    }
    #[tool(
        name = "add_calendar",
        description = "Add a local calendar. Mutating; returns its new id."
    )]
    pub async fn add_calendar(
        &self,
        Parameters(args): Parameters<NameArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::AddCalendar { name: args.name },
            Local::now().naive_local(),
            false,
        )
    }
    #[tool(
        name = "add_list",
        description = "Add a local task list. Mutating; returns its new id."
    )]
    pub async fn add_list(
        &self,
        Parameters(args): Parameters<NameArgs>,
    ) -> Result<CallToolResult, McpError> {
        Self::mutation(
            Command::AddList { name: args.name },
            Local::now().naive_local(),
            false,
        )
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for KatlendarMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            rmcp::model::Implementation::new("katlendar-mcp", env!("CARGO_PKG_VERSION")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::handler::server::router::tool::ToolRouter;
    #[test]
    fn exposes_planning_and_mutation_tools() {
        let router: ToolRouter<KatlendarMcp> = KatlendarMcp::new().tool_router;
        let names: Vec<_> = router
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect();
        for expected in [
            "agenda",
            "tasks",
            "collections",
            "find_free_time",
            "plan_preview",
            "plan_apply",
            "schedule_task",
            "reschedule_session",
            "follow_up",
            "split_session",
            "delete_event",
            "tick_subtask",
            "move_subtask",
            "move_task",
            "rename_subtask",
            "subtasks",
            "add_subtask",
            "delete_subtask",
            "rename_task",
            "create_task",
            "create_event",
            "focus_timer",
            "start_focus_timer",
            "pause_focus_timer",
            "continue_focus_timer",
            "skip_break",
            "stop_focus_timer",
            "set_task_focus_timer",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "missing {expected}"
            );
        }
        assert!(!names.iter().any(|name| name == "execute_command"));
    }
    #[test]
    fn parses_supported_time_formats() {
        assert!(KatlendarMcp::parse_datetime("2026-12-12 10:30").is_ok());
        assert!(KatlendarMcp::parse_datetime("2026-12-12T10:30").is_ok());
        assert!(KatlendarMcp::parse_date("2026-12-12").is_ok());
    }
}
